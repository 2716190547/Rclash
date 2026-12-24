use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamKind {
    Traffic,
    Memory,
    AppMemory,
    HomePoll,
    Connections,
    Logs(LogLevel),
}

// Dropping a subscription cancels both the producer and any queued UI updates.
pub(super) struct ActiveStream {
    kind: StreamKind,
    _producer: AbortOnDropHandle,
    consumer: Task<()>,
}

use rclash_state::ProviderKind;

pub(super) struct SnapshotRefresh {
    backend: Arc<dyn CoreBackend>,
    pending: bool,
    _task: Task<()>,
}

impl SnapshotRefresh {
    // A reload or provider update may have finished after this batch started.
    pub(super) fn queue_followup(&mut self, backend: &Arc<dyn CoreBackend>) -> bool {
        if Arc::ptr_eq(&self.backend, backend) {
            self.pending = true;
            return true;
        }
        false
    }

    pub(super) fn new(backend: &Arc<dyn CoreBackend>, task: Task<()>) -> Self {
        Self {
            backend: backend.clone(),
            pending: false,
            _task: task,
        }
    }

    pub(super) fn finish(
        slot: &mut Option<Self>,
        backend: Option<&Arc<dyn CoreBackend>>,
    ) -> Option<bool> {
        let current = slot.take()?;
        Arc::ptr_eq(backend?, &current.backend).then_some(current.pending)
    }
}

impl AppStore {
    pub(super) fn cancel_telemetry_tasks(&mut self) {
        self.session.disconnect();
        self.selection_error = None;
        self.active_streams.clear();
        self.snapshot_refresh = None;
        self.rules_refresh = None;
        self.refreshing_rule_providers.clear();
        self.refreshing_proxy_providers.clear();
        self.testing_groups.clear();
        self.streaming_testing_groups.clear();
        self.single_node_tests.clear();
        self.exit_ip_generation = self.exit_ip_generation.wrapping_add(1);
        self.exit_ip_debounce = None;
        self.exit_ip_task = None;
        self.exit_ip_loading = false;
    }

    pub fn refresh_proxy_provider(&mut self, name: String, cx: &mut Context<Self>) {
        self.refresh_provider(ProviderKind::Proxy, name, cx);
    }

    pub fn refresh_rule_provider(&mut self, name: String, cx: &mut Context<Self>) {
        self.refresh_provider(ProviderKind::Rule, name, cx);
    }

    fn provider_tasks(&mut self, kind: ProviderKind) -> &mut HashMap<String, Task<()>> {
        match kind {
            ProviderKind::Proxy => &mut self.refreshing_proxy_providers,
            ProviderKind::Rule => &mut self.refreshing_rule_providers,
        }
    }

    fn refresh_provider(&mut self, kind: ProviderKind, name: String, cx: &mut Context<Self>) {
        if self.provider_tasks(kind).contains_key(&name) {
            return;
        }
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let epoch = self.session.epoch;
        let Some(bridge) = cx.try_global::<TokioBridge>() else {
            return;
        };
        // Let the requested write finish even if its UI result is discarded.
        let target = name.clone();
        let request = bridge.spawn(async move { kind.refresh(backend.as_ref(), target).await });
        let key = name.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |store, cx| {
                if store.session.epoch != epoch {
                    return;
                }
                store.provider_tasks(kind).remove(&name);
                if let Ok(Ok(())) = result {
                    match kind {
                        ProviderKind::Proxy => store.refresh_all_snapshot(cx),
                        ProviderKind::Rule => store.refresh_rules_and_providers(cx),
                    }
                }
                cx.notify();
            });
        });
        self.provider_tasks(kind).insert(key, task);
        cx.notify();
    }

    pub fn refreshing_snapshot(&self) -> bool {
        self.snapshot_refresh.is_some()
    }

    pub fn refresh_all_snapshot(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.session.backend.as_ref() else {
            return;
        };
        if self
            .snapshot_refresh
            .as_mut()
            .is_some_and(|r| r.queue_followup(backend))
        {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>() else {
            return;
        };

        let epoch = self.session.epoch;
        let Some(snapshot) = self.session.snapshot() else {
            return;
        };
        let request = bridge.spawn_cancellable(snapshot);
        let task = cx.spawn(async move |this, cx| {
            let result = request.join().await;
            let _ = this.update(cx, |store, cx| {
                if store.session.epoch != epoch {
                    return;
                }
                let Some(mut pending) = SnapshotRefresh::finish(
                    &mut store.snapshot_refresh,
                    store.session.backend.as_ref(),
                ) else {
                    return;
                };
                cx.notify();
                let recovering = !matches!(store.session.health, EndpointHealth::Connected);
                if let Some(update) = result
                    .ok()
                    .and_then(|snapshot| store.session.restore(snapshot))
                {
                    pending |= update.retry;
                    if recovering || update.error.is_some() {
                        store.last_error = update.error;
                    }
                    if !pending && matches!(store.session.health, EndpointHealth::Connected) {
                        store.sync_streams(cx);
                    }
                    if let Some(c) = update.config {
                        store.core_config = c;
                        store.check_and_log_proxy_env_conflicts(false, cx);
                    }
                    if let Some(p) = update.proxies {
                        store.replace_proxies(p);
                        cx.emit(ProxyNodesUpdated);
                        if store.selected_proxy_group.as_ref().is_none_or(|sel| {
                            !store
                                .proxies
                                .groups
                                .iter()
                                .any(|g| !g.hidden && &g.name == sel)
                        }) {
                            store.selected_proxy_group =
                                store.ordered_proxy_groups().first().map(|g| g.name.clone());
                        }
                    }
                    if let Some(prov) = update.providers {
                        store.proxy_providers = prov;
                    }
                    let should_probe = store.proxies.groups.iter().any(|g| !g.hidden)
                        && store
                            .service_probes
                            .iter()
                            .all(|p| p.status == ServiceProbeStatus::Idle);
                    if should_probe {
                        store.probe_service_statuses(cx);
                    }
                    if store.exit_ip.is_none() && !store.exit_ip_loading {
                        store.refresh_exit_ip(cx);
                    }
                    store.notify_tray(cx);
                }
                if pending {
                    store.refresh_all_snapshot(cx);
                }
            });
        });
        self.snapshot_refresh = Some(SnapshotRefresh::new(backend, task));
        cx.notify();
    }

    pub fn sync_streams(&mut self, cx: &mut Context<Self>) {
        let plan = StreamPlan::for_mode(self.stream_view_mode());
        self.current_stream_plan = plan;
        let level = self.log_level;
        self.active_streams.retain(|stream| {
            // A finished producer can still have a final batch queued for the UI.
            !stream.consumer.is_ready()
                && match stream.kind {
                    StreamKind::Traffic => plan.traffic_ws,
                    StreamKind::Memory | StreamKind::AppMemory => plan.memory_ws,
                    StreamKind::HomePoll => plan.home_connections_poll_3s,
                    StreamKind::Connections => plan.connections_ws,
                    StreamKind::Logs(l) => plan.logs_ws && l == level,
                }
        });

        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let epoch = self.session.epoch;
        if plan.memory_ws {
            self.forward_stream(
                StreamKind::AppMemory,
                epoch,
                &bridge,
                cx,
                || {
                    futures::stream::unfold((), |()| async {
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        Some((Ok(crate::platform::current_process_rss_bytes()), ()))
                    })
                    .boxed()
                },
                |store, bytes, cx| {
                    store.app_memory_bytes = bytes;
                    if store.memory_clock.stale(Instant::now()) {
                        store.latest_memory = MemorySample::default();
                    }
                    cx.notify();
                },
            );
        }
        let Some(backend) = self.session.backend.clone() else {
            return;
        };

        if plan.traffic_ws {
            let b = backend.clone();
            self.forward_stream(
                StreamKind::Traffic,
                epoch,
                &bridge,
                cx,
                move || b.subscribe_traffic(),
                AppStore::apply_traffic,
            );
        }
        if plan.memory_ws {
            let b = backend.clone();
            self.forward_stream(
                StreamKind::Memory,
                epoch,
                &bridge,
                cx,
                move || b.subscribe_memory(),
                |store, sample, cx| {
                    if store
                        .memory_clock
                        .observe(Some(sample.inuse), true, Instant::now())
                        .is_some()
                    {
                        store.latest_memory = sample;
                        cx.notify();
                    }
                },
            );
        }
        if plan.connections_ws || plan.home_connections_poll_3s {
            let b = backend.clone();
            let kind = if plan.connections_ws {
                StreamKind::Connections
            } else {
                StreamKind::HomePoll
            };
            self.forward_stream(
                kind,
                epoch,
                &bridge,
                cx,
                move || rclash_backend::streams::connection_samples(b, plan),
                AppStore::apply_connection_snapshot,
            );
        }
        if plan.logs_ws {
            self.forward_stream(
                StreamKind::Logs(level),
                epoch,
                &bridge,
                cx,
                move || batch_logs_stream(backend.subscribe_logs(level)),
                |store, batch, cx| {
                    if store.ingest_log_batch(batch) {
                        cx.notify();
                    }
                },
            );
        }
    }

    fn apply_traffic(&mut self, sample: TrafficSample, cx: &mut Context<Self>) {
        self.latest_traffic = sample;
        self.peak_up_bps = self.peak_up_bps.max(sample.up);
        self.peak_down_bps = self.peak_down_bps.max(sample.down);
        self.connected_since.get_or_insert_with(Instant::now);
        self.traffic_history.push(sample);
        let reconnected = !matches!(self.session.health, EndpointHealth::Connected);
        if reconnected {
            self.session.health = EndpointHealth::Connected;
            self.notify_tray(cx);
        } else if cfg!(target_os = "macos") && self.preferences.macos_menubar_speed {
            self.notify_speed(cx);
        }
        if self.window_open && self.nav_page == NavPage::Home {
            cx.emit(TrafficUpdated);
            cx.notify();
        } else if self.window_open && reconnected {
            cx.notify();
        }
    }

    fn forward_stream<T: Send + 'static>(
        &mut self,
        kind: StreamKind,
        epoch: u64,
        bridge: &TokioBridge,
        cx: &mut Context<Self>,
        subscribe: impl FnOnce() -> futures::stream::BoxStream<'static, Result<T, CoreError>>
            + Send
            + 'static,
        apply: impl Fn(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        if self.active_streams.iter().any(|stream| stream.kind == kind) {
            return;
        }
        let (tx, rx) = async_channel::bounded(2);
        let producer = bridge.spawn_cancellable(async move {
            let mut stream = subscribe();
            let mut warned = false;
            while let Some(item) = stream.next().await {
                if item.is_err() && kind == StreamKind::Memory && !warned {
                    eprintln!("Memory stream unavailable, using connection snapshots");
                    warned = true;
                }
                if let Ok(value) = item {
                    if tx.send(value).await.is_err() {
                        break;
                    }
                }
            }
        });
        let consumer = cx.spawn(async move |this, cx| {
            while let Ok(value) = rx.recv().await {
                let keep = this.update(cx, |store, cx| {
                    if store.session.epoch != epoch {
                        return false;
                    }
                    apply(store, value, cx);
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        });
        self.active_streams.push(ActiveStream {
            kind,
            _producer: producer,
            consumer,
        });
    }
}
