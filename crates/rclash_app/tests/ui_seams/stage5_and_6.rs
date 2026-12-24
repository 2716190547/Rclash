use futures::future::BoxFuture;
use futures::stream::{self, BoxStream};
use gpui::{px, size, AppContext as _, TestAppContext};
use rclash_app::state::{AppStore, ExitIpInfo, NavPage, ProfilesTab, ServiceProbeStatus};
use rclash_app::theme;
use rclash_app::tray::{build_menu_spec, TrayEvent, TrayMenuSpec, TraySnapshot};
use rclash_app::views::shell::ShellView;
use rclash_backend::{CollisionKind, CollisionReport};
use rclash_core::config::{
    AppPaths, CoreChannel, CoreEngine, Preferences, SupportedLocale, TunPrivilegeTrack,
};
use rclash_core::models::{
    ConnectionDetail, ConnectionMetadata, ConnectionRecord, ConnectionSnapshot, CoreConfig,
    CoreConfigPatch, CoreEndpoint, CoreVersion, EndpointHealth, EndpointTransport, LogEntry,
    LogLevel, MemorySample, ProxiesSnapshot, ProxyGroup, ProxyNode, ProxyProvider, RoutingMode,
    RuleEntry, RuleProvider, TrafficSample,
};
use rclash_core::traits::CoreBackend;
use rclash_core::{BackendCapabilities, CoreError};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

struct ManagedFakeBackend {
    endpoint: CoreEndpoint,
    proxy_snapshot: ProxiesSnapshot,
    group_delay_times_out: bool,
}

impl ManagedFakeBackend {
    fn new() -> Self {
        Self {
            endpoint: CoreEndpoint {
                id: "managed-local".into(),
                name: "Rclash Managed Core".into(),
                transport: EndpointTransport::UnixSocket {
                    path: PathBuf::from("/tmp/rclash-managed-test.sock"),
                },
                secret: None,
                is_auto_discovered: false,
                is_verge_managed: false,
                allow_runtime_config_patch: Some(true),
            },
            proxy_snapshot: ProxiesSnapshot::default(),
            group_delay_times_out: false,
        }
    }
}

impl CoreBackend for ManagedFakeBackend {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::managed()
    }
    fn endpoint(&self) -> Option<&CoreEndpoint> {
        Some(&self.endpoint)
    }
    fn get_version(&self) -> BoxFuture<'_, Result<CoreVersion, CoreError>> {
        Box::pin(async {
            Ok(CoreVersion {
                meta: true,
                version: "v1.19.10".into(),
            })
        })
    }
    fn get_configs(&self) -> BoxFuture<'_, Result<CoreConfig, CoreError>> {
        Box::pin(async { Ok(CoreConfig::default()) })
    }
    fn patch_configs(&self, _patch: CoreConfigPatch) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn get_proxies(&self) -> BoxFuture<'_, Result<ProxiesSnapshot, CoreError>> {
        Box::pin(async { Ok(self.proxy_snapshot.clone()) })
    }
    fn select_proxy(&self, _g: String, _n: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn test_group_delay(
        &self,
        _g: String,
        _u: String,
        _t: u32,
    ) -> BoxFuture<'_, Result<BTreeMap<String, u32>, CoreError>> {
        Box::pin(async {
            if self.group_delay_times_out {
                return Err(CoreError::HttpStatus {
                    status: 400,
                    body: "URL test timeout".into(),
                });
            }
            Ok(BTreeMap::new())
        })
    }
    fn test_proxy_delay(
        &self,
        _n: String,
        _u: String,
        _t: u32,
    ) -> BoxFuture<'_, Result<u32, CoreError>> {
        Box::pin(async { Ok(30) })
    }
    fn get_proxy_providers(&self) -> BoxFuture<'_, Result<Vec<ProxyProvider>, CoreError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn refresh_proxy_provider(&self, _n: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn get_connections(&self) -> BoxFuture<'_, Result<ConnectionSnapshot, CoreError>> {
        Box::pin(async { Ok(ConnectionSnapshot::default()) })
    }
    fn close_connection(&self, _id: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn close_all_connections(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn get_rules(&self) -> BoxFuture<'_, Result<Vec<RuleEntry>, CoreError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn get_rule_providers(&self) -> BoxFuture<'_, Result<Vec<RuleProvider>, CoreError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn refresh_rule_provider(&self, _n: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn subscribe_traffic(&self) -> BoxStream<'static, Result<TrafficSample, CoreError>> {
        Box::pin(stream::empty())
    }
    fn subscribe_memory(&self) -> BoxStream<'static, Result<MemorySample, CoreError>> {
        Box::pin(stream::empty())
    }
    fn subscribe_connections(&self) -> BoxStream<'static, Result<ConnectionSnapshot, CoreError>> {
        Box::pin(stream::empty())
    }
    fn subscribe_logs(&self, _level: LogLevel) -> BoxStream<'static, Result<LogEntry, CoreError>> {
        Box::pin(stream::empty())
    }
}

#[gpui::test]
async fn clash_rs_group_timeout_keeps_other_members_results(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let mut backend = ManagedFakeBackend::new();
    backend.group_delay_times_out = true;
    backend.proxy_snapshot = ProxiesSnapshot {
        groups: vec![ProxyGroup {
            name: "Fallbacks".into(),
            now: "selected".into(),
            all: vec!["selected".into(), "available".into()],
            ..Default::default()
        }],
        nodes: BTreeMap::from([
            ("selected".into(), ProxyNode::default()),
            (
                "available".into(),
                ProxyNode {
                    alive: true,
                    delay: Some(38),
                    ..Default::default()
                },
            ),
        ]),
    };
    let store = cx.update(|cx| {
        cx.set_global(rclash_app::tokio_bridge::TokioBridge::new().unwrap());
        cx.new(|_| {
            let prefs = Preferences {
                core_engine: CoreEngine::ClashRs,
                ..Default::default()
            };
            AppStore::new_with_backend(prefs, paths, Arc::new(backend))
        })
    });
    cx.update(|cx| store.update(cx, |s, cx| s.test_group_delay("Fallbacks".into(), cx)));

    cx.condition(&store, |store, _| store.testing_groups.is_empty())
        .await;
    cx.update(|cx| {
        let store = store.read(cx);
        assert!(store.last_error.is_none());
        assert_eq!(store.proxies.nodes["available"].delay, Some(38));
        assert!(!store.proxies.nodes["selected"].alive);
        assert_eq!(store.proxies.nodes["selected"].delay, None);
    });
}

#[test]
fn managed_tray_menu_exposes_sysproxy_and_tun_toggles() {
    let managed_snap = TraySnapshot {
        routing_mode: RoutingMode::Rule,
        capabilities: BackendCapabilities::managed(),
        connected: true,
        is_reconnecting: false,
        sysproxy_enabled: true,
        tun_enabled: false,
        mixed_port: 7890,
        active_outbound: None,
        selector_groups: Vec::new(),
        locale: SupportedLocale::En,
        menubar_speed_enabled: false,
    };
    let spec = build_menu_spec(&managed_snap);
    assert!(spec.iter().any(|item| matches!(
        item,
        TrayMenuSpec::Action {
            checked: Some(true),
            event: TrayEvent::ToggleSystemProxy,
            ..
        }
    )));
    assert!(spec.iter().any(|item| matches!(
        item,
        TrayMenuSpec::Action {
            checked: Some(false),
            event: TrayEvent::ToggleTun,
            ..
        }
    )));

    // Phase 1 external endpoint omits both
    let ext_snap = TraySnapshot {
        capabilities: BackendCapabilities::default(),
        ..managed_snap
    };
    let ext_spec = build_menu_spec(&ext_snap);
    assert!(!ext_spec.iter().any(|item| matches!(
        item,
        TrayMenuSpec::Action {
            event: TrayEvent::ToggleSystemProxy | TrayEvent::ToggleTun,
            ..
        }
    )));
}

#[gpui::test]
fn stage5_and_6_managed_home_profiles_and_settings_render(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let backend: Arc<dyn CoreBackend> = Arc::new(ManagedFakeBackend::new());

    let store_entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut store = AppStore::new_with_backend(Preferences::default(), paths, backend);
            store.sysproxy_enabled = true;
            store.tun_enabled = true;
            store.tun_track = TunPrivilegeTrack::Service;
            store.service_running = true;
            store.sysproxy_recovery_notice = Some("restored 1 NIC".into());
            store.sysproxy_shell_export_hint =
                Some("export HTTP_PROXY=\"http://127.0.0.1:7890\"".into());
            store.collision_report = Some(CollisionReport {
                collisions: vec![CollisionKind::PortInUse {
                    port: 7890,
                    suggested_port: 7891,
                }],
                suggested_port: 7891,
            });
            store
        })
    });

    let (_view, window) =
        cx.add_window_view(|window, cx| ShellView::new(store_entity.clone(), window, cx));
    window.update(|window, _| {
        window.resize(size(px(1280.0), px(860.0)));
    });
    window.run_until_parked();

    // Verify Home, Profiles, and Settings render cleanly with Stage 5 & 6 state
    for page in [NavPage::Home, NavPage::Profiles, NavPage::Settings] {
        window.update(|_, cx| {
            store_entity.update(cx, |store, cx| {
                if page == NavPage::Profiles {
                    store.profiles_tab = ProfilesTab::Managed;
                }
                if page == NavPage::Settings {
                    store.set_core_channel(CoreChannel::Alpha, None, cx);
                    store.set_managed_mixed_port(7892, cx);
                }
                store.set_nav_page(page, cx);
            });
        });
        window.run_until_parked();
    }

    cx.update(|cx| {
        let store = store_entity.read(cx);
        assert!(store.session.capabilities.is_managed);
        assert_eq!(store.preferences.core_channel, CoreChannel::Alpha);
        assert_eq!(store.preferences.managed_mixed_port, 7892);
        let snap = store.tray_snapshot();
        assert!(snap.sysproxy_enabled);
        assert!(snap.tun_enabled);
    });
}

#[gpui::test]
fn home_dashboard_bento_tabs_responsive_and_motion_seams(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let backend: Arc<dyn CoreBackend> = Arc::new(ManagedFakeBackend::new());

    let store_entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut store = AppStore::new_with_backend(Preferences::default(), paths, backend);
            store.core_config.allow_lan = true;
            store.peak_up_bps = 12_800;
            store.peak_down_bps = 64_000;
            store.app_memory_bytes = 120 * 1024 * 1024;
            store.latest_memory = MemorySample {
                inuse: 42 * 1024 * 1024,
                oslimit: 0,
            };
            store.exit_ip = Some(ExitIpInfo {
                ip: "192.236.229.187".into(),
                country_code: "US".into(),
                org: "HostPapa".into(),
                is_datacenter: Some(true),
            });
            store.service_probes[0].status = ServiceProbeStatus::Failed;
            store.service_probes[1].status = ServiceProbeStatus::Ok(1608);
            store.ingest_connections_snapshot(ConnectionSnapshot {
                memory: None,
                download_total: 4096,
                upload_total: 1024,
                connections: vec![
                    ConnectionRecord {
                        id: "c1".into(),
                        metadata: ConnectionMetadata {
                            network: "tcp".into(),
                            host: "github.com".into(),
                            process: "git".into(),
                            detail: Some(Box::new(ConnectionDetail {
                                conn_type: "HTTPS".into(),
                                destination_port: "443".into(),
                                ..Default::default()
                            })),
                        },
                        upload: 512,
                        download: 2048,
                        start: "2026-12-10T15:00:00Z".into(),
                        chains: ["Proxy".into()].into(),
                        rule: "DOMAIN-SUFFIX".into(),
                        rule_payload: "github.com".into(),
                    },
                    ConnectionRecord {
                        id: "dns1".into(),
                        metadata: ConnectionMetadata {
                            network: "udp".into(),
                            host: "dns.google".into(),
                            process: "mihomo".into(),
                            detail: Some(Box::new(ConnectionDetail {
                                conn_type: "DNS".into(),
                                destination_port: "53".into(),
                                ..Default::default()
                            })),
                        },
                        upload: 64,
                        download: 128,
                        start: "2026-12-10T15:00:01Z".into(),
                        chains: ["DIRECT".into()].into(),
                        rule: "DNS".into(),
                        rule_payload: "".into(),
                    },
                ],
            });
            store
        })
    });

    let (_view, window) =
        cx.add_window_view(|window, cx| ShellView::new(store_entity.clone(), window, cx));

    // Wide viewport with reduced motion
    window.update(|window, _| {
        window.resize(size(px(1280.0), px(860.0)));
    });
    window.run_until_parked();

    window.update(|_, cx| {
        store_entity.update(cx, |s, cx| s.set_reduce_motion(true, cx));
    });
    window.run_until_parked();

    // Narrow viewport + sidebar collapse/expand + disconnect/stop
    window.update(|window, cx| {
        window.resize(size(px(720.0), px(800.0)));
        store_entity.update(cx, |s, cx| {
            s.toggle_sidebar(cx);
            s.toggle_allow_lan(cx);
            s.toggle_proxy_power(cx);
        });
    });
    window.run_until_parked();

    cx.update(|cx| {
        let store = store_entity.read(cx);
        assert!(store.sidebar_collapsed());
        assert_eq!(store.session.health, EndpointHealth::Disconnected);
        assert!(store.preferences.reduce_motion);
    });
}

#[gpui::test]
fn disconnect_and_stop_reset_all_runtime_telemetry_and_render_home(cx: &mut TestAppContext) {
    use rclash_core::models::{ProxyGroup, ProxyNode, TunConfig};
    use std::time::Instant;

    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };

    let populate_runtime = |store: &mut AppStore| {
        store.session.version = Some(CoreVersion {
            meta: true,
            version: "v1.19.34".into(),
        });
        store.core_config.tun = Some(TunConfig {
            enable: true,
            ..Default::default()
        });
        store.tun_enabled = true;
        store.traffic_history.push(TrafficSample {
            up: 1024,
            down: 4096,
            ..Default::default()
        });
        store.latest_traffic = TrafficSample {
            up: 512,
            down: 2048,
            ..Default::default()
        };
        store.latest_memory = MemorySample {
            inuse: 32 * 1024 * 1024,
            oslimit: 0,
        };
        store.peak_up_bps = 1024;
        store.peak_down_bps = 4096;
        store.connected_since = Some(Instant::now());
        store.exit_ip = Some(ExitIpInfo {
            ip: "1.2.3.4".into(),
            country_code: "JP".into(),
            org: "ExampleISP".into(),
            is_datacenter: Some(false),
        });
        let mut nodes = BTreeMap::new();
        nodes.insert(
            "JP-01".into(),
            ProxyNode {
                name: "JP-01".into(),
                node_type: "Trojan".into(),
                alive: true,
                udp: true,
                delay: Some(45),
            },
        );
        store.proxies = ProxiesSnapshot {
            groups: vec![ProxyGroup {
                name: "Proxy".into(),
                group_type: "Selector".into(),
                now: "JP-01".into(),
                all: vec!["JP-01".into()],
                hidden: false,
                icon: String::new(),
                delay: Some(45),
            }],
            nodes,
        };
        store.selected_proxy_group = Some("Proxy".into());
        store.rules = Arc::new(
            vec![RuleEntry {
                rule_type: "MATCH".into(),
                payload: Default::default(),
                proxy: "Proxy".into(),
                size: None,
            }]
            .into(),
        );
        store.filtered_rule_indices = Some(Arc::new(vec![0]));
        store.ingest_connections_snapshot(ConnectionSnapshot {
            memory: None,
            download_total: 4096,
            upload_total: 1024,
            connections: vec![ConnectionRecord {
                id: "c1".into(),
                metadata: ConnectionMetadata {
                    network: "tcp".into(),
                    host: "example.com".into(),
                    detail: Some(Box::new(ConnectionDetail {
                        conn_type: "HTTPS".into(),
                        destination_port: "443".into(),
                        ..Default::default()
                    })),
                    ..Default::default()
                },
                upload: 100,
                download: 200,
                start: "2026-12-11T00:00:00Z".into(),
                chains: ["Proxy".into()].into(),
                rule: "MATCH".into(),
                rule_payload: Default::default(),
            }],
        });
        store.service_probes[0].status = ServiceProbeStatus::Ok(181);
        store.service_probes[1].status = ServiceProbeStatus::Failed;
    };

    let assert_runtime_cleared = |store: &AppStore| {
        assert_eq!(store.session.health, EndpointHealth::Disconnected);
        assert!(store.session.version.is_none());
        assert!(store.core_config.tun.is_none());
        assert!(!store.tun_enabled);
        assert!(store.traffic_history.is_empty());
        assert_eq!(store.latest_traffic, TrafficSample::default());
        assert_eq!(store.latest_memory, MemorySample::default());
        assert_eq!(store.peak_up_bps, 0);
        assert_eq!(store.peak_down_bps, 0);
        assert!(store.connected_since.is_none());
        assert!(store.exit_ip.is_none());
        assert_eq!(store.connections_tracker.active_count(), 0);
        assert_eq!(store.connections_tracker.closed_count(), 0);
        assert!(store.connections_rows.is_empty());
        assert!(store.proxies.groups.is_empty());
        assert!(store.rules.is_empty());
        assert!(store.filtered_rule_indices.is_none());
        assert!(store
            .service_probes
            .iter()
            .all(|p| p.status == ServiceProbeStatus::Idle));
    };

    // 1. External endpoint disconnect
    let ext_backend: Arc<dyn CoreBackend> = Arc::new(ManagedFakeBackend {
        endpoint: CoreEndpoint {
            id: "ext-local".into(),
            name: "Clash Verge".into(),
            transport: EndpointTransport::UnixSocket {
                path: PathBuf::from("/tmp/ext-test.sock"),
            },
            secret: None,
            is_auto_discovered: true,
            is_verge_managed: true,
            allow_runtime_config_patch: Some(false),
        },
        ..ManagedFakeBackend::new()
    });
    let ext_store = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut s =
                AppStore::new_with_backend(Preferences::default(), paths.clone(), ext_backend);
            s.session.capabilities = BackendCapabilities::default();
            populate_runtime(&mut s);
            s
        })
    });
    let (_view, ext_window) =
        cx.add_window_view(|window, cx| ShellView::new(ext_store.clone(), window, cx));
    ext_window.update(|window, _| {
        window.resize(size(px(1120.0), px(760.0)));
    });
    ext_window.run_until_parked();

    ext_window.update(|_, cx| {
        ext_store.update(cx, |s, cx| {
            s.disconnect_external_endpoint(cx);
        });
    });
    ext_window.run_until_parked();

    cx.update(|cx| {
        assert_runtime_cleared(ext_store.read(cx));
    });

    // 2. Managed core stop
    let mgd_backend: Arc<dyn CoreBackend> = Arc::new(ManagedFakeBackend::new());
    let mgd_store = cx.update(|cx| {
        cx.new(|_| {
            let mut s = AppStore::new_with_backend(Preferences::default(), paths, mgd_backend);
            populate_runtime(&mut s);
            s
        })
    });
    let (_view2, mgd_window) =
        cx.add_window_view(|window, cx| ShellView::new(mgd_store.clone(), window, cx));
    mgd_window.update(|window, _| {
        window.resize(size(px(1120.0), px(760.0)));
    });
    mgd_window.run_until_parked();

    mgd_window.update(|_, cx| {
        mgd_store.update(cx, |s, cx| {
            s.stop_managed_core(cx);
        });
    });
    mgd_window.run_until_parked();

    cx.update(|cx| {
        assert_runtime_cleared(mgd_store.read(cx));
    });
}

#[gpui::test]
fn proxy_group_drag_sets_default_and_persists_order(cx: &mut TestAppContext) {
    use gpui::prelude::*;
    use gpui::{div, point, Context, Entity, IntoElement, Modifiers, MouseButton, Render, Window};
    use rclash_app::views::components::reorderable_proxy_group;

    struct GroupRows {
        store: Entity<AppStore>,
        colors: theme::ThemeColors,
    }

    impl Render for GroupRows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .flex_col()
                .children(["First", "Second"].map(|name| {
                    reorderable_proxy_group(
                        div().id(name).w(px(140.)).h(px(40.)).child(name),
                        name,
                        &self.store,
                        &self.colors,
                        true,
                    )
                }))
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let prefs = Preferences::default();
    let colors = theme::ThemeColors::from_preferences(&prefs, false);
    let store = cx.update(|cx| {
        cx.new(|_| {
            let mut store = AppStore::new(prefs, paths.clone());
            store.proxies.groups = [
                ("Auto", "URLTest"),
                ("First", "Selector"),
                ("Second", "Selector"),
                ("GLOBAL", "Selector"),
            ]
            .into_iter()
            .map(|(name, group_type)| ProxyGroup {
                name: name.into(),
                group_type: group_type.into(),
                ..Default::default()
            })
            .collect();
            store.selected_proxy_group = Some("First".into());
            store
        })
    });
    let (_, window) = cx.add_window_view(|_, _| GroupRows {
        store: store.clone(),
        colors,
    });
    let source = point(px(40.), px(60.));
    let destination = point(px(40.), px(20.));
    window.simulate_mouse_down(source, MouseButton::Left, Modifiers::none());
    window.simulate_mouse_move(destination, MouseButton::Left, Modifiers::none());
    window.simulate_mouse_up(destination, MouseButton::Left, Modifiers::none());

    window.update(|_, cx| {
        let store = store.read(cx);
        let groups = store.ordered_proxy_groups();
        assert_eq!(store.selected_proxy_group.as_deref(), Some("Second"));
        assert_eq!(
            groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
            ["Second", "Auto", "First", "GLOBAL"]
        );
    });
    let persisted = Preferences::load_or_default(&paths.preferences_file());
    assert_eq!(persisted.proxy_group_order, ["Second", "Auto", "First"]);
}

#[gpui::test]
fn toggle_tun_missing_or_outdated_service_shows_guidance(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    use rclash_backend::ProfileStore;
    use rclash_core::config::ProfileIndex;
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let profile_store = ProfileStore::new(paths.clone());
    profile_store.ensure_layout().unwrap();
    let mut index = ProfileIndex::default();
    let prof = profile_store
        .create_local_profile(
            &mut index,
            "Test",
            "mixed-port: 7890\nmode: rule\nrules:\n  - MATCH,DIRECT\n",
        )
        .unwrap();
    index.active_profile_id = Some(prof.id);
    profile_store.save_index(&index).unwrap();

    let dummy_bin = dir.path().join("dummy_mihomo");
    fs::write(&dummy_bin, b"#!/bin/sh\nexit 0\n").unwrap();

    let bridge = rclash_app::tokio_bridge::TokioBridge::new().unwrap();
    let backend: Arc<dyn CoreBackend> = Arc::new(ManagedFakeBackend::new());
    let missing_sock = dir.path().join("missing-rclash-service.sock");
    let service_socket = missing_sock.clone();

    let store_entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.set_global(bridge);
        cx.new(|_| {
            let mut prefs = Preferences::default();
            prefs.core_channel = CoreChannel::Custom;
            prefs.custom_core_path = Some(dummy_bin);
            let mut store = AppStore::new_with_backend(prefs, paths, backend);
            store.tun_service_socket_override = Some(missing_sock);
            store
        })
    });

    let (_view, window) =
        cx.add_window_view(|window, cx| ShellView::new(store_entity.clone(), window, cx));
    window.update(|window, cx| {
        window.resize(size(px(1120.0), px(760.0)));
        store_entity.update(cx, |s, cx| {
            s.toggle_tun(cx);
            assert!(s.tun_busy);
            assert!(!s.tun_enabled && !s.preferences.tun_enabled);
        });
    });

    let wait_for_tun = |window: &mut gpui::VisualTestContext| {
        for _ in 0..40 {
            window.run_until_parked();
            let busy = window.update(|_, cx| store_entity.read(cx).tun_busy);
            if !busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        window.run_until_parked();
    };
    wait_for_tun(window);

    window.update(|_, cx| {
        let store = store_entity.read(cx);
        assert!(!store.tun_busy);
        assert!(!store.tun_enabled);
        assert!(!store.preferences.tun_enabled);
        assert_eq!(store.tun_track, TunPrivilegeTrack::Fallback);
        assert!(store.tun_guidance.is_some());
    });

    #[cfg(unix)]
    {
        use rclash_service::{read_frame, write_frame, ServiceRequest, ServiceResponse};

        let bridge =
            window.update(|_, cx| cx.global::<rclash_app::tokio_bridge::TokioBridge>().clone());
        let listener =
            bridge.block_on(async { tokio::net::UnixListener::bind(service_socket).unwrap() });
        bridge.spawn(async move {
            let (mut client, _) = listener.accept().await.unwrap();
            let frame = read_frame(&mut client).await.unwrap().unwrap();
            assert_eq!(
                serde_json::from_slice::<ServiceRequest>(&frame).unwrap(),
                ServiceRequest::Ping
            );
            let response = ServiceResponse::Pong {
                version: "0.1.0".into(),
                protocol_version: 1,
            };
            write_frame(&mut client, &serde_json::to_vec(&response).unwrap())
                .await
                .unwrap();
        });
        window.update(|_, cx| {
            store_entity.update(cx, |store, cx| {
                store.preferences.core_engine = CoreEngine::Concord;
                store.preferences.locale = Some(SupportedLocale::ZhCn);
                store.toggle_tun(cx);
            });
        });
        wait_for_tun(window);
        window.update(|_, cx| {
            let store = store_entity.read(cx);
            assert!(!store.tun_busy);
            assert!(!store.tun_enabled);
            assert!(store.service_running);
            assert!(store.last_error.is_none());
            assert!(store
                .tun_guidance
                .as_deref()
                .unwrap()
                .contains("新版 TUN 服务"));
            assert!(matches!(store.session.health, EndpointHealth::Connected));
        });
    }
}

#[cfg(unix)]
#[tokio::test]
async fn toggle_tun_service_reachable_transitions_and_rolls_back_on_failure() {
    use rclash_backend::{
        CoreSupervisor, DualTrackTunManager, ManagedCoreBackend, ManagedCoreConfig,
        MihomoCliValidator, MihomoClient, OverridePipeline, ProfileStore, RuntimeInjection,
        ServiceIpcClient, SubprocessScriptEngine,
    };
    use rclash_core::config::ProfileIndex;
    use rclash_service::{BinaryPolicy, CrashRecoveryHandler, PeerIdentity, ServiceDaemon};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    struct NoopRecovery;
    impl CrashRecoveryHandler for NoopRecovery {
        fn restore_sysproxy_on_eof(
            &self,
            _peer: &PeerIdentity,
            _backup_json: Option<&str>,
        ) -> Result<(), CoreError> {
            Ok(())
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let profile_store = ProfileStore::new(paths.clone());
    profile_store.ensure_layout().unwrap();
    let mut index = ProfileIndex::default();
    let prof = profile_store
        .create_local_profile(
            &mut index,
            "TunLive",
            "mixed-port: 7890\nmode: rule\nrules:\n  - MATCH,DIRECT\n",
        )
        .unwrap();
    index.active_profile_id = Some(prof.id.clone());
    profile_store.save_index(&index).unwrap();

    let trusted_dir = dir.path().join("trusted_bin");
    let untrusted_dir = dir.path().join("untrusted_bin");
    fs::create_dir_all(&trusted_dir).unwrap();
    fs::create_dir_all(&untrusted_dir).unwrap();
    fs::set_permissions(&trusted_dir, fs::Permissions::from_mode(0o755)).unwrap();

    let trusted_bin = trusted_dir.join("mihomo");
    let untrusted_bin = untrusted_dir.join("mihomo");
    #[cfg(target_os = "linux")]
    assert!(std::process::Command::new("rustc")
        .arg("tests/ui_seams/fake_mihomo.rs")
        .arg("-o")
        .arg(&trusted_bin)
        .status()
        .unwrap()
        .success());
    #[cfg(not(target_os = "linux"))]
    fs::write(&trusted_bin, include_str!("fake_mihomo.py")).unwrap();
    fs::copy(&trusted_bin, &untrusted_bin).unwrap();
    fs::set_permissions(&trusted_bin, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(&untrusted_bin, fs::Permissions::from_mode(0o755)).unwrap();

    let svc_sock = dir.path().join("rclash-service.sock");
    let svc_runtime = dir.path().join("svc_runtime");
    let svc_sock_clone = svc_sock.clone();
    let trusted_clone = trusted_dir.clone();
    let svc_task = tokio::spawn(async move {
        let daemon = Arc::new(ServiceDaemon::new(
            BinaryPolicy {
                trusted_dirs: vec![trusted_clone],
                require_root_owner: false,
            },
            svc_runtime,
            Arc::new(NoopRecovery),
        ));
        let _ = daemon.serve_unix(&svc_sock_clone).await;
    });
    for _ in 0..30 {
        if svc_sock.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let track = DualTrackTunManager::new(svc_sock.clone())
        .detect_available_track()
        .await;
    assert!(track.service_reachable);

    let pipeline = OverridePipeline::new(profile_store);
    let validator = MihomoCliValidator {
        mihomo_bin: trusted_bin.clone(),
    };
    let engine = SubprocessScriptEngine::new(PathBuf::new());

    // 1. Start unprivileged CoreSupervisor
    let ctrl_sock = paths.managed_controller_socket();
    let inj_unpriv = RuntimeInjection {
        mixed_port: 7890,
        tun_enable: Some(false),
        external_controller_unix: Some(ctrl_sock.display().to_string()),
        ..Default::default()
    };
    let out1 = pipeline
        .apply_and_commit(&index, &prof, &inj_unpriv, &engine, &validator)
        .await;
    assert!(out1.success);

    let unpriv_ep = CoreEndpoint {
        id: "managed-local".into(),
        name: "Managed".into(),
        transport: EndpointTransport::UnixSocket {
            path: ctrl_sock.clone(),
        },
        secret: None,
        is_auto_discovered: false,
        is_verge_managed: false,
        allow_runtime_config_patch: Some(true),
    };
    let sup1 = CoreSupervisor::spawn_and_wait(
        ManagedCoreConfig {
            engine: CoreEngine::Mihomo,
            paths: paths.clone(),
            binary_path: trusted_bin.clone(),
            runtime_config_path: paths.runtime_config_file(),
            controller_endpoint: unpriv_ep.clone(),
        },
        Duration::from_secs(5),
    )
    .await
    .unwrap();
    let managed1 = ManagedCoreBackend::from_supervisor(sup1);
    assert!(!managed1.is_service_elevated());

    // 2. Transition Unprivileged -> ServiceElevated
    let inj_tun = RuntimeInjection {
        mixed_port: 7890,
        tun_enable: Some(true),
        ..Default::default()
    };
    let out_tun = pipeline
        .apply_and_commit(&index, &prof, &inj_tun, &engine, &validator)
        .await;
    assert!(out_tun.success);
    managed1.stop_managed().await.unwrap();

    let mut ipc = ServiceIpcClient::connect_unix(&svc_sock).await.unwrap();
    let started = ipc
        .start_core(
            trusted_bin.clone(),
            None,
            out_tun.runtime_yaml.unwrap(),
            Vec::new(),
            None,
            None,
        )
        .await
        .unwrap();
    let ctrl_addr = started.controller_addr.unwrap();
    let elev_ep = CoreEndpoint {
        id: "managed-service".into(),
        name: "Managed TUN".into(),
        transport: EndpointTransport::Http {
            base_url: format!("http://{ctrl_addr}"),
            tls_mode: rclash_core::models::TlsMode::SystemRoots,
        },
        secret: started.controller_secret,
        is_auto_discovered: false,
        is_verge_managed: false,
        allow_runtime_config_patch: Some(true),
    };
    let elev_client = Arc::new(MihomoClient::new(elev_ep).unwrap());
    for _ in 0..40 {
        if elev_client.get_version().await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let managed_elev = ManagedCoreBackend::from_service_elevated(
        elev_client,
        ipc,
        trusted_bin.clone(),
        started.pid,
        started.isolated_runtime_dir,
    );
    assert!(managed_elev.is_service_elevated());
    assert_eq!(
        managed_elev.get_version().await.unwrap().version,
        "v1.19.34"
    );

    // 3. Transition ServiceElevated -> Unprivileged
    managed_elev.stop_managed().await.unwrap();
    let out_back = pipeline
        .apply_and_commit(&index, &prof, &inj_unpriv, &engine, &validator)
        .await;
    assert!(out_back.success);
    let sup2 = CoreSupervisor::spawn_and_wait(
        ManagedCoreConfig {
            engine: CoreEngine::Mihomo,
            paths: paths.clone(),
            binary_path: trusted_bin.clone(),
            runtime_config_path: paths.runtime_config_file(),
            controller_endpoint: unpriv_ep.clone(),
        },
        Duration::from_secs(5),
    )
    .await
    .unwrap();
    let managed2 = ManagedCoreBackend::from_supervisor(sup2);
    assert!(!managed2.is_service_elevated());

    // 4. Failure on untrusted binary rolls back cleanly back to unprivileged
    let mut ipc_fail = ServiceIpcClient::connect_unix(&svc_sock).await.unwrap();
    let err = ipc_fail
        .start_core(
            untrusted_bin,
            None,
            "mixed-port: 7890\nmode: rule\n".into(),
            Vec::new(),
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("trusted"));
    assert!(!managed2.is_service_elevated());
    managed2.stop_managed().await.unwrap();

    svc_task.abort();
}

#[gpui::test]
fn global_error_collision_variants_and_managed_onboarding_seams(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let ext_backend: Arc<dyn CoreBackend> = Arc::new(ManagedFakeBackend {
        endpoint: CoreEndpoint {
            id: "verge-user-501".into(),
            name: "Clash Verge Service".into(),
            transport: EndpointTransport::UnixSocket {
                path: PathBuf::from("/tmp/ext-verge-test.sock"),
            },
            secret: None,
            is_auto_discovered: true,
            is_verge_managed: true,
            allow_runtime_config_patch: Some(false),
        },
        ..ManagedFakeBackend::new()
    });

    let store_entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut store = AppStore::new_with_backend(Preferences::default(), paths, ext_backend);
            store.session.capabilities = BackendCapabilities::default();
            store.last_error = Some("Test error visibility".into());
            store.collision_report = Some(CollisionReport {
                collisions: vec![CollisionKind::ClashVergeRunning {
                    endpoint_hint: "/var/run/clash-verge-service/users/501/verge-mihomo.sock"
                        .into(),
                }],
                suggested_port: 7890,
            });
            store
        })
    });

    let (_view, window) =
        cx.add_window_view(|window, cx| ShellView::new(store_entity.clone(), window, cx));
    window.update(|window, _| {
        window.resize(size(px(1120.0), px(760.0)));
    });
    window.run_until_parked();

    // Render TunInterfaceInUse collision + non-Home page (virtualized Connections)
    window.update(|_, cx| {
        store_entity.update(cx, |s, cx| {
            s.collision_report = Some(CollisionReport {
                collisions: vec![CollisionKind::TunInterfaceInUse {
                    device: "utun5".into(),
                }],
                suggested_port: 7890,
            });
            s.set_nav_page(NavPage::Connections, cx);
        });
    });
    window.run_until_parked();

    // Verify clear_error, open_managed_profiles, and start_managed_core without profiles
    window.update(|_, cx| {
        store_entity.update(cx, |s, cx| {
            s.clear_error(cx);
            assert!(s.last_error.is_none());
            s.start_managed_core(cx);
            assert!(s.last_error.is_some());
            s.open_managed_profiles(cx);
            assert_eq!(s.nav_page, NavPage::Profiles);
            assert_eq!(s.profiles_tab, ProfilesTab::Managed);
        });
    });
    window.run_until_parked();
}

#[gpui::test]
async fn outbound_chain_default_probes_single_node_test_and_motion_render(cx: &mut TestAppContext) {
    use rclash_core::models::{ProxyGroup, ProxyNode};

    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let backend: Arc<dyn CoreBackend> = Arc::new(ManagedFakeBackend::new());

    let store_entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut store = AppStore::new_with_backend(Preferences::default(), paths, backend);
            store.core_config.mode = RoutingMode::Rule;
            store.proxies = ProxiesSnapshot {
                groups: vec![
                    ProxyGroup {
                        name: "Sanmao".into(),
                        group_type: "Selector".into(),
                        now: "Auto".into(),
                        all: vec!["Auto".into(), "LeafA".into()],
                        hidden: false,
                        icon: String::new(),
                        delay: None,
                    },
                    ProxyGroup {
                        name: "Auto".into(),
                        group_type: "URLTest".into(),
                        now: "LeafA".into(),
                        all: vec!["LeafA".into()],
                        hidden: false,
                        icon: String::new(),
                        delay: None,
                    },
                    ProxyGroup {
                        name: "GLOBAL".into(),
                        group_type: "Selector".into(),
                        now: "Sanmao".into(),
                        all: vec!["Sanmao".into()],
                        hidden: false,
                        icon: String::new(),
                        delay: None,
                    },
                ],
                nodes: [(
                    "LeafA".into(),
                    ProxyNode {
                        name: "LeafA".into(),
                        node_type: "Shadowsocks".into(),
                        alive: true,
                        udp: true,
                        delay: Some(128),
                    },
                )]
                .into_iter()
                .collect(),
            };
            store.proxies.recompute_group_delays();
            store
        })
    });

    cx.update(|cx| {
        let s = store_entity.read(cx);
        assert_eq!(
            s.service_probes.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec!["google", "github", "youtube", "openai"]
        );
        let outbound = s.active_outbound().unwrap();
        assert_eq!(outbound.chain(), ["Sanmao", "Auto", "LeafA"]);
        assert_eq!(outbound.delay, Some(128));
        assert_eq!(
            s.tray_snapshot().active_outbound.as_deref(),
            Some("Sanmao → LeafA")
        );
    });

    // Global & Direct routing modes
    cx.update(|cx| {
        store_entity.update(cx, |s, _| {
            s.core_config.mode = RoutingMode::Global;
            assert_eq!(
                s.active_outbound().unwrap().chain(),
                ["GLOBAL", "Sanmao", "Auto", "LeafA"]
            );

            s.core_config.mode = RoutingMode::Direct;
            assert!(s.active_outbound().is_none());

            s.core_config.mode = RoutingMode::Rule;
        });
    });

    // Single node latency test
    cx.update(|cx| {
        store_entity.update(cx, |s, cx| s.test_single_proxy_delay("LeafA".into(), cx));
    });
    cx.condition(&store_entity, |store, _| {
        store.session.delays.running.is_empty()
    })
    .await;

    // Render Home and Proxies with testing/probing states and reduce_motion=true
    let (_view, window) =
        cx.add_window_view(|window, cx| ShellView::new(store_entity.clone(), window, cx));
    window.update(|window, _| {
        window.resize(size(px(1120.0), px(760.0)));
    });
    window.run_until_parked();

    window.update(|_, cx| {
        store_entity.update(cx, |s, cx| {
            s.preferences.reduce_motion = true;
            s.testing_groups
                .insert("Sanmao".into(), gpui::Task::ready(()));
            s.session.delays.running.insert("LeafA".into());
            s.service_probes[0].status = ServiceProbeStatus::Probing;
            s.service_probes[1].status = ServiceProbeStatus::Ok(180);
            s.service_probes[2].status = ServiceProbeStatus::Failed;
            s.set_nav_page(NavPage::Home, cx);
        });
    });
    window.run_until_parked();

    window.update(|_, cx| {
        store_entity.update(cx, |s, cx| {
            s.open_proxy_group("Sanmao".into(), cx);
            assert_eq!(s.nav_page, NavPage::Proxies);
            assert_eq!(s.selected_proxy_group.as_deref(), Some("Sanmao"));
        });
    });
    window.run_until_parked();
}

struct StreamingDelayFakeBackend {
    endpoint: CoreEndpoint,
    slow_release: Arc<tokio::sync::Notify>,
}

impl CoreBackend for StreamingDelayFakeBackend {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::managed()
    }
    fn endpoint(&self) -> Option<&CoreEndpoint> {
        Some(&self.endpoint)
    }
    fn get_version(&self) -> BoxFuture<'_, Result<CoreVersion, CoreError>> {
        Box::pin(async {
            Ok(CoreVersion {
                meta: true,
                version: "v1.19.10".into(),
            })
        })
    }
    fn get_configs(&self) -> BoxFuture<'_, Result<CoreConfig, CoreError>> {
        Box::pin(async { Ok(CoreConfig::default()) })
    }
    fn patch_configs(&self, _patch: CoreConfigPatch) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn get_proxies(&self) -> BoxFuture<'_, Result<ProxiesSnapshot, CoreError>> {
        Box::pin(async { Ok(ProxiesSnapshot::default()) })
    }
    fn select_proxy(&self, _g: String, _n: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn test_group_delay(
        &self,
        _g: String,
        _u: String,
        _t: u32,
    ) -> BoxFuture<'_, Result<BTreeMap<String, u32>, CoreError>> {
        Box::pin(async { Ok(BTreeMap::new()) })
    }
    fn test_proxy_delay(
        &self,
        name: String,
        _u: String,
        _t: u32,
    ) -> BoxFuture<'_, Result<u32, CoreError>> {
        let slow_release = self.slow_release.clone();
        Box::pin(async move {
            if name == "SlowNode" {
                slow_release.notified().await;
                return Err(CoreError::HttpStatus {
                    status: 504,
                    body: "timeout".into(),
                });
            }
            Ok(45)
        })
    }
    fn get_proxy_providers(&self) -> BoxFuture<'_, Result<Vec<ProxyProvider>, CoreError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn refresh_proxy_provider(&self, _n: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn get_connections(&self) -> BoxFuture<'_, Result<ConnectionSnapshot, CoreError>> {
        Box::pin(async { Ok(ConnectionSnapshot::default()) })
    }
    fn close_connection(&self, _id: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn close_all_connections(&self) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn get_rules(&self) -> BoxFuture<'_, Result<Vec<RuleEntry>, CoreError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn get_rule_providers(&self) -> BoxFuture<'_, Result<Vec<RuleProvider>, CoreError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn refresh_rule_provider(&self, _n: String) -> BoxFuture<'_, Result<(), CoreError>> {
        Box::pin(async { Ok(()) })
    }
    fn subscribe_traffic(&self) -> BoxStream<'static, Result<TrafficSample, CoreError>> {
        Box::pin(stream::empty())
    }
    fn subscribe_memory(&self) -> BoxStream<'static, Result<MemorySample, CoreError>> {
        Box::pin(stream::empty())
    }
    fn subscribe_connections(&self) -> BoxStream<'static, Result<ConnectionSnapshot, CoreError>> {
        Box::pin(stream::empty())
    }
    fn subscribe_logs(&self, _level: LogLevel) -> BoxStream<'static, Result<LogEntry, CoreError>> {
        Box::pin(stream::empty())
    }
}

#[gpui::test]
async fn group_delay_streams_fast_nodes_before_slow_nodes_finish(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let slow_release = Arc::new(tokio::sync::Notify::new());
    let backend = StreamingDelayFakeBackend {
        endpoint: CoreEndpoint {
            id: "managed-local".into(),
            name: "Rclash Managed Core".into(),
            transport: EndpointTransport::UnixSocket {
                path: PathBuf::from("/tmp/rclash-streaming-test.sock"),
            },
            secret: None,
            is_auto_discovered: false,
            is_verge_managed: false,
            allow_runtime_config_patch: Some(true),
        },
        slow_release: slow_release.clone(),
    };

    let store = cx.update(|cx| {
        cx.set_global(rclash_app::tokio_bridge::TokioBridge::new().unwrap());
        cx.new(|_| {
            let mut s =
                AppStore::new_with_backend(Preferences::default(), paths, Arc::new(backend));
            s.proxies = ProxiesSnapshot {
                groups: vec![ProxyGroup {
                    name: "Proxy".into(),
                    group_type: "Selector".into(),
                    now: "FastNode".into(),
                    all: vec!["FastNode".into(), "SlowNode".into()],
                    ..Default::default()
                }],
                nodes: BTreeMap::from([
                    ("FastNode".into(), ProxyNode::default()),
                    ("SlowNode".into(), ProxyNode::default()),
                ]),
            };
            s
        })
    });

    cx.update(|cx| store.update(cx, |s, cx| s.test_group_delay("Proxy".into(), cx)));

    cx.condition(&store, |store, _| {
        !store.session.delays.running.contains("FastNode")
    })
    .await;

    cx.update(|cx| {
        let store = store.read(cx);
        assert_eq!(store.proxies.nodes["FastNode"].delay, Some(45));
        assert!(store.proxies.nodes["FastNode"].alive);
        assert!(!store.is_node_testing("Proxy", "FastNode"));
        assert!(store.is_node_testing("Proxy", "SlowNode"));
        assert!(store.testing_groups.contains_key("Proxy"));
        assert!(!store.is_group_delay_testing("Proxy"));
        assert_eq!(store.proxies.resolve_node_delay("Proxy"), Some(45));
    });

    slow_release.notify_one();
    cx.condition(&store, |store, _| store.testing_groups.is_empty())
        .await;

    cx.update(|cx| {
        let store = store.read(cx);
        assert_eq!(store.proxies.nodes["SlowNode"].delay, None);
        assert!(!store.proxies.nodes["SlowNode"].alive);
        assert!(!store.is_node_testing("Proxy", "SlowNode"));
        assert!(store.streaming_testing_groups.is_empty());
        assert!(store.last_error.is_none());
    });

    // Start a second group and an independent node, then retire the endpoint
    // before GPUI can deliver any queued results.
    store.update(cx, |s, cx| {
        s.test_group_delay("Proxy".into(), cx);
        s.test_single_proxy_delay("Standalone".into(), cx);
        assert_eq!(s.session.delays.running.len(), 3);
        s.reset_runtime_telemetry();
        assert!(s.testing_groups.is_empty());
        assert!(s.streaming_testing_groups.is_empty());
        assert!(s.session.delays.running.is_empty());
    });
    slow_release.notify_one();
    cx.run_until_parked();
    cx.update(|cx| assert!(store.read(cx).proxies.nodes.is_empty()));
}

#[gpui::test]
fn single_node_test_supports_nested_group_fallback_and_skips_non_testable(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    struct NestedGroupFallbackBackend {
        endpoint: CoreEndpoint,
    }
    impl CoreBackend for NestedGroupFallbackBackend {
        fn capabilities(&self) -> BackendCapabilities {
            BackendCapabilities::managed()
        }
        fn endpoint(&self) -> Option<&CoreEndpoint> {
            Some(&self.endpoint)
        }
        fn get_version(&self) -> BoxFuture<'_, Result<CoreVersion, CoreError>> {
            Box::pin(async {
                Ok(CoreVersion {
                    meta: true,
                    version: "v1.0".into(),
                })
            })
        }
        fn get_configs(&self) -> BoxFuture<'_, Result<CoreConfig, CoreError>> {
            Box::pin(async { Ok(CoreConfig::default()) })
        }
        fn patch_configs(&self, _p: CoreConfigPatch) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async { Ok(()) })
        }
        fn get_proxies(&self) -> BoxFuture<'_, Result<ProxiesSnapshot, CoreError>> {
            Box::pin(async { Ok(ProxiesSnapshot::default()) })
        }
        fn select_proxy(&self, _g: String, _n: String) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async { Ok(()) })
        }
        fn test_group_delay(
            &self,
            _g: String,
            _u: String,
            _t: u32,
        ) -> BoxFuture<'_, Result<BTreeMap<String, u32>, CoreError>> {
            Box::pin(async { Ok(BTreeMap::new()) })
        }
        fn test_proxy_delay(
            &self,
            name: String,
            _u: String,
            _t: u32,
        ) -> BoxFuture<'_, Result<u32, CoreError>> {
            Box::pin(async move {
                if name == "Auto" {
                    Err(CoreError::HttpStatus {
                        status: 400,
                        body: "group delay unsupported".into(),
                    })
                } else if name == "LeafA" {
                    Ok(64)
                } else {
                    Ok(110)
                }
            })
        }
        fn get_proxy_providers(&self) -> BoxFuture<'_, Result<Vec<ProxyProvider>, CoreError>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn refresh_proxy_provider(&self, _n: String) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async { Ok(()) })
        }
        fn get_connections(&self) -> BoxFuture<'_, Result<ConnectionSnapshot, CoreError>> {
            Box::pin(async { Ok(ConnectionSnapshot::default()) })
        }
        fn close_connection(&self, _id: String) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async { Ok(()) })
        }
        fn close_all_connections(&self) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async { Ok(()) })
        }
        fn get_rules(&self) -> BoxFuture<'_, Result<Vec<RuleEntry>, CoreError>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn get_rule_providers(&self) -> BoxFuture<'_, Result<Vec<RuleProvider>, CoreError>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn refresh_rule_provider(&self, _n: String) -> BoxFuture<'_, Result<(), CoreError>> {
            Box::pin(async { Ok(()) })
        }
        fn subscribe_traffic(&self) -> BoxStream<'static, Result<TrafficSample, CoreError>> {
            Box::pin(futures::stream::empty())
        }
        fn subscribe_memory(&self) -> BoxStream<'static, Result<MemorySample, CoreError>> {
            Box::pin(futures::stream::empty())
        }
        fn subscribe_connections(
            &self,
        ) -> BoxStream<'static, Result<ConnectionSnapshot, CoreError>> {
            Box::pin(futures::stream::empty())
        }
        fn subscribe_logs(
            &self,
            _level: LogLevel,
        ) -> BoxStream<'static, Result<LogEntry, CoreError>> {
            Box::pin(futures::stream::empty())
        }
    }

    assert!(!AppStore::is_proxy_delay_testable("REJECT"));
    assert!(!AppStore::is_proxy_delay_testable("剩余流量：100 GB"));
    assert!(AppStore::is_proxy_delay_testable("DIRECT"));
    assert!(AppStore::is_proxy_delay_testable("Auto"));

    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let backend = NestedGroupFallbackBackend {
        endpoint: CoreEndpoint {
            id: "nested".into(),
            name: "Nested".into(),
            transport: EndpointTransport::Http {
                base_url: "http://127.0.0.1:9090".into(),
                tls_mode: rclash_core::models::TlsMode::SystemRoots,
            },
            secret: None,
            is_auto_discovered: false,
            is_verge_managed: false,
            allow_runtime_config_patch: Some(true),
        },
    };
    let store = cx.update(|cx| {
        cx.set_global(rclash_app::tokio_bridge::TokioBridge::new().unwrap());
        cx.new(|_| {
            let mut s =
                AppStore::new_with_backend(Preferences::default(), paths, Arc::new(backend));
            s.proxies = ProxiesSnapshot {
                groups: vec![ProxyGroup {
                    name: "Auto".into(),
                    group_type: "URLTest".into(),
                    now: "LeafA".into(),
                    all: vec!["LeafA".into()],
                    ..Default::default()
                }],
                nodes: BTreeMap::from([("LeafA".into(), ProxyNode::default())]),
            };
            s
        })
    });

    cx.update(|cx| store.update(cx, |s, cx| s.test_single_proxy_delay("REJECT".into(), cx)));
    cx.update(|cx| {
        assert!(store.read(cx).session.delays.running.is_empty());
    });

    cx.update(|cx| store.update(cx, |s, cx| s.test_single_proxy_delay("Auto".into(), cx)));
    // GPUI's virtual timer can expire before the real Tokio worker gets scheduled.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while cx.update(|cx| !store.read(cx).session.delays.running.is_empty()) {
        assert!(
            std::time::Instant::now() < deadline,
            "nested probe timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.run_until_parked();
    }
    cx.update(|cx| {
        let s = store.read(cx);
        assert_eq!(s.proxies.resolve_node_delay("Auto"), Some(64));
        assert_eq!(s.proxies.nodes["LeafA"].delay, Some(64));
    });
}

#[gpui::test]
async fn startup_restores_remembered_routing_mode_and_selections(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let backend: Arc<dyn CoreBackend> = Arc::new(ManagedFakeBackend::new());
    let store_entity = cx.update(|cx| {
        cx.set_global(rclash_app::tokio_bridge::TokioBridge::new().unwrap());
        cx.new(|_| AppStore::new_with_backend(Preferences::default(), paths.clone(), backend))
    });

    cx.update(|cx| {
        store_entity.update(cx, |s, cx| {
            s.set_routing_mode(RoutingMode::Global, cx);
            s.select_proxy_group("Sanmao".into(), cx);
            s.select_proxy("Sanmao".into(), "LeafA".into(), cx);
            s.set_log_level(LogLevel::Debug, cx);
        });
    });

    cx.condition(&store_entity, |s, _| {
        s.session.pending_mode().is_none() && s.session.selections.pending("Sanmao").is_none()
    })
    .await;
    let reloaded = Preferences::load_or_default(&paths.preferences_file());
    assert_eq!(reloaded.routing_mode, RoutingMode::Global);
    assert_eq!(reloaded.selected_proxy_group.as_deref(), Some("Sanmao"));
    assert_eq!(
        reloaded.selected_proxies.get("Sanmao").map(String::as_str),
        Some("LeafA")
    );
    assert_eq!(reloaded.managed_log_level, LogLevel::Debug);

    let restarted = AppStore::new(reloaded, paths);
    assert_eq!(restarted.core_config.mode, RoutingMode::Global);
    assert_eq!(restarted.selected_proxy_group.as_deref(), Some("Sanmao"));
    assert_eq!(restarted.log_level, LogLevel::Debug);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn home_toggles_slide_while_pending_and_revert_on_failure(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let store = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut store = AppStore::new_with_backend(
                Preferences::default(),
                paths,
                Arc::new(ManagedFakeBackend::new()),
            );
            store.preferences.reduce_motion = false;
            store.core_config.tun.get_or_insert_default().enable = true;
            store
        })
    });
    let executor = cx.executor();
    let (_, window) = cx.add_window_view(|window, cx| ShellView::new(store.clone(), window, cx));
    window.update(|window, _| window.resize(size(px(1120.), px(760.))));
    window.run_until_parked();
    executor.advance_clock(std::time::Duration::from_secs(1));
    window.update(|_, cx| store.update(cx, |_, cx| cx.notify()));
    window.run_until_parked();
    let tracks = ["home-sysproxy-toggle", "home-tun-toggle"];
    let thumbs = ["home-sysproxy-toggle-thumb", "home-tun-toggle-thumb"];
    let bounds = tracks.map(|id| window.debug_bounds(id).unwrap());
    let start = thumbs.map(|id| window.debug_bounds(id).unwrap().origin.x);
    let frame = |window: &mut gpui::VisualTestContext, busy, ms| {
        executor.advance_clock(std::time::Duration::from_millis(ms));
        window.update(|_, cx| {
            store.update(cx, |s, cx| {
                s.sysproxy_busy = busy;
                s.tun_busy = busy;
                assert!(!s.tray_snapshot().tun_enabled);
                assert!(!s.tray_snapshot().sysproxy_enabled);
                cx.notify();
            });
        });
        window.run_until_parked();
        assert_eq!(tracks.map(|id| window.debug_bounds(id).unwrap()), bounds);
        thumbs.map(|id| window.debug_bounds(id).unwrap().origin.x)
    };
    assert_eq!(frame(window, true, 0), start);
    let middle = frame(window, true, 50);
    let end = frame(window, true, 200);
    for i in 0..2 {
        assert!(start[i] < middle[i] && middle[i] < end[i]);
    }
    assert_eq!(frame(window, false, 0), end);
    assert_eq!(frame(window, false, 250), start);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn compact_navigation_uses_window_zoom_and_preserves_sidebar(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let store = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let prefs = Preferences {
                reduce_motion: true,
                sidebar_width: 180.0,
                ..Preferences::default()
            };
            AppStore::new_with_backend(prefs, paths, Arc::new(ManagedFakeBackend::new()))
        })
    });
    let (_, window) = cx.add_window_view(|window, cx| ShellView::new(store.clone(), window, cx));
    for (width, zoom, bottom) in [
        (320., 1., true),
        (390., 1., true),
        (720., 1.25, true),
        (720., 1., false),
        (904., 1., false),
    ] {
        window.simulate_resize(size(px(width), px(760.)));
        window.update(|_, cx| {
            store.update(cx, |s, cx| {
                s.nav_page = NavPage::Home;
                s.ingest_log_batch(vec![LogEntry {
                    level: LogLevel::Info,
                    payload: "wide log entry ".repeat(30),
                    timestamp_secs: 1,
                }]);
                s.preferences.ui_zoom = zoom;
                cx.notify();
            });
        });
        window.run_until_parked();
        let compact_sidebar = !bottom && width / zoom < rclash_app::tokens::DESKTOP_BREAKPOINT;
        let home = window.debug_bounds("nav-Home").unwrap();
        let settings = window.debug_bounds("nav-Settings").unwrap();
        let page = window.debug_bounds("main-scroll-area").unwrap();
        if bottom {
            let proxies = window.debug_bounds("nav-Proxies").unwrap();
            let connections = window.debug_bounds("nav-Connections").unwrap();
            assert_eq!(home.top(), settings.top());
            assert!(home.right() < proxies.left());
            assert!(proxies.right() < connections.left());
            assert!(connections.right() < settings.left());
            for hidden in ["nav-Profiles", "nav-Rules", "nav-Logs"] {
                assert!(window.debug_bounds(hidden).is_none());
            }
            assert!(page.bottom() <= home.top());
            assert_eq!(page.size.width, px(width));
        } else {
            assert_eq!(home.left(), settings.left());
            assert!(home.bottom() < settings.top());
            let expected_sidebar_w = if compact_sidebar {
                if cfg!(target_os = "macos") {
                    rclash_app::tokens::SIDEBAR_COLLAPSED_W_MACOS
                } else {
                    rclash_app::tokens::SIDEBAR_COLLAPSED_W
                }
            } else {
                180.
            };
            assert_eq!(page.left(), px(expected_sidebar_w));
        }
        let status = window.debug_bounds("home-status-row").unwrap();
        let mark = window.debug_bounds("home-connection-mark").unwrap();
        assert_eq!(mark.left(), status.left());
        assert!(mark.size.width > px(0.) && mark.size.height <= status.size.height);
        if width <= 390. {
            assert!(mark.size.width < px(rclash_app::tokens::HOME_MARK_W));
        }
        let controls = window.debug_bounds("home-controls").unwrap();
        assert_eq!(status.left(), controls.left());
        assert_eq!(status.right(), controls.right());
        assert!(status.bottom() < controls.top());
        if width == 904. {
            assert!(controls.size.height < px(50.));
        }
        let logs = if bottom {
            for (selector, target) in [
                ("nav-Proxies", NavPage::Proxies),
                ("subnav-Profiles", NavPage::Profiles),
                ("nav-Connections", NavPage::Connections),
                ("subnav-Rules", NavPage::Rules),
            ] {
                let tab = window.debug_bounds(selector).unwrap();
                window.simulate_click(tab.center(), Default::default());
                window.run_until_parked();
                window.update(|_, cx| assert_eq!(store.read(cx).nav_page, target));
            }
            window.debug_bounds("subnav-Logs").unwrap()
        } else {
            window.debug_bounds("nav-Logs").unwrap()
        };
        window.simulate_click(logs.center(), Default::default());
        window.run_until_parked();
        let card = window.debug_bounds("log-card").unwrap();
        let row = window.debug_bounds("log-first-row").unwrap();
        assert!(row.top() - card.top() >= px(8.) * zoom);
        assert!(row.left() - card.left() >= px(8.) * zoom);
        assert!(row.right() < card.right());
        window.update(|_, cx| {
            let s = store.read(cx);
            assert_eq!(s.nav_page, NavPage::Logs);
            assert_eq!(s.sidebar_collapsed(), compact_sidebar);
            assert!(!s.preferences.sidebar_collapsed);
            assert_eq!(s.preferences.sidebar_width, 180.);
        });
    }
}

#[cfg(debug_assertions)]
#[gpui::test]
fn subscription_actions_stay_aligned_across_layouts(cx: &mut TestAppContext) {
    use rclash_app::state::SubscriptionTask;
    use rclash_core::models::{Profile, ProfileKind, SubscriptionUserinfo};

    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let store = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut s = AppStore::new_with_backend(
                Preferences::default(),
                paths,
                Arc::new(ManagedFakeBackend::new()),
            );
            s.preferences.reduce_motion = true;
            s.nav_page = NavPage::Profiles;
            s.profiles_tab = ProfilesTab::Managed;
            s.profile_index.active_profile_id = Some("one".into());
            s.profile_index.profiles = ["one", "two"]
                .into_iter()
                .map(|id| Profile {
                    id: id.into(),
                    name: "Long subscription name ".repeat(4),
                    kind: ProfileKind::Subscription {
                        schedule: Default::default(),
                        url: "https://example.invalid".into(),
                        update_interval_mins: None,
                        user_agent: None,
                        proxy_mode: None,
                        userinfo: Some(SubscriptionUserinfo {
                            total: 500 << 30,
                            download: 25 << 30,
                            ..Default::default()
                        }),
                    },
                    updated_at: None,
                    overrides: vec![],
                    proxy_chains: Default::default(),
                })
                .collect();
            s.subscription_task = Some(SubscriptionTask::Refresh("two".into()));
            s
        })
    });
    let (_, window) = cx.add_window_view(|window, cx| ShellView::new(store.clone(), window, cx));
    for width in [1120., 850., 390.] {
        window.simulate_resize(size(px(width), px(850.)));
        window.run_until_parked();
        let first = window.debug_bounds("refresh-sub-one").unwrap();
        let second = window.debug_bounds("refresh-sub-two").unwrap();
        let row = window.debug_bounds("profile-card-one").unwrap();
        assert_eq!(first.right(), second.right());
        assert!(first.right() <= row.right() && row.right() <= px(width));
        assert!(first.bottom() < second.top());
        assert!(first.size.height >= px(28.));
        window.simulate_click(first.center(), Default::default());
        window.run_until_parked();
        window.update(|_, cx| {
            let s = store.read(cx);
            assert!(s.selected_profile_id.is_none());
            assert!(matches!(
                &s.subscription_task,
                Some(SubscriptionTask::Refresh(id)) if id == "two"
            ));
        });
    }
}
