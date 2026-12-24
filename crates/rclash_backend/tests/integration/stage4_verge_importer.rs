use rclash_backend::{ClashVergeImporter, ProfileStore};

#[test]
fn verge_only_seeds_the_mixed_port_on_first_import() {
    use rclash_backend::ImportedCoreSettings;
    use rclash_core::config::Preferences;

    let mut prefs = Preferences::default();
    let mut settings = ImportedCoreSettings {
        mixed_port: Some(7897),
        ..Default::default()
    };
    settings.apply_to(&mut prefs, false);
    assert_eq!(prefs.managed_mixed_port, 7897);
    settings.mixed_port = Some(7898);
    settings.allow_lan = Some(true);
    settings.apply_to(&mut prefs, false);
    assert_eq!(prefs.managed_mixed_port, 7897);
    assert!(prefs.managed_allow_lan);
    let mut existing = Preferences::default();
    let original_port = existing.managed_mixed_port;
    settings.apply_to(&mut existing, true);
    assert_eq!(existing.managed_mixed_port, original_port);
    existing.managed_mode_enabled = true;
    settings.apply_to(&mut existing, false);
    assert_eq!(existing.managed_mixed_port, original_port);
}
use rclash_core::config::AppPaths;
use rclash_core::models::{LogLevel, OverrideKind, ProfileKind};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[test]
fn shared_overrides_reopen_but_conflicting_references_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProfileStore::new(AppPaths {
        config_dir: dir.path().join("cfg"),
        data_dir: dir.path().join("data"),
    });
    let mut index = store.load_index();
    let first = store
        .create_local_profile(&mut index, "A", "mode: rule")
        .unwrap();
    store
        .create_local_profile(&mut index, "B", "mode: rule")
        .unwrap();
    let mut shared = store
        .add_profile_override(
            &mut index,
            &first.id,
            "Merge",
            OverrideKind::YamlMerge,
            "{}",
        )
        .unwrap();
    shared.enabled = false;
    index.profiles[1].overrides.push(shared.clone());
    store.save_index(&index).unwrap();
    assert_eq!(store.try_load_index().unwrap(), index);
    index.profiles[1].overrides.push(shared);
    store.save_index(&index).unwrap();
    assert!(store.try_load_index().is_err());
    index.profiles[1].overrides.pop();
    index.profiles[1].overrides[0].kind = OverrideKind::JsScript;
    store.save_index(&index).unwrap();
    assert!(store.try_load_index().is_err());
}

fn snapshot_tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    fn walk(base: &Path, cur: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(cur).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .to_string();
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    walk(dir, dir, &mut out);
    out
}

#[test]
fn clash_verge_importer_zero_write_and_full_migration_report() {
    let root = tempfile::tempdir().unwrap();
    let verge_dir = root.path().join("clash-verge-fixture");
    let verge_profiles_dir = verge_dir.join("profiles");
    fs::create_dir_all(&verge_profiles_dir).unwrap();

    fs::write(
        verge_dir.join("dns_config.yaml"),
        "dns:\n  nameserver: [1.1.1.1]\nsecret: excluded\n",
    )
    .unwrap();
    fs::write(
        verge_dir.join("profiles.yaml"),
        r#"
current: sub_1
chain:
  - merge_global
  - rules_chain
  - script_global
items:
  - uid: sub_1
    type: remote
    name: Airport Sub
    file: sub_1.yaml
    url: https://sub.example.com/clash?token=secret123
    extra:
      upload: 1073741824
      download: 2147483648
      total: 10737418240
      expire: 1800000000
    option:
      update_interval: 720
      user_agent: clash-verge/v2.0
      self_proxy: true
  - uid: local_1
    type: local
    name: Office Local
    file: local_1.yaml
  - uid: merge_global
    type: merge
    name: Global DNS Merge
    file: merge_global.yaml
  - uid: rules_chain
    type: rules
    name: Extra Direct Rules
    file: rules_chain.yaml
  - uid: script_global
    type: script
    name: Custom JS
    file: script_global.js
"#,
    )
    .unwrap();

    fs::write(
        verge_profiles_dir.join("sub_1.yaml"),
        "mixed-port: 7890\nmode: rule\nrules:\n  - MATCH,DIRECT\n",
    )
    .unwrap();
    fs::write(
        verge_profiles_dir.join("local_1.yaml"),
        "mixed-port: 7891\nmode: direct\nrules:\n  - MATCH,DIRECT\n",
    )
    .unwrap();
    fs::write(
        verge_profiles_dir.join("merge_global.yaml"),
        "dns:\n  enable: true\n",
    )
    .unwrap();
    fs::write(
        verge_profiles_dir.join("rules_chain.yaml"),
        "prepend:\n  - DOMAIN-SUFFIX,internal.corp,DIRECT\ndelete:\n  - DOMAIN-SUFFIX,ads.com,REJECT\n",
    )
    .unwrap();
    fs::write(
        verge_profiles_dir.join("script_global.js"),
        "function main(config) { return config; }\n",
    )
    .unwrap();

    fs::write(
        verge_dir.join("verge.yaml"),
        r#"
enable_tun_mode: true
enable_system_proxy: true
webdav_url: https://dav.example.com
webdav_username: alice
enable_global_hotkey: true
hotkeys:
  - "open_or_close_dashboard,Cmd+Shift+X"
theme_setting:
  css_injection: "body { background: #fff; }"
"#,
    )
    .unwrap();
    fs::write(
        verge_dir.join("clash.yaml"),
        "mixed-port: 7897\nallow-lan: true\nipv6: false\nlog-level: debug\n",
    )
    .unwrap();
    fs::write(verge_dir.join("Country.mmdb"), b"MOCK_MMDB").unwrap();
    fs::write(verge_dir.join("geosite.dat"), b"MOCK_GEOSITE").unwrap();

    let before = snapshot_tree(&verge_dir);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [verge_profiles_dir.as_path(), verge_dir.as_path()] {
            for entry in fs::read_dir(path).unwrap() {
                let p = entry.unwrap().path();
                if p.is_file() {
                    fs::set_permissions(&p, fs::Permissions::from_mode(0o444)).unwrap();
                }
            }
            fs::set_permissions(path, fs::Permissions::from_mode(0o555)).unwrap();
        }
    }

    let target_paths = AppPaths {
        config_dir: root.path().join("rclash_cfg"),
        data_dir: root.path().join("rclash_data"),
    };

    let report = ClashVergeImporter::import_from_dir(&verge_dir, &target_paths).unwrap();

    // Restore write permissions for tempdir cleanup on Unix
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&verge_dir, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&verge_profiles_dir, fs::Permissions::from_mode(0o755)).unwrap();
        for path in [verge_profiles_dir.as_path(), verge_dir.as_path()] {
            for entry in fs::read_dir(path).unwrap() {
                let p = entry.unwrap().path();
                if p.is_file() {
                    fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
                }
            }
        }
    }

    let after = snapshot_tree(&verge_dir);
    assert_eq!(
        before, after,
        "Clash Verge source directory must never be mutated"
    );

    assert_eq!(report.imported_profiles.len(), 2);
    assert_eq!(report.imported_overrides.len(), 3);
    assert_eq!(report.imported_geodb, vec!["Country.mmdb", "geosite.dat"]);
    assert_eq!(report.imported_settings.mixed_port, Some(7897));
    assert_eq!(report.imported_settings.allow_lan, Some(true));
    assert_eq!(report.imported_settings.log_level, Some(LogLevel::Debug));
    assert_eq!(report.imported_settings.enable_tun_mode, Some(true));
    assert_eq!(report.imported_settings.enable_system_proxy, Some(true));

    let skipped_features: Vec<&str> = report
        .skipped_items
        .iter()
        .map(|s| s.feature.as_str())
        .collect();
    assert!(skipped_features.contains(&"dns_config.yaml"));
    let dns = rclash_backend::importer::read_verge_dns(&report).unwrap();
    assert!(dns.contains("1.1.1.1") && !dns.contains("excluded"));
    assert!(skipped_features.contains(&"WebDAV Sync"));
    assert!(skipped_features.contains(&"Global OS Hotkeys"));
    assert!(skipped_features.contains(&"Verge CSS Injection"));

    let store = ProfileStore::new(target_paths.clone());
    let index = store.load_index();
    assert_eq!(index.profiles.len(), 2);
    assert_eq!(index.global_overrides.len(), 3);
    assert!(index.active_profile_id.is_some());

    let sub = index
        .profiles
        .iter()
        .find(|p| p.name == "Airport Sub")
        .unwrap();
    match &sub.kind {
        ProfileKind::Subscription {
            userinfo,
            proxy_mode,
            user_agent,
            ..
        } => {
            assert_eq!(user_agent.as_deref(), Some("clash-verge/v2.0"));
            assert_eq!(
                *proxy_mode,
                Some(rclash_core::config::SubscriptionProxyMode::ViaProxy)
            );
            let ui = userinfo.as_ref().unwrap();
            assert_eq!(ui.total, 10_737_418_240);
            assert_eq!(ui.used_bytes(), 3_221_225_472);
        }
        _ => panic!("expected subscription profile"),
    }

    // Verify rules chain item was converted into YamlMerge with prepend-rules / delete-rules
    let rules_ov = index
        .global_overrides
        .iter()
        .find(|o| o.name == "Extra Direct Rules")
        .unwrap();
    assert_eq!(rules_ov.kind, OverrideKind::YamlMerge);
    let converted = store.read_override_source(rules_ov).unwrap();
    assert!(converted.contains("prepend-rules"));
    assert!(converted.contains("delete-rules"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(target_paths.profiles_file())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn clash_verge_importer_attaches_builtin_merge_and_script_when_chain_empty() {
    let root = tempfile::tempdir().unwrap();
    let verge_dir = root.path().join("clash-verge-builtin");
    let verge_profiles_dir = verge_dir.join("profiles");
    fs::create_dir_all(&verge_profiles_dir).unwrap();

    fs::write(
        verge_dir.join("profiles.yaml"),
        r#"
current: sub_1
chain: []
items:
  - uid: Merge
    type: merge
    name: ""
    file: Merge.yaml
  - uid: Script
    type: script
    name: ""
    file: Script.js
  - uid: sub_1
    type: remote
    name: Main Sub
    file: sub_1.yaml
    url: https://sub.example.com/clash
"#,
    )
    .unwrap();
    fs::write(
        verge_profiles_dir.join("Merge.yaml"),
        "profile:\n  store-selected: true\n",
    )
    .unwrap();
    fs::write(
        verge_profiles_dir.join("Script.js"),
        "function main(config) { return config; }\n",
    )
    .unwrap();
    fs::write(
        verge_profiles_dir.join("sub_1.yaml"),
        "mixed-port: 7897\nmode: rule\nrules:\n  - MATCH,DIRECT\n",
    )
    .unwrap();
    fs::write(
        verge_dir.join("config.yaml"),
        "mixed-port: 7897\nallow-lan: false\nipv6: true\nlog-level: info\n",
    )
    .unwrap();

    let target_paths = AppPaths {
        config_dir: root.path().join("rclash_cfg"),
        data_dir: root.path().join("rclash_data"),
    };
    let report = ClashVergeImporter::import_from_dir(&verge_dir, &target_paths).unwrap();
    assert_eq!(report.imported_settings.mixed_port, Some(7897));
    assert_eq!(report.imported_settings.ipv6, Some(true));

    let store = ProfileStore::new(target_paths);
    let index = store.load_index();
    let global_names: Vec<&str> = index
        .global_overrides
        .iter()
        .map(|o| o.name.as_str())
        .collect();
    assert_eq!(global_names, vec!["Merge", "Script"]);
}

#[test]
fn legacy_verge_null_chain_and_reimport_preserve_the_existing_selection_and_edits() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("clash-verge");
    let paths = AppPaths {
        config_dir: root.path().join("cfg"),
        data_dir: root.path().join("data"),
    };
    fs::create_dir_all(src.join("profiles")).unwrap();
    fs::write(
        src.join("profiles.yaml"),
        r#"
current: sub
chain: null
items:
  - { uid: Merge, type: merge, file: Merge.yaml }
  - { uid: office, type: local, name: Office }
  - { uid: sub, type: remote, name: Main, url: 'https://example.org/sub' }
"#,
    )
    .unwrap();
    fs::write(src.join("profiles/Merge.yaml"), "ipv6: true\n").unwrap();
    fs::write(src.join("profiles/office.yaml"), "mode: direct\n").unwrap();
    fs::write(src.join("profiles/sub.yaml"), "mode: rule\n").unwrap();

    let store = ProfileStore::new(paths.clone());
    let (_, mut index) = rclash_backend::importer::import_profiles(&src, &paths).unwrap();
    assert_eq!(index.active_profile_or_first().unwrap().name, "Main");
    index.active_profile_id = Some(index.profiles[0].id.clone());
    store.save_index(&index).unwrap();
    store
        .write_override_source(&index.global_overrides[0], "ipv6: false\n")
        .unwrap();
    let before = snapshot_tree(root.path());
    let report = ClashVergeImporter::import_from_dir(&src, &paths).unwrap();
    assert!(report.imported_profiles.is_empty());
    assert_eq!(report.warnings.len(), 2);
    assert_eq!(store.load_index(), index);
    assert_eq!(snapshot_tree(root.path()), before);
}

#[test]
fn flclash_sqlite_preserves_subscriptions_and_skips_missing_or_custom_profiles() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("com.follow.clash");
    let paths = AppPaths {
        config_dir: root.path().join("cfg"),
        data_dir: root.path().join("data"),
    };
    fs::create_dir_all(src.join("profiles")).unwrap();
    let db = rusqlite::Connection::open(src.join("database.sqlite")).unwrap();
    db.execute_batch(
        r#"
        CREATE TABLE profiles (id INTEGER PRIMARY KEY, type TEXT, label TEXT, url TEXT,
            auto_update_duration_millis INTEGER, subscription_info TEXT);
        INSERT INTO profiles VALUES
            (1, 'file', 'Local', '', NULL, NULL),
            (2, 'url', 'Main', 'https://example.org/sub', 7200000, '{"total":500}'),
            (3, 'custom', 'Custom', '', NULL, NULL),
            (4, 'file', 'Missing', '', NULL, NULL);
    "#,
    )
    .unwrap();
    fs::write(
        src.join("shared_preferences.json"),
        r#"{"flutter.config":"{\"currentProfileId\":2}"}"#,
    )
    .unwrap();
    fs::write(src.join("profiles/1.yaml"), "mode: direct\n").unwrap();
    fs::write(src.join("profiles/2.yaml"), "mode: rule\n").unwrap();
    let before = snapshot_tree(&src);
    let (report, index) = rclash_backend::importer::import_profiles(&src, &paths).unwrap();
    assert_eq!(snapshot_tree(&src), before);
    assert_eq!(report.imported_profiles, ["Local", "Main"]);
    assert_eq!(report.warnings.len(), 2);
    let active = index.active_profile_or_first().unwrap();
    assert_eq!(active.name, "Main");
    let ProfileKind::Subscription {
        url,
        update_interval_mins,
        userinfo,
        ..
    } = &active.kind
    else {
        panic!("FlClash URL profile lost its subscription");
    };
    assert_eq!(url, "https://example.org/sub");
    assert_eq!(*update_interval_mins, Some(120));
    assert_eq!(userinfo.as_ref().unwrap().total, 500);
    assert_eq!(
        ProfileStore::new(paths).read_profile_yaml(active).unwrap(),
        "mode: rule\n"
    );
}

#[test]
fn no_usable_profile_does_not_install_an_override_or_seed_settings() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("verge");
    let paths = AppPaths {
        config_dir: root.path().join("cfg"),
        data_dir: root.path().join("data"),
    };
    fs::create_dir_all(src.join("profiles")).unwrap();
    fs::write(
        src.join("profiles.yaml"),
        r#"
items:
  - { uid: Merge, type: merge, file: Merge.yaml }
  - { uid: missing, type: local }
"#,
    )
    .unwrap();
    fs::write(src.join("profiles/Merge.yaml"), "ipv6: true\n").unwrap();
    fs::write(src.join("config.yaml"), "allow-lan: true\n").unwrap();
    let report = ClashVergeImporter::import_from_dir(&src, &paths).unwrap();
    assert!(report.imported_profiles.is_empty());
    assert_eq!(report.warnings.len(), 1);
    assert!(report.imported_settings.allow_lan.is_none());
    assert!(!paths.profiles_file().exists());
    assert_eq!(fs::read_dir(paths.overrides_dir()).unwrap().count(), 0);
}

#[test]
fn legacy_flclash_preferences_keep_string_ids_and_the_selected_subscription() {
    let root = tempfile::tempdir().unwrap();
    let src = root.path().join("flclash");
    let paths = AppPaths {
        config_dir: root.path().join("cfg"),
        data_dir: root.path().join("data"),
    };
    fs::create_dir_all(src.join("profiles")).unwrap();
    let config = serde_json::json!({
        "currentProfileId": "old-sub",
        "profiles": [
            {"id": "old-file", "label": "Office"},
            {"id": "old-sub", "label": "Main", "url": "https://example.org/sub"}
        ]
    });
    let prefs = serde_json::json!({"flutter.config": config.to_string()});
    fs::write(src.join("shared_preferences.json"), prefs.to_string()).unwrap();
    fs::write(src.join("profiles/old-file.yaml"), "mode: direct\n").unwrap();
    fs::write(src.join("profiles/old-sub.yaml"), "mode: rule\n").unwrap();

    let (_, index) = rclash_backend::importer::import_profiles(&src, &paths).unwrap();
    assert_eq!(index.profiles.len(), 2);
    let active = index.active_profile_or_first().unwrap();
    assert_eq!(active.name, "Main");
    assert!(matches!(&active.kind, ProfileKind::Subscription { .. }));
}
