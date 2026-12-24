use futures::future::BoxFuture;
use futures::stream::{self, BoxStream};
use gpui::{px, size, AppContext as _, TestAppContext};
use rclash_app::state::{AppStore, EditorTarget, NavPage, ProfilesTab, SubscriptionTask};
use rclash_app::theme::{self, ThemeColors};
use rclash_app::views::shell::ShellView;
use rclash_backend::{
    compute_yaml_diff, ImportReport, ImportedCoreSettings, PipelineOutcome, ProfileStore,
    SkippedImportItem,
};
use rclash_core::config::{AppPaths, Preferences, CUSTOM_PALETTE_ID};
use rclash_core::models::{
    ConnectionDetail, ConnectionMetadata, ConnectionRecord, ConnectionSnapshot, CoreConfig,
    CoreConfigPatch, CoreEndpoint, CoreVersion, EndpointTransport, LogEntry, LogLevel,
    MemorySample, OverrideKind, ProxiesSnapshot, ProxyProvider, RoutingMode, RuleEntry,
    RuleProvider, SubscriptionUserinfo, TrafficSample,
};
use rclash_core::traits::CoreBackend;
use rclash_core::{BackendCapabilities, CoreError};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

struct Stage34FakeBackend {
    endpoint: CoreEndpoint,
}

impl Stage34FakeBackend {
    fn new() -> Self {
        Self {
            endpoint: CoreEndpoint {
                id: "fake-s34".into(),
                name: "Fake Mihomo S34".into(),
                transport: EndpointTransport::UnixSocket {
                    path: PathBuf::from("/tmp/fake-s34.sock"),
                },
                secret: None,
                is_auto_discovered: true,
                is_verge_managed: false,
                allow_runtime_config_patch: Some(true),
            },
        }
    }
}

impl CoreBackend for Stage34FakeBackend {
    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::default()
    }
    fn endpoint(&self) -> Option<&CoreEndpoint> {
        Some(&self.endpoint)
    }
    fn get_version(&self) -> BoxFuture<'_, Result<CoreVersion, CoreError>> {
        Box::pin(async {
            Ok(CoreVersion {
                meta: true,
                version: "v1.19.34".into(),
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
        _n: String,
        _u: String,
        _t: u32,
    ) -> BoxFuture<'_, Result<u32, CoreError>> {
        Box::pin(async { Ok(25) })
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
fn rule_filters_follow_the_latest_input_and_snapshot(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let store = cx.new(|_| AppStore::new(Preferences::default(), paths));
    let rule = |payload: &str| RuleEntry {
        payload: payload.into(),
        ..Default::default()
    };
    let debounce = std::time::Duration::from_millis(rclash_backend::SEARCH_DEBOUNCE_MS);
    store.update(cx, |s, cx| {
        s.set_rules(vec![rule("one"), rule("two")], cx);
        assert!(s.filtered_rule_indices.is_none());
        s.set_rules_search("one".into(), cx);
        s.set_rules_search("TWO".into(), cx);
    });
    cx.dispatcher.advance_clock(debounce);
    cx.run_until_parked();
    store.update(cx, |s, cx| {
        assert_eq!(s.filtered_rule_indices.as_ref().unwrap().as_slice(), &[1]);
        s.set_rules_search("one".into(), cx);
        s.set_rules(vec![rule("two")], cx);
    });
    cx.dispatcher.advance_clock(debounce);
    cx.run_until_parked();
    store.update(cx, |s, cx| {
        assert!(s.filtered_rule_indices.as_ref().unwrap().is_empty());
        s.set_rules_search("two".into(), cx);
        s.set_rules_search(" ".into(), cx);
        assert!(s.filtered_rule_indices.is_none());
    });
    cx.dispatcher.advance_clock(debounce);
    cx.run_until_parked();
    store.update(cx, |s, cx| {
        assert!(s.filtered_rule_indices.is_none());
        s.set_rules_search("two".into(), cx);
        s.trim_caches_for_lightweight_mode();
    });
    cx.dispatcher.advance_clock(debounce);
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(store.read(cx).filtered_rule_indices.is_none());
        assert!(store.read(cx).rules_search.is_empty());
    });
}

#[gpui::test]
fn log_refresh_follows_visible_changes_and_live_count(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = cx.new(|_| {
        AppStore::new(
            Preferences::default(),
            AppPaths {
                config_dir: dir.path().join("cfg"),
                data_dir: dir.path().join("data"),
            },
        )
    });
    let log = |text: &str| LogEntry {
        level: LogLevel::Info,
        payload: text.into(),
        timestamp_secs: 0,
    };
    store.update(cx, |s, cx| {
        s.log_buffer = rclash_core::buffers::LogBuffer::new(2);
        s.set_log_search("hit".into(), cx);
        assert!(s.visible_logs().is_empty());
        assert!(s.ingest_log_batch(vec![log("skip"), log("skip")]));
        assert!(!s.ingest_log_batch(vec![log("skip")]));
        assert!(s.ingest_log_batch(vec![log("hit"), log("skip")]));
        assert!(s.ingest_log_batch(vec![log("skip")])); // evicts the only match
        assert!(s.visible_logs().is_empty());
        s.toggle_log_pause(cx);
        assert!(!s.ingest_log_batch(vec![log("hit")]));
        assert!(s.visible_logs().is_empty());
        s.set_log_search(String::new(), cx);
        assert!(s.visible_logs().iter().all(|row| row.payload == "skip"));
        s.set_log_search("hit".into(), cx);
        s.toggle_log_pause(cx);
        assert_eq!(s.visible_logs().len(), 1);
        s.toggle_log_pause(cx);
        s.clear_logs(cx);
        assert!(s.log_paused());
        assert!(s.visible_logs().is_empty());
    });
}

#[gpui::test]
fn stage3_high_load_connections_rules_logs_and_custom_theme(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let backend: Arc<dyn CoreBackend> = Arc::new(Stage34FakeBackend::new());

    let store_entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut store = AppStore::new_with_backend(Preferences::default(), paths, backend);
            store.core_config.mode = RoutingMode::Rule;
            store
        })
    });

    let (_view, window) =
        cx.add_window_view(|window, cx| ShellView::new(store_entity.clone(), window, cx));
    window.update(|window, _| {
        window.resize(size(px(1200.0), px(800.0)));
    });
    window.run_until_parked();

    // Populate 1,000 connections, 20,000 rules, and 5,000 logs
    let conns = ConnectionSnapshot {
        memory: None,
        download_total: 1024 * 1024 * 50,
        upload_total: 1024 * 1024 * 5,
        connections: (0..1_000)
            .map(|i| ConnectionRecord {
                id: format!("c-{i}").into(),
                metadata: ConnectionMetadata {
                    network: "tcp".into(),
                    host: format!("svc-{i}.example.org").into(),
                    process: "curl".into(),
                    detail: Some(Box::new(ConnectionDetail {
                        conn_type: "HTTPS".into(),
                        source_ip: "127.0.0.1".into(),
                        destination_ip: "93.184.216.34".into(),
                        source_port: format!("{}", 30000 + i).into(),
                        destination_port: "443".into(),
                        process_path: "/usr/bin/curl".into(),
                        remote_destination: Default::default(),
                    })),
                },
                upload: 1024,
                download: 4096,
                start: "2026-12-10T10:15:00Z".into(),
                chains: ["Tokyo-01".into(), "Proxy".into()].into(),
                rule: "DOMAIN-SUFFIX".into(),
                rule_payload: "example.org".into(),
            })
            .collect(),
    };
    let rules: Vec<RuleEntry> = (0..20_000)
        .map(|i| RuleEntry {
            rule_type: "DOMAIN-SUFFIX".into(),
            payload: format!("rule-{i}.example.com").into(),
            proxy: if i % 2 == 0 { "DIRECT" } else { "Proxy" }.into(),
            size: Some(1),
        })
        .collect();
    let logs: Vec<LogEntry> = (0..5_000)
        .map(|i| LogEntry {
            level: if i % 10 == 0 {
                LogLevel::Warning
            } else {
                LogLevel::Info
            },
            payload: format!("req {i} Authorization: Bearer secret_tok_{i}"),
            timestamp_secs: i as u64,
        })
        .collect();

    window.update(|_, cx| {
        store_entity.update(cx, |store, cx| {
            store.ingest_connections_snapshot(conns);
            store.select_connection(Some("c-0".into()), cx);
            store.set_rules(rules, cx);
            store.ingest_log_batch(logs);
            let logs = store.visible_logs();
            assert!(Arc::ptr_eq(&logs, &store.visible_logs()));
            store.toggle_log_pause(cx);
            let paused = store.visible_logs();
            assert!(Arc::ptr_eq(&logs, &paused));
            store.push_app_log(LogLevel::Info, "paused");
            assert!(Arc::ptr_eq(&paused, &store.visible_logs()));
            store.toggle_log_pause(cx);
            assert_eq!(store.visible_logs().back().unwrap().payload, "paused");
            store.set_custom_theme_field(false, "accent", "#3b82f6", cx);
        });
    });
    window.run_until_parked();

    // Measure render timings across Connections, Rules, Logs, Settings
    let mut frame_ms = Vec::new();
    for page in [
        NavPage::Connections,
        NavPage::Rules,
        NavPage::Logs,
        NavPage::Settings,
    ] {
        let t0 = Instant::now();
        window.update(|_, cx| {
            store_entity.update(cx, |store, cx| {
                store.set_nav_page(page, cx);
            });
        });
        window.run_until_parked();
        frame_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    cx.update(|cx| {
        let store = store_entity.read(cx);
        assert_eq!(store.connections_tracker.active_count(), 1_000);
        assert_eq!(store.rules.len(), 20_000);
        assert!(store.filtered_rule_indices.is_none());
        assert_eq!(store.log_buffer.len(), 5_000);
        let redacted = store.redacted_visible_logs();
        assert!(!redacted.contains("secret_tok_"));
        assert!(redacted.contains("[REDACTED]"));
        assert_eq!(store.preferences.palette, CUSTOM_PALETTE_ID);
        let resolved = ThemeColors::from_preferences(&store.preferences, false);
        assert_eq!(resolved.id, CUSTOM_PALETTE_ID);
    });

    // Verify no single page render stalled excessively in headless test
    assert!(
        frame_ms.iter().all(|&ms| ms < 250.0),
        "unexpectedly slow render: {frame_ms:?}"
    );
}

#[gpui::test]
fn stage4_profiles_view_renders_editor_diff_quota_console_and_import_report(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    };
    let prof_store = ProfileStore::new(paths.clone());
    let mut index = prof_store.load_index();
    let prof = prof_store
        .create_subscription_profile(
            &mut index,
            "Airport Sub",
            "https://sub.example.com",
            "mixed-port: 7890\nmode: rule\nrules:\n  - MATCH,DIRECT\n",
            Some(SubscriptionUserinfo {
                upload: 1_000_000,
                download: 4_000_000,
                total: 10_000_000,
                expire: None,
            }),
            Some(60),
            None,
        )
        .unwrap();

    let store_entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| {
            let mut store = AppStore::new(Preferences::default(), paths);
            store.nav_page = NavPage::Profiles;
            store.profiles_tab = ProfilesTab::Managed;
            store.last_import_report = Some(ImportReport {
                source_dir: PathBuf::from("/tmp/verge"),
                imported_profiles: vec!["Airport Sub".into()],
                imported_overrides: vec!["Global Merge".into()],
                imported_geodb: vec!["Country.mmdb".into()],
                active_profile_id: Some(prof.id.clone()),
                imported_settings: ImportedCoreSettings::default(),
                skipped_items: vec![SkippedImportItem {
                    feature: "WebDAV Sync".into(),
                    reason: "out of scope".into(),
                }],
                warnings: Vec::new(),
            });
            let base = "mixed-port: 7890\nmode: rule\n";
            let rt = "mixed-port: 17890\nmode: rule\n";
            store.last_diff_preview = Some(compute_yaml_diff(base, rt));
            store.diff_revision = 1;
            store.show_diff_preview = true;
            store.last_pipeline_outcome = Some(PipelineOutcome {
                success: true,
                rolled_back_to_last_good: false,
                error: None,
                console_logs: vec!["[info] script applied".into()],
                base_yaml: base.into(),
                runtime_yaml: Some(rt.into()),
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

    window.update(|_, cx| {
        store_entity.update(cx, |store, cx| {
            store.open_editor_target(EditorTarget::Profile(prof.id.clone()), cx);
        });
    });
    window.run_until_parked();

    cx.update(|cx| {
        let store = store_entity.read(cx);
        assert!(store.editing_content.contains("mixed-port: 7890"));
        assert!(store.show_diff_preview);
    });
}

#[gpui::test]
fn profile_deletion_requires_confirmation_and_protects_the_running_core(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: root.path().join("cfg"),
        data_dir: root.path().join("data"),
    };
    let files = ProfileStore::new(paths.clone());
    let mut index = files.load_index();
    let profile = files
        .create_local_profile(&mut index, "Local", "mode: rule\n")
        .unwrap();
    let preferences = Preferences::default();
    let labels = rclash_core::i18n::I18nStrings::for_locale(preferences.effective_locale());
    let entity = cx.update(|cx| {
        theme::init_components(cx);
        cx.new(|_| AppStore::new(preferences, paths))
    });
    let (_view, window) = cx.add_window_view(|w, cx| ShellView::new(entity.clone(), w, cx));
    window.update(|w, cx| {
        entity.update(cx, |s, cx| {
            s.select_profile(profile.id.clone(), cx);
            s.managed_core_status = Some("Running".into());
            s.confirm_delete_profile(&profile.id, w, cx);
        })
    });
    assert!(!window.has_pending_prompt());
    window.update(|w, cx| {
        entity.update(cx, |s, cx| {
            s.managed_core_status = None;
            s.confirm_delete_profile(&profile.id, w, cx);
        })
    });
    assert!(window.pending_prompt().unwrap().0.contains("Local"));
    window.simulate_prompt_answer(labels.cancel);
    window.run_until_parked();
    assert_eq!(files.load_index(), index);
    assert!(files.profile_file_path(&profile).exists());

    window.update(|w, cx| {
        entity.update(cx, |s, cx| {
            s.confirm_delete_profile(&profile.id, w, cx);
        })
    });
    window.simulate_prompt_answer(labels.profiles_delete);
    window.run_until_parked();
    window.update(|_, cx| {
        let store = entity.read(cx);
        assert_eq!(store.profile_index, files.load_index());
        assert!(store.profile_index.profiles.is_empty());
        assert!(store.profile_index.active_profile_id.is_none());
        assert!(store.selected_profile_id.is_none());
        assert!(store.editing_target.is_none() && store.editing_content.is_empty());
    });
    assert!(!files.profile_file_path(&profile).exists());
}

#[gpui::test]
fn deleting_a_subscription_keeps_shared_overrides_and_restores_the_editor(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: root.path().join("cfg"),
        data_dir: root.path().join("data"),
    };
    let files = ProfileStore::new(paths.clone());
    let mut index = files.load_index();
    let local = files
        .create_local_profile(&mut index, "Local", "mode: rule\n")
        .unwrap();
    let sub = files
        .create_subscription_profile(
            &mut index,
            "Sub",
            "https://example.com/sub",
            "mode: global\n",
            None,
            None,
            None,
        )
        .unwrap();
    let shared = files
        .add_profile_override(
            &mut index,
            &local.id,
            "Shared",
            OverrideKind::YamlMerge,
            "{}",
        )
        .unwrap();
    let global = files
        .add_global_override(&mut index, "Global", OverrideKind::YamlMerge, "{}")
        .unwrap();
    index.profiles[1]
        .overrides
        .extend([shared.clone(), global.clone()]);
    let private = files
        .add_profile_override(
            &mut index,
            &sub.id,
            "Private",
            OverrideKind::JsScript,
            "function main(c) { return c; }",
        )
        .unwrap();
    let entity = cx.update(|cx| cx.new(|_| AppStore::new(Preferences::default(), paths)));
    cx.update(|cx| {
        entity.update(cx, |s, cx| {
            s.select_profile(sub.id.clone(), cx);
            s.open_editor_target(
                EditorTarget::ProfileOverride {
                    profile_id: sub.id.clone(),
                    override_id: private.id.clone(),
                },
                cx,
            );
            s.last_diff_preview = Some(compute_yaml_diff("a", "b"));
            s.show_diff_preview = true;
            s.subscription_task = Some(SubscriptionTask::Refresh(sub.id.clone()));
            s.delete_profile(&sub.id, cx);
            assert_eq!(files.load_index(), index);
            s.subscription_task = None;
            s.delete_profile(&sub.id, cx);
            assert_eq!(s.profile_index, files.load_index());
            assert_eq!(s.profile_index.active_profile_id.as_ref(), Some(&local.id));
            assert_eq!(s.selected_profile_id.as_ref(), Some(&local.id));
            assert_eq!(
                s.editing_target,
                Some(EditorTarget::Profile(local.id.clone()))
            );
            assert_eq!(s.editing_content, "mode: rule\n");
            assert!(!s.show_diff_preview && s.last_diff_preview.is_none());
        })
    });
    assert!(!files.profile_file_path(&sub).exists());
    assert!(!files.override_file_path(&private).exists());
    assert!(files.override_file_path(&shared).exists());
    assert!(files.override_file_path(&global).exists());
}

#[gpui::test]
fn failed_index_save_preserves_the_profile_and_editor(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: root.path().join("cfg"),
        data_dir: root.path().join("data"),
    };
    let files = ProfileStore::new(paths.clone());
    let mut index = files.load_index();
    let profile = files
        .create_local_profile(&mut index, "Local", "mode: rule\n")
        .unwrap();
    let entity = cx.update(|cx| cx.new(|_| AppStore::new(Preferences::default(), paths.clone())));
    // A directory at the index path prevents atomic replacement on all platforms.
    std::fs::rename(paths.profiles_file(), root.path().join("backup.toml")).unwrap();
    std::fs::create_dir(paths.profiles_file()).unwrap();
    cx.update(|cx| {
        entity.update(cx, |s, cx| {
            s.select_profile(profile.id.clone(), cx);
            s.delete_profile(&profile.id, cx);
            assert!(s.last_error.is_some());
            assert_eq!(s.profile_index, index);
            assert_eq!(s.editing_content, "mode: rule\n");
            assert_eq!(files.read_profile_yaml(&profile).unwrap(), "mode: rule\n");
        })
    });
}

#[gpui::test]
fn import_folder_cancellation_and_first_migration_keep_proxy_switches_unchanged(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: root.path().join("cfg"),
        data_dir: root.path().join("data"),
    };
    let src = root.path().join("portable");
    std::fs::create_dir_all(src.join("profiles")).unwrap();
    std::fs::write(
        src.join("profiles.yaml"),
        "items: [{ uid: main, type: local }]\n",
    )
    .unwrap();
    std::fs::write(src.join("profiles/main.yaml"), "mode: rule\n").unwrap();
    std::fs::write(
        src.join("verge.yaml"),
        "enable_tun_mode: true\nenable_system_proxy: true\n",
    )
    .unwrap();
    let entity = cx.update(|cx| {
        cx.new(|_| {
            AppStore::new(
                Preferences {
                    tun_enabled: false,
                    sysproxy_enabled: false,
                    managed_mode_enabled: false,
                    ..Default::default()
                },
                paths,
            )
        })
    });
    cx.update(|cx| entity.update(cx, |s, cx| s.choose_import_directory(cx)));
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        None
    });
    cx.run_until_parked();
    cx.update(|cx| {
        entity.update(cx, |s, cx| {
            assert!(s.last_error.is_none() && s.last_import_report.is_none());
            s.import_profiles(src.clone(), cx);
            s.import_profiles(src, cx);
            assert!(s.importing_profiles);
        })
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let store = entity.read(cx);
        assert!(!store.importing_profiles);
        assert_eq!(store.nav_page, NavPage::Profiles);
        assert_eq!(store.profiles_tab, ProfilesTab::Managed);
        assert_eq!(
            store
                .last_import_report
                .as_ref()
                .unwrap()
                .imported_profiles
                .len(),
            1
        );
        assert_eq!(store.editing_content, "mode: rule\n");
        assert!(!store.preferences.tun_enabled && !store.preferences.sysproxy_enabled);
        assert!(!store.preferences.managed_mode_enabled);
    });
}
