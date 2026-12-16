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

impl AppStore {
    pub fn refresh_all_snapshot(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };

        self.refreshing_snapshot = true;
        cx.notify();

        let epoch = self.telemetry_epoch;
        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let ver = backend.get_version().await;
            let cfg = backend.get_configs().await;
            let proxies = backend.get_proxies().await;
            let providers = backend.get_proxy_providers().await;
            let _ = tx.send((ver, cfg, proxies, providers)).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok((ver, cfg, proxies, providers)) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    store.refreshing_snapshot = false;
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
                    cx.notify();
                });
            }
        })
        .detach();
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
            self.forward_stream(StreamKind::Traffic, &bridge, cx, move || b.subscribe_traffic(), |store, sample, cx| {
                store.latest_traffic = sample;
                store.peak_up_bps = store.peak_up_bps.max(sample.up);
                store.peak_down_bps = store.peak_down_bps.max(sample.down);
                store.connected_since.get_or_insert_with(Instant::now);
                store.traffic_history.push(sample);
                if store.window_open && store.nav_page == NavPage::Home {
                    cx.emit(TrafficUpdated);
                }
                if !matches!(store.health, EndpointHealth::Connected) {
                    store.health = EndpointHealth::Connected;
                    store.notify_tray(cx);
                    if store.window_open {
                        cx.notify();
                    }
                } else if cfg!(target_os = "macos") && store.preferences.macos_menubar_speed {
                    store.notify_speed(cx);
                }
            });
        }
        if plan.memory_ws {
            let b = backend.clone();
            self.forward_stream(StreamKind::Memory, &bridge, cx, move || b.subscribe_memory(), |store, sample, _| {
                store.latest_memory = sample;
                store.app_memory_bytes = crate::platform::current_process_rss_bytes();
            });
        }
        if plan.connections_ws || plan.home_connections_poll_3s {
            let b = backend.clone();
            let kind = if plan.connections_ws { StreamKind::Connections } else { StreamKind::HomePoll };
            self.forward_stream(kind, &bridge, cx, move || {
                if plan.connections_ws {
                    let initial = futures::stream::once(async move {
                        let snap = b.get_connections().await;
                        let updates = throttle_connections_stream(b.subscribe_connections());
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
            }, |store, snap, cx| {
                store.ingest_connections_snapshot(snap);
                store.recompute_connection_rows(cx);
            });
        }
        if plan.logs_ws {
            self.forward_stream(StreamKind::Logs(level), &bridge, cx, move || batch_logs_stream(backend.subscribe_logs(level)),
                |store, batch, _| store.ingest_log_batch(batch));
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
                let result = this.update(cx, |store, cx| {
                    apply(store, value, cx);
                    let refresh = match kind {
                        StreamKind::Traffic => store.nav_page == NavPage::Home,
                        StreamKind::Connections => false, // Notify when sorted rows are ready.
                        _ => true,
                    };
                    if refresh && store.window_open {
                        cx.notify();
                    }
                });
                if result.is_err() {
                    break;
                }
            }
        });
        self.active_streams.push(ActiveStream { kind, producer, _consumer: consumer });
    }
}
