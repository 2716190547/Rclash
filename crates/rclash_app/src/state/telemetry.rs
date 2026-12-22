use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamKind {
    Traffic,
    Memory,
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

#[derive(Clone, Copy)]
enum ProviderKind {
    Proxy,
    Rule,
}

impl ProviderKind {
    fn tasks(self, store: &mut AppStore) -> &mut HashMap<String, Task<()>> {
        match self {
            Self::Proxy => &mut store.refreshing_proxy_providers,
            Self::Rule => &mut store.refreshing_rule_providers,
        }
    }
}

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
        self.selections.reset();
        self.selection_error = None;
        self.active_streams.clear();
        self.snapshot_refresh = None;
        self.rules_refresh = None;
        self.refreshing_rule_providers.clear();
        self.refreshing_proxy_providers.clear();
        self.testing_groups.clear();
        self.streaming_testing_groups.clear();
        self.single_node_tests.clear();
        self.testing_nodes = HashSet::new();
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

    fn refresh_provider(&mut self, kind: ProviderKind, name: String, cx: &mut Context<Self>) {
        if kind.tasks(self).contains_key(&name) {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>() else {
            return;
        };
        // Let the requested write finish even if its UI result is discarded.
        let target = name.clone();
        let request = bridge.spawn(async move {
            match kind {
                ProviderKind::Proxy => backend.refresh_proxy_provider(target).await,
                ProviderKind::Rule => backend.refresh_rule_provider(target).await,
            }
        });
        let key = name.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |store, cx| {
                kind.tasks(store).remove(&name);
                if let Ok(Ok(())) = result {
                    match kind {
                        ProviderKind::Proxy => store.refresh_all_snapshot(cx),
                        ProviderKind::Rule => store.refresh_rules_and_providers(cx),
                    }
                }
                cx.notify();
            });
        });
        kind.tasks(self).insert(key, task);
        cx.notify();
    }

    pub fn refreshing_snapshot(&self) -> bool {
        self.snapshot_refresh.is_some()
    }

    pub fn refresh_all_snapshot(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.as_ref() else {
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

        let epoch = self.telemetry_epoch;
        let revision = self.selections.revision();
        let source = backend.clone();
        let request = bridge.spawn_cancellable(async move {
            tokio::join!(
                source.get_version(),
                source.get_configs(),
                source.get_proxies(),
                source.get_proxy_providers(),
            )
        });
        let task = cx.spawn(async move |this, cx| {
            let result = request.join().await;
            let _ = this.update(cx, |store, cx| {
                if store.telemetry_epoch != epoch {
                    return;
                }
                let Some(mut pending) =
                    SnapshotRefresh::finish(&mut store.snapshot_refresh, store.backend.as_ref())
                else {
                    return;
                };
                cx.notify();
                if let Ok((ver, cfg, proxies, providers)) = result {
                    // A PUT completed while the snapshot was in flight. Fetch the new
                    // topology without letting this response undo the confirmed choice.
                    let stale = store.selections.revision() != revision;
                    pending |= stale && proxies.is_ok();
                    match ver {
                        Ok(v) => {
                            store.version = Some(v);
                            if !matches!(store.health, EndpointHealth::Connected) {
                                store.last_error = None;
                            }
                            store.health = EndpointHealth::Connected;
                            // A successful refresh can recover streams that exhausted their retries.
                            if !pending {
                                store.sync_streams(cx);
                            }
                        }
                        Err(CoreError::Unauthorized) => {
                            store.health = EndpointHealth::RequiresSecret;
                            store.last_error = Some("401 Unauthorized".into());
                        }
                        Err(err) => {
                            store.health = EndpointHealth::Error(err.to_string());
                            store.last_error = Some(err.to_string());
                        }
                    }
                    if let Ok(c) = cfg {
                        store.core_config = c;
                        store.check_and_log_proxy_env_conflicts(false, cx);
                    }
                    if let Some(p) = proxies.ok().filter(|_| !stale) {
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
                    if let Ok(prov) = providers {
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
                    StreamKind::Memory => plan.memory_ws,
                    StreamKind::HomePoll => plan.home_connections_poll_3s,
                    StreamKind::Connections => plan.connections_ws,
                    StreamKind::Logs(l) => plan.logs_ws && l == level,
                }
        });

        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };

        if plan.traffic_ws {
            let b = backend.clone();
            self.forward_stream(
                StreamKind::Traffic,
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
                &bridge,
                cx,
                move || {
                    b.subscribe_memory()
                        .map(|result| {
                            result.map(|sample| {
                                (sample, crate::platform::current_process_rss_bytes())
                            })
                        })
                        .boxed()
                },
                |store, (sample, bytes), cx| {
                    store.latest_memory = sample;
                    store.app_memory_bytes = bytes;
                    cx.notify();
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
                &bridge,
                cx,
                move || {
                    if plan.connections_ws {
                        let initial = futures::stream::once(async move {
                            let snap = b.get_connections().await;
                            let updates = b.subscribe_connections();
                            futures::stream::iter([snap]).chain(updates)
                        });
                        initial.flatten().boxed()
                    } else {
                        futures::stream::unfold((b, true), |(b, first)| async move {
                            if !first {
                                tokio::time::sleep(Duration::from_secs(3)).await;
                            }
                            Some((b.get_connections().await, (b, false)))
                        })
                        .boxed()
                    }
                },
                AppStore::apply_connection_snapshot,
            );
        }
        if plan.logs_ws {
            self.forward_stream(
                StreamKind::Logs(level),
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
        let reconnected = !matches!(self.health, EndpointHealth::Connected);
        if reconnected {
            self.health = EndpointHealth::Connected;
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
            while let Some(item) = stream.next().await {
                if let Ok(value) = item {
                    if tx.send(value).await.is_err() {
                        break;
                    }
                }
            }
        });
        let consumer = cx.spawn(async move |this, cx| {
            while let Ok(value) = rx.recv().await {
                if this
                    .update(cx, |store, cx| apply(store, value, cx))
                    .is_err()
                {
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
