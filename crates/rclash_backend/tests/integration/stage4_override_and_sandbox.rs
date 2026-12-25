use rclash_backend::{
    compute_yaml_diff, discover_runner_binary, OverridePipeline, ProfileStore, RuntimeInjection,
    SubprocessScriptEngine, YamlSyntaxValidator, MAX_PREVIEW_HUNKS,
};
use rclash_core::config::{AppPaths, ProfileIndex};
use rclash_core::models::{LogLevel, OverrideKind};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn test_paths(root: &std::path::Path) -> AppPaths {
    AppPaths {
        config_dir: root.join("config"),
        data_dir: root.join("data"),
    }
}

fn runner_engine() -> SubprocessScriptEngine {
    let bin = discover_runner_binary().expect(
        "rclash_script_runner binary must be built (`cargo build -p rclash_script_runner`)",
    );
    SubprocessScriptEngine::new(bin)
}

#[tokio::test]
async fn stage4_6_stage_pipeline_with_420_line_script_and_yaml_anchors() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProfileStore::new(test_paths(dir.path()));
    let mut index = ProfileIndex::default();

    // Base YAML using &anchor and <<: *anchor
    let base_yaml = r#"
x-common: &common_node
  type: vless
  server: 1.2.3.4
  port: 443
  tls: true

mixed-port: 7890
allow-lan: false
mode: rule
proxies:
  - <<: *common_node
    name: "🇭🇰 HK-01"
  - <<: *common_node
    name: "🇯🇵 Tokyo-01"
  - <<: *common_node
    name: "🇺🇸 US-01"
proxy-groups:
  - name: Proxy
    type: select
    proxies: ["🇭🇰 HK-01"]
rules:
  - DOMAIN-SUFFIX,old-deleted.com,DIRECT
  - MATCH,Proxy
"#;

    let profile = store
        .create_local_profile(&mut index, "MainSub", base_yaml)
        .unwrap();

    // Global YAML merge using prepend-rules / delete-rules
    store
        .add_global_override(
            &mut index,
            "Global Rules Patch",
            OverrideKind::YamlMerge,
            r#"
prepend-rules:
  - DOMAIN-SUFFIX,custom-prepend.org,DIRECT
delete-rules:
  - DOMAIN-SUFFIX,old-deleted.com,DIRECT
"#,
        )
        .unwrap();

    // 420+ line Clash Verge Script.js fixture
    let script_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/verge_style_script.js");
    let script_src = fs::read_to_string(&script_path).unwrap();
    assert!(
        script_src.lines().count() >= 420,
        "verge_style_script.js must be >= 420 lines"
    );
    store
        .add_profile_override(
            &mut index,
            &profile.id,
            "Verge Script",
            OverrideKind::JsScript,
            &script_src,
        )
        .unwrap();
    let prof_updated = index.profiles[0].clone();

    let injection = RuntimeInjection {
        mixed_port: 17890,
        allow_lan: true,
        ipv6: false,
        log_level: LogLevel::Warning,
        tun_enable: Some(false),
        external_controller_unix: Some("/tmp/rclash-test.sock".into()),
        ..Default::default()
    };

    let pipeline = OverridePipeline::new(store.clone());
    let outcome = pipeline
        .apply_and_commit(
            &index,
            &prof_updated,
            &injection,
            &runner_engine(),
            &YamlSyntaxValidator,
        )
        .await;

    assert!(outcome.success, "pipeline failed: {:?}", outcome.error);
    assert!(!outcome.rolled_back_to_last_good);
    assert!(outcome
        .console_logs
        .iter()
        .any(|l| l.contains("Applying Clash Verge script override for profile: MainSub")));

    let rt_yaml = outcome.runtime_yaml.unwrap();
    assert!(rt_yaml.contains("mixed-port: 17890"));
    assert!(rt_yaml.contains("allow-lan: true"));
    assert!(rt_yaml.contains("external-controller-unix: /tmp/rclash-test.sock"));
    assert!(rt_yaml.contains("custom-prepend.org"));
    assert!(!rt_yaml.contains("old-deleted.com"));
    assert!(rt_yaml.contains("🇭🇰 Hong Kong"));
    assert!(rt_yaml.contains("🇯🇵 Japan"));
    assert!(rt_yaml.contains("server: 1.2.3.4"));
    assert!(store.paths().runtime_config_file().is_file());
    assert!(store.paths().last_good_config_file().is_file());
}

#[tokio::test]
async fn sandbox_rejects_io_kills_infinite_loop_and_blocks_256mb_bomb() {
    let engine = runner_engine();

    // 1. Zero I/O surface check
    let empty = serde_yaml_ng::Value::Mapping(Default::default());
    let (parsed, _) = engine
        .execute_with_logs(
            r#"
function main(config, name) {
  config.__has_fetch = typeof fetch !== "undefined";
  config.__has_process = typeof process !== "undefined";
  config.__has_require = typeof require !== "undefined";
  return config;
}
"#,
            &empty,
            "test",
        )
        .await
        .unwrap();
    assert_eq!(parsed["__has_fetch"].as_bool(), Some(false));
    assert_eq!(parsed["__has_process"].as_bool(), Some(false));
    assert_eq!(parsed["__has_require"].as_bool(), Some(false));

    // 2. Infinite loop killed within <= 5s (using 1s timeout in test for fast CI)
    let short_engine = runner_engine().with_timeout(Duration::from_millis(800));
    let t0 = Instant::now();
    let loop_res = short_engine
        .execute_with_logs(
            "function main(config) { while (true) {} return config; }",
            &empty,
            "loop",
        )
        .await;
    assert!(loop_res.is_err());
    assert!(t0.elapsed() < Duration::from_secs(3));

    // 3. Memory bomb intercepted at <= 256 MiB by custom CountingAllocator
    let bomb_engine = runner_engine().with_heap_limit_mb(256);
    let bomb_res = bomb_engine
        .execute_with_logs(
            r#"
function main(config) {
  const s = "a".repeat(300 * 1024 * 1024);
  config.len = s.length;
  return config;
}
"#,
            &empty,
            "bomb",
        )
        .await;
    assert!(
        bomb_res.is_err(),
        "memory bomb must be aborted by 256 MiB cap"
    );
}

#[tokio::test]
async fn pipeline_rolls_back_to_last_good_on_validation_failure() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProfileStore::new(test_paths(dir.path()));
    let mut index = ProfileIndex::default();

    let good_yaml = "mixed-port: 7890\nmode: rule\nrules:\n  - MATCH,DIRECT\n";
    let profile = store
        .create_local_profile(&mut index, "RollbackTest", good_yaml)
        .unwrap();
    let injection = RuntimeInjection {
        mixed_port: 7890,
        ..Default::default()
    };
    let pipeline = OverridePipeline::new(store.clone());

    // First run succeeds and writes last_good
    let first = pipeline
        .apply_and_commit(
            &index,
            &profile,
            &injection,
            &runner_engine(),
            &YamlSyntaxValidator,
        )
        .await;
    assert!(first.success);

    // Add a YAML merge that triggers validator failure
    store
        .add_global_override(
            &mut index,
            "Bad Merge",
            OverrideKind::YamlMerge,
            "invalid-force-fail: true\n",
        )
        .unwrap();

    let second = pipeline
        .apply_and_commit(
            &index,
            &profile,
            &injection,
            &runner_engine(),
            &YamlSyntaxValidator,
        )
        .await;
    assert!(!second.success);
    assert!(second.rolled_back_to_last_good);
    let current_rt = store.read_runtime_config().unwrap();
    assert!(!current_rt.contains("invalid-force-fail"));
    assert!(current_rt.contains("mixed-port: 7890"));
}

#[test]
fn large_yaml_diff_truncates_at_500_hunks() {
    let mut base = String::new();
    let mut rt = String::new();
    for i in 0..16_000 {
        base.push_str(&format!("line_{i}: base\n"));
        if i % 20 == 0 {
            rt.push_str(&format!("line_{i}: modified\n"));
        } else {
            rt.push_str(&format!("line_{i}: base\n"));
        }
    }
    let preview = compute_yaml_diff(&base, &rt);
    assert!(preview.truncated);
    assert_eq!(preview.shown_hunks, MAX_PREVIEW_HUNKS);
    assert!(preview.total_hunks > MAX_PREVIEW_HUNKS);
}

#[test]
fn diff_limits_single_large_hunks_and_long_utf8_lines() {
    let text = "界".repeat(rclash_backend::MAX_SYNC_DIFF_BYTES / 3 + 1);
    let preview = compute_yaml_diff("abc", &text);
    assert!(preview.truncated);
    assert!(preview.unified_patch.len() <= rclash_backend::MAX_SYNC_DIFF_BYTES);
}

#[tokio::test]
async fn preview_and_abandoned_launch_leave_runtime_and_backup_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let store = ProfileStore::new(test_paths(dir.path()));
    let mut index = ProfileIndex::default();
    let profile = store
        .create_local_profile(&mut index, "next", "mixed-port: 7891\n")
        .unwrap();
    let pipeline = OverridePipeline::new(store.clone());
    let script = SubprocessScriptEngine::new(PathBuf::new());
    let injection = RuntimeInjection::default();
    let preview = pipeline
        .prepare(&index, &profile, &injection, &script, &YamlSyntaxValidator)
        .await;
    assert!(preview.success);
    assert!(!store.paths().runtime_config_file().exists());
    drop(pipeline.stage(&preview).unwrap());
    assert!(!store.paths().runtime_config_file().exists());
    assert!(!store.paths().last_good_config_file().exists());

    fs::write(store.paths().runtime_config_file(), "running").unwrap();
    fs::write(store.paths().last_good_config_file(), "backup").unwrap();
    store.write_profile_yaml(&profile, "bad: [").unwrap();
    let invalid = pipeline
        .prepare(&index, &profile, &injection, &script, &YamlSyntaxValidator)
        .await;
    assert!(!invalid.success);
    assert!(pipeline.stage(&invalid).is_err());
    assert_eq!(store.read_runtime_config().as_deref(), Some("running"));
    assert_eq!(store.read_last_good_config().as_deref(), Some("backup"));
}

#[tokio::test]
async fn reload_publishes_profile_and_backup_only_after_acknowledgement() {
    use rclash_core::CoreError;
    use std::cell::Cell;
    let dir = tempfile::tempdir().unwrap();
    let store = ProfileStore::new(test_paths(dir.path()));
    let mut index = ProfileIndex::default();
    let original = "mixed-port: 7890\n";
    store
        .create_local_profile(&mut index, "old", original)
        .unwrap();
    let next = store
        .create_local_profile(&mut index, "next", "mixed-port: 7891\n")
        .unwrap();
    let old = index.clone();
    index.activate(&next.id).unwrap();
    fs::write(store.paths().runtime_config_file(), original).unwrap();
    fs::write(store.paths().last_good_config_file(), original).unwrap();
    let pipeline = OverridePipeline::new(store.clone());
    let mut outcome = pipeline
        .prepare(
            &index,
            &next,
            &RuntimeInjection::default(),
            &SubprocessScriptEngine::new(PathBuf::new()),
            &YamlSyntaxValidator,
        )
        .await;
    let candidate = outcome.runtime_yaml.clone().unwrap();
    let calls = Cell::new(0);
    let failed = pipeline
        .reload(
            &mut outcome,
            || {
                let first = calls.replace(calls.get() + 1) == 0;
                assert_eq!(
                    store.read_runtime_config().unwrap(),
                    if first { candidate.as_str() } else { original }
                );
                assert_eq!(store.read_last_good_config().unwrap(), original);
                assert_eq!(store.load_index(), old);
                std::future::ready(if first {
                    Err(CoreError::Transport("rejected".into()))
                } else {
                    Ok(())
                })
            },
            Some(&index),
        )
        .await;
    assert!(failed.is_err());
    assert_eq!(calls.get(), 2);
    assert_eq!(store.load_index(), old);
    assert_eq!(store.read_runtime_config().unwrap(), original);

    pipeline
        .reload(
            &mut outcome,
            || {
                assert_eq!(store.load_index(), old);
                assert_eq!(store.read_last_good_config().unwrap(), original);
                std::future::ready(Ok(()))
            },
            Some(&index),
        )
        .await
        .unwrap();
    assert_eq!(store.load_index(), index);
    assert_eq!(store.read_runtime_config().unwrap(), candidate);
    assert_eq!(store.read_last_good_config().unwrap(), candidate);
}
