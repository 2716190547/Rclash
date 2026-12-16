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
    producer: AbortOnDropHandle,
    _consumer: Task<()>,
}

pub(super) struct SnapshotRefresh {
    backend: Arc<dyn CoreBackend>,
    pending: bool,
    _task: Task<()>,
}

impl AppStore {
    pub(super) fn cancel_telemetry_tasks(&mut self) {
        self.active_streams.clear();
        self.snapshot_refresh = None;
    }

    pub fn refreshing_snapshot(&self) -> bool {
        self.snapshot_refresh.is_some()
    }

    pub fn refresh_all_snapshot(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.as_ref() else {
            return;
        };
        if let Some(refresh) = &mut self.snapshot_refresh {
            if Arc::ptr_eq(&refresh.backend, backend) {
                // A config reload may have finished after this batch started.
                refresh.pending = true;
                return;
            }
            self.snapshot_refresh = None;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>() else {
            return;
        };

        let epoch = self.telemetry_epoch;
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
                let Some(refresh) = store.snapshot_refresh.take() else {
                    return;
                };
                cx.notify();
                if !store.backend.as_ref().is_some_and(|b| Arc::ptr_eq(b, &refresh.backend)) {
                    return;
                }
                if let Ok((ver, cfg, proxies, providers)) = result {
                    match ver {
                        Ok(v) => {
                            store.version = Some(v);
                            if !matches!(store.health, EndpointHealth::Connected) {
                                store.last_error = None;
                            }
                            store.health = EndpointHealth::Connected;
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
                    if let Ok(p) = proxies {
                        store.replace_proxies(p);
                        cx.emit(ProxyNodesUpdated);
                        if store
                            .selected_proxy_group
                            .as_ref()
                            .is_none_or(|sel| {
                                !store.proxies.groups.iter().any(|g| !g.hidden && &g.name == sel)
                            })
                        {
                            store.selected_proxy_group = store
                                .ordered_proxy_groups()
                                .first()
                                .map(|g| g.name.clone());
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
                if refresh.pending {
                    store.refresh_all_snapshot(cx);
                }
            });
        });
        self.snapshot_refresh = Some(SnapshotRefresh {
            backend: backend.clone(),
            pending: false,
            _task: task,
        });
        cx.notify();
    }

    pub fn sync_streams(&mut self, cx: &mut Context<Self>) {
        let plan = StreamPlan::for_mode(self.stream_view_mode());
        self.current_stream_plan = plan;
        let level = self.log_level;
        self.active_streams.retain(|stream| {
            !stream.producer.is_finished() && match stream.kind {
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
                StreamKind::Traffic, &bridge, cx,
                move || b.subscribe_traffic(),
                AppStore::apply_traffic,
            );
        }
        if plan.memory_ws {
            let b = backend.clone();
            self.forward_stream(
                StreamKind::Memory, &bridge, cx,
                move || b.subscribe_memory().map(|result| {
                    result.map(|sample| (sample, crate::platform::current_process_rss_bytes()))
                }).boxed(),
                |store, (sample, bytes), cx| {
                    store.latest_memory = sample;
                    store.app_memory_bytes = bytes;
                    cx.notify();
                },
            );
        }
        if plan.connections_ws || plan.home_connections_poll_3s {
            let b = backend.clone();
            let kind = if plan.connections_ws { StreamKind::Connections } else { StreamKind::HomePoll };
            self.forward_stream(kind, &bridge, cx, move || {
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
                    }).boxed()
                }
            }, AppStore::apply_connection_snapshot);
        }
        if plan.logs_ws {
            self.forward_stream(
                StreamKind::Logs(level), &bridge, cx,
                move || batch_logs_stream(backend.subscribe_logs(level)),
                |store, batch, cx| {
                    store.ingest_log_batch(batch);
                    cx.notify();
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
        subscribe: impl FnOnce() -> futures::stream::BoxStream<'static, Result<T, CoreError>> + Send + 'static,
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
                if this.update(cx, |store, cx| apply(store, value, cx)).is_err() {
                    break;
                }
            }
        });
        self.active_streams.push(ActiveStream { kind, producer, _consumer: consumer });
    }
}
