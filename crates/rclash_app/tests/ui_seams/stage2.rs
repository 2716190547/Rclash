use futures::future::BoxFuture;
use futures::stream::{self, BoxStream};
use gpui::{
    point, px, size, AppContext as _, AssetSource, Decorations, TestAppContext, WindowDecorations,
};
use rclash_app::assets::AppAssets;
use rclash_app::platform::{
    should_render_client_window_controls, titlebar_options, window_decorations,
};
use rclash_app::state::{AppStore, NavPage};
use rclash_app::theme;
use rclash_app::tray::{build_menu_spec, TrayMenuSpec, TraySnapshot};
use rclash_app::views::shell::ShellView;
use rclash_core::config::{AppPaths, Preferences, SupportedLocale};
use rclash_core::models::{
    ConnectionSnapshot, CoreConfig, CoreConfigPatch, CoreEndpoint, CoreVersion, EndpointTransport,
    LogEntry, LogLevel, MemorySample, ProxiesSnapshot, ProxyGroup, ProxyNode, ProxyProvider,
    RoutingMode, RuleEntry, RuleProvider, TrafficSample,
};
use rclash_core::traits::CoreBackend;
use rclash_core::{BackendCapabilities, CoreError};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

struct FakeCoreBackend {
    caps: BackendCapabilities,
    endpoint: CoreEndpoint,
    selected: Mutex<Vec<(String, String)>>,
    modes: Mutex<Vec<RoutingMode>>,
    version_requests: AtomicUsize,
    rule_requests: AtomicUsize,
    proxy_updates: AtomicUsize,
    rule_updates: AtomicUsize,
    traffic_subscriptions: AtomicUsize,
}

impl FakeCoreBackend {
    fn new(caps: BackendCapabilities) -> Self {
        Self {
            caps,
            endpoint: CoreEndpoint {
                id: "fake".into(),
                name: "Fake Mihomo".into(),
                transport: EndpointTransport::UnixSocket {
                    path: PathBuf::from("/tmp/fake.sock"),
                },
                secret: None,
                is_auto_discovered: true,
                is_verge_managed: !caps.is_managed,
                allow_runtime_config_patch: None,
            },
            selected: Mutex::new(Vec::new()),
            modes: Mutex::new(Vec::new()),
            version_requests: AtomicUsize::new(0),
            rule_requests: AtomicUsize::new(0),
            proxy_updates: AtomicUsize::new(0),
            rule_updates: AtomicUsize::new(0),
            traffic_subscriptions: AtomicUsize::new(0),
        }
    }
}

impl CoreBackend for FakeCoreBackend {
    fn capabilities(&self) -> BackendCapabilities {
        self.caps
    }
    fn endpoint(&self) -> Option<&CoreEndpoint> {
        Some(&self.endpoint)
    }
    fn get_version(&self) -> BoxFuture<'_, Result<CoreVersion, CoreError>> {
        self.version_requests.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            Ok(CoreVersion {
                meta: true,
                version: self.endpoint.name.clone(),
            })
        })
    }
    fn get_configs(&self) -> BoxFuture<'_, Result<CoreConfig, CoreError>> {
        Box::pin(async { Ok(CoreConfig::default()) })
    }
    fn patch_configs(&self, patch: CoreConfigPatch) -> BoxFuture<'_, Result<(), CoreError>> {
        if let Some(m) = patch.mode {
            self.modes.lock().unwrap().push(m);
        }
        Box::pin(async { Ok(()) })
    }
    fn get_proxies(&self) -> BoxFuture<'_, Result<ProxiesSnapshot, CoreError>> {
        Box::pin(async { Ok(sample_proxies()) })
    }
    fn select_proxy(&self, group: String, node: String) -> BoxFuture<'_, Result<(), CoreError>> {
        self.selected.lock().unwrap().push((group, node));
        Box::pin(async { Ok(()) })
    }
    fn test_group_delay(
        &self,
        _group: String,
        _url: String,
        _timeout_ms: u32,
    ) -> BoxFuture<'_, Result<BTreeMap<String, u32>, CoreError>> {
        Box::pin(async { Ok(BTreeMap::new()) })
    }
    fn test_proxy_delay(
        &self,
        _name: String,
        _url: String,
        _timeout_ms: u32,
    ) -> BoxFuture<'_, Result<u32, CoreError>> {
        Box::pin(async { Ok(45) })
    }
    fn get_proxy_providers(&self) -> BoxFuture<'_, Result<Vec<ProxyProvider>, CoreError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn refresh_proxy_provider(&self, _name: String) -> BoxFuture<'_, Result<(), CoreError>> {
        self.proxy_updates.fetch_add(1, Ordering::Relaxed);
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
        self.rule_requests.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(Vec::new()) })
    }
    fn get_rule_providers(&self) -> BoxFuture<'_, Result<Vec<RuleProvider>, CoreError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn refresh_rule_provider(&self, _name: String) -> BoxFuture<'_, Result<(), CoreError>> {
        self.rule_updates.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(()) })
    }
    fn subscribe_traffic(&self) -> BoxStream<'static, Result<TrafficSample, CoreError>> {
        self.traffic_subscriptions.fetch_add(1, Ordering::Relaxed);
        Box::pin(futures::StreamExt::chain(
            stream::iter([Ok(TrafficSample {
                up: 42,
                ..Default::default()
            })]),
            stream::pending(),
        ))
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

fn sample_proxies() -> ProxiesSnapshot {
    let mut nodes = BTreeMap::new();
    nodes.insert(
        "Tokyo-01".into(),
        ProxyNode {
            name: "Tokyo-01".into(),
            node_type: "VLESS".into(),
            alive: true,
            udp: true,
            delay: Some(42),
        },
    );
    nodes.insert(
        "US-West-01".into(),
        ProxyNode {
            name: "US-West-01".into(),
            node_type: "Trojan".into(),
            alive: true,
            udp: true,
            delay: Some(165),
        },
    );
    ProxiesSnapshot {
        groups: vec![ProxyGroup {
            name: "Proxy".into(),
            group_type: "Selector".into(),
            now: "Tokyo-01".into(),
            all: vec!["Tokyo-01".into(), "US-West-01".into()],
            hidden: false,
            icon: String::new(),
            delay: Some(42),
        }],
        nodes,
    }
}

#[::core::prelude::v1::test]
fn platform_chrome_and_assets_contracts() {
    let server = Decorations::Server;
    let client = Decorations::Client {
        tiling: gpui::Tiling::default(),
    };
    assert!(!should_render_client_window_controls(
        true, false, server, false
    ));
    assert!(should_render_client_window_controls(
        false, true, server, false
    ));
    assert!(!should_render_client_window_controls(
        false, false, server, false
    ));
    assert!(should_render_client_window_controls(
        false, false, client, false
    ));
    assert!(!should_render_client_window_controls(
        false, false, client, true
    ));

    if cfg!(target_os = "macos") {
        let opts = titlebar_options("Rclash", 12.0).unwrap();
        assert!(opts.appears_transparent);
        assert_eq!(opts.traffic_light_position, Some(point(px(14.), px(12.))));
        use rclash_app::tokens::{MACOS_TRAFFIC_LIGHT_GAP, SIDEBAR_COLLAPSED_W_MACOS};
        let buttons_width = 3.0 * 14.0 + 2.0 * MACOS_TRAFFIC_LIGHT_GAP;
        assert_eq!(SIDEBAR_COLLAPSED_W_MACOS, 2.0 * 14.0 + buttons_width);
    } else if cfg!(not(target_os = "windows")) {
        assert_eq!(window_decorations(), Some(WindowDecorations::Server));
    }

    let assets = AppAssets;
    assert!(assets.load("icons/house.svg").unwrap().is_some());
    assert!(assets.load("icons/globe.svg").unwrap().is_some());
    assert!(assets.load("icons/arrow-down.svg").unwrap().is_some());
    assert!(assets.load("icons/arrow-up.svg").unwrap().is_some());
    assert!(assets.load("nonexistent-icon.svg").unwrap().is_none());
}

#[::core::prelude::v1::test]
fn tray_menu_builds_without_sysproxy_in_phase1() {
    let snap = TraySnapshot {
        routing_mode: RoutingMode::Rule,
        capabilities: BackendCapabilities {
            allow_runtime_config_patch: true,
            ..Default::default()
        },
        connected: true,
        is_reconnecting: false,
        sysproxy_enabled: false,
        tun_enabled: false,
        mixed_port: 7890,
        active_outbound: Some("Proxy → Tokyo-01".into()),
        selector_groups: vec![(
            "Proxy".into(),
            "Tokyo-01".into(),
            vec!["Tokyo-01".into(), "US-West-01".into()],
        )],
        locale: SupportedLocale::En,
        menubar_speed_enabled: false,
    };
    let spec = build_menu_spec(&snap);
    // Open, Sep, Mode submenu, Sep, Proxy submenu, Sep, Quit
    assert!(!spec.iter().any(|entry| matches!(
        entry,
        TrayMenuSpec::Action { label, .. } if label == "System Proxy" || label == "TUN Mode"
    )));
    assert_eq!(spec.len(), 7);
}

fn refresh_fixture(
    cx: &mut TestAppContext,
) -> (
    gpui::Entity<AppStore>,
    Arc<FakeCoreBackend>,
    tempfile::TempDir,
) {
    cx.executor().allow_parking();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let backend = Arc::new(FakeCoreBackend::new(BackendCapabilities::default()));
    let store = cx.update(|cx| {
        cx.set_global(rclash_app::tokio_bridge::TokioBridge::new().unwrap());
        cx.new(|_| AppStore::new_with_backend(Preferences::default(), paths, backend.clone()))
    });
    store.update(cx, |s, _| {
        s.window_open = true;
        s.exit_ip_loading = true;
        s.service_probes.clear();
    });
    (store, backend, dir)
}

#[gpui::test]
async fn successful_refresh_restores_missing_streams_without_replacing_live_ones(
    cx: &mut TestAppContext,
) {
    let (store, backend, _dir) = refresh_fixture(cx);
    store.update(cx, |s, cx| {
        s.nav_page = NavPage::Home;
        s.refresh_all_snapshot(cx);
    });
    cx.condition(&store, |s, _| {
        !s.refreshing_snapshot() && s.latest_traffic.up == 42
    })
    .await;
    store.update(cx, |s, cx| {
        assert!(s.current_stream_plan.traffic_ws);
        s.refresh_all_snapshot(cx);
    });
    cx.condition(&store, |s, _| !s.refreshing_snapshot()).await;
    assert_eq!(backend.traffic_subscriptions.load(Ordering::Relaxed), 1);
}

#[gpui::test]
async fn provider_refreshes_deduplicate_by_kind_and_name(cx: &mut TestAppContext) {
    let (store, backend, _dir) = refresh_fixture(cx);
    store.update(cx, |s, cx| {
        for _ in 0..4 {
            s.refresh_proxy_provider("shared".into(), cx);
            s.refresh_rule_provider("shared".into(), cx);
        }
        s.refresh_rule_provider("second".into(), cx);
        assert_eq!(s.refreshing_proxy_providers.len(), 1);
        assert_eq!(s.refreshing_rule_providers.len(), 2);
    });
    cx.condition(&store, |s, _| {
        s.refreshing_proxy_providers.is_empty()
            && s.refreshing_rule_providers.is_empty()
            && !s.refreshing_snapshot()
            && !s.refreshing_rules()
    })
    .await;
    assert_eq!(backend.proxy_updates.load(Ordering::Relaxed), 1);
    assert_eq!(backend.rule_updates.load(Ordering::Relaxed), 2);
    assert_eq!(backend.version_requests.load(Ordering::Relaxed), 1);
    assert_eq!(backend.rule_requests.load(Ordering::Relaxed), 2);
}

#[gpui::test]
async fn rules_refresh_coalesces_bursts_and_cancels_on_close(cx: &mut TestAppContext) {
    let (store, backend, _dir) = refresh_fixture(cx);
    store.update(cx, |s, cx| {
        for _ in 0..8 {
            s.refresh_rules_and_providers(cx);
        }
        assert!(s.refreshing_rules());
    });
    cx.condition(&store, |s, _| !s.refreshing_rules()).await;
    assert_eq!(backend.rule_requests.load(Ordering::Relaxed), 2);
    store.update(cx, |s, cx| {
        s.refresh_rules_and_providers(cx);
        s.refresh_rule_provider("one".into(), cx);
        s.set_window_open(false, cx);
        assert!(!s.refreshing_rules());
        assert!(s.refreshing_rule_providers.is_empty());
    });
}

#[gpui::test]
async fn snapshot_refresh_coalesces_bursts_and_drops_pending_work_on_reset(
    cx: &mut TestAppContext,
) {
    let (store, backend, _dir) = refresh_fixture(cx);
    cx.update(|cx| {
        store.update(cx, |s, cx| {
            for _ in 0..8 {
                s.refresh_all_snapshot(cx);
            }
            assert!(s.refreshing_snapshot());
        });
    });
    cx.condition(&store, |s, _| !s.refreshing_snapshot()).await;
    assert_eq!(backend.version_requests.load(Ordering::Relaxed), 2);

    let mut replacement = FakeCoreBackend::new(BackendCapabilities::default());
    replacement.endpoint.name = "Replacement".into();
    let replacement = Arc::new(replacement);
    cx.update(|cx| {
        store.update(cx, |s, cx| {
            assert_eq!(s.session.version.as_ref().unwrap().version, "Fake Mihomo");
            s.refresh_all_snapshot(cx);
            s.refresh_all_snapshot(cx);
            s.reset_runtime_telemetry();
            assert!(!s.refreshing_snapshot());
            assert!(s.session.version.is_none());
            s.session.connect(
                replacement.clone(),
                rclash_state::HostCapabilities::default(),
            );
            s.exit_ip_loading = true;
            s.refresh_all_snapshot(cx);
        });
    });
    cx.condition(&store, |s, _| !s.refreshing_snapshot()).await;
    assert_eq!(replacement.version_requests.load(Ordering::Relaxed), 1);
    cx.update(|cx| {
        assert_eq!(
            store.read(cx).session.version.as_ref().unwrap().version,
            "Replacement"
        )
    });
}

#[gpui::test]
fn shell_store_navigation_and_window_close_stream_suspension(cx: &mut TestAppContext) {
    let backend = Arc::new(FakeCoreBackend::new(BackendCapabilities {
        allow_runtime_config_patch: true,
        ..Default::default()
    }));
    let backend_dyn: Arc<dyn CoreBackend> = backend.clone();

    let mut prefs = Preferences::default();
    prefs.macos_menubar_speed = false;
    let paths = AppPaths {
        config_dir: PathBuf::from("/tmp/rclash-test"),
        data_dir: PathBuf::from("/tmp/rclash-test"),
    };

    let store_entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut store = AppStore::new_with_backend(prefs, paths, backend_dyn);
            store.proxies = sample_proxies();
            store.selected_proxy_group = Some("Proxy".into());
            store
        })
    });

    let (_view, window) =
        cx.add_window_view(|window, cx| ShellView::new(store_entity.clone(), window, cx));
    window.update(|window, _| {
        window.resize(size(px(1024.0), px(760.0)));
    });
    window.run_until_parked();

    for page in [NavPage::Proxies, NavPage::Profiles, NavPage::Settings] {
        window.update(|_, cx| {
            store_entity.update(cx, |store, cx| {
                store.set_nav_page(page, cx);
            });
        });
        window.run_until_parked();
    }

    // Resize below PROXIES_SPLIT_BREAKPOINT (820px) to verify narrow layout
    window.update(|window, cx| {
        window.resize(size(px(700.0), px(720.0)));
        store_entity.update(cx, |store, cx| {
            store.set_nav_page(NavPage::Proxies, cx);
        });
    });
    window.run_until_parked();

    cx.update(|cx| {
        store_entity.update(cx, |store, cx| {
            store.set_window_open(true, cx);
            store.set_nav_page(NavPage::Home, cx);
        });
        assert!(store_entity.read(cx).current_stream_plan.traffic_ws);
        assert!(store_entity.read(cx).current_stream_plan.memory_ws);

        store_entity.update(cx, |store, cx| {
            store.open_proxy_group("Proxy".into(), cx);
            assert_eq!(store.nav_page, NavPage::Proxies);
            let plan = store.current_stream_plan;
            assert!(plan.traffic_ws);
            assert!(!plan.memory_ws && !plan.home_connections_poll_3s);
        });

        // Selecting a proxy updates store and calls FakeCoreBackend
        store_entity.update(cx, |store, cx| {
            store.select_proxy("Proxy".into(), "US-West-01".into(), cx);
            store.set_routing_mode(RoutingMode::Global, cx);
            store.set_command_palette_open(true, cx);
        });
        assert!(store_entity.read(cx).command_palette_open);
        assert_eq!(store_entity.read(cx).proxies.groups[0].now, "Tokyo-01");
        assert_eq!(
            store_entity.read(cx).session.selections.pending("Proxy"),
            Some("US-West-01")
        );
    });

    cx.run_until_parked();
    cx.update(|cx| assert_eq!(store_entity.read(cx).proxies.groups[0].now, "US-West-01"));
    assert_eq!(
        *backend.selected.lock().unwrap(),
        vec![("Proxy".to_string(), "US-West-01".to_string())]
    );
    assert_eq!(*backend.modes.lock().unwrap(), vec![RoutingMode::Global]);

    cx.update(|cx| {
        // Seed transient UI caches to verify lightweight close mode trims them.
        store_entity.update(cx, |store, _| {
            use rclash_core::models::{ConnectionSortColumn, SortDirection};
            store.connections_search = "test".into();
            store.connections_sort = vec![(ConnectionSortColumn::Host, SortDirection::Ascending)];
            store.log_search = "warn".into();
            store.logs_copied_feedback = true;
            store.log_buffer.push(LogEntry {
                level: LogLevel::Info,
                payload: "transient log".into(),
                timestamp_secs: 0,
            });
            store.rules = Arc::new(
                vec![RuleEntry {
                    rule_type: "DOMAIN".into(),
                    payload: "example.com".into(),
                    proxy: "DIRECT".into(),
                    size: Some(0),
                }]
                .into(),
            );
            store.filtered_rule_indices = Some(Arc::new(vec![0]));
            store.rule_providers.push(RuleProvider::default());
        });
        assert_eq!(store_entity.read(cx).log_buffer.len(), 1);
        assert_eq!(store_entity.read(cx).rules.len(), 1);

        // Closing window suspends all WebSocket streams when menubar speed is off and trims UI caches.
        store_entity.update(cx, |store, cx| {
            store.set_window_open(false, cx);
        });
        assert_eq!(
            store_entity.read(cx).current_stream_plan.active_ws_count(),
            0
        );
        assert!(store_entity.read(cx).log_buffer.is_empty());
        assert!(store_entity.read(cx).rules.is_empty());
        assert!(store_entity.read(cx).filtered_rule_indices.is_none());
        assert!(store_entity.read(cx).rule_providers.is_empty());
        assert!(store_entity.read(cx).connections_rows.is_empty());
        assert!(store_entity.read(cx).connections_search.is_empty());
        assert!(store_entity.read(cx).connections_sort.is_empty());
        assert!(store_entity.read(cx).log_search.is_empty());
        assert!(!store_entity.read(cx).logs_copied_feedback);
    });
}

#[gpui::test]
fn sidebar_and_home_render_cleanly_across_zooms_and_collapse(cx: &mut TestAppContext) {
    let backend: Arc<dyn CoreBackend> =
        Arc::new(FakeCoreBackend::new(BackendCapabilities::default()));
    let prefs = Preferences::default();
    let paths = AppPaths {
        config_dir: PathBuf::from("/tmp/rclash-zoom-test"),
        data_dir: PathBuf::from("/tmp/rclash-zoom-test"),
    };

    let store_entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut store = AppStore::new_with_backend(prefs, paths, backend);
            store.proxies = sample_proxies();
            store.selected_proxy_group = Some("Proxy".into());
            store
        })
    });

    let (_view, window) =
        cx.add_window_view(|window, cx| ShellView::new(store_entity.clone(), window, cx));

    for zoom in [0.8_f32, 1.0, 1.3] {
        window.update(|window, cx| {
            window.resize(size(px(1120.0), px(760.0)));
            store_entity.update(cx, |s, cx| {
                s.set_ui_zoom(zoom, cx);
            });
        });
        window.run_until_parked();

        for collapsed in [false, true] {
            window.update(|_, cx| {
                store_entity.update(cx, |s, cx| {
                    if s.sidebar_collapsed() != collapsed {
                        s.toggle_sidebar(cx);
                    }
                    s.set_nav_page(NavPage::Home, cx);
                });
            });
            window.run_until_parked();

            window.update(|_, cx| {
                store_entity.update(cx, |s, cx| {
                    s.set_nav_page(NavPage::Proxies, cx);
                });
            });
            window.run_until_parked();
        }
    }
}
