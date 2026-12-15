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

fn snapshot_tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    fn walk(base: &Path, cur: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(cur).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path.strip_prefix(base).unwrap().to_string_lossy().to_string();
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
    assert_eq!(before, after, "Clash Verge source directory must never be mutated");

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
        ProfileKind::Subscription { userinfo, .. } => {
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
