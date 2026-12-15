use crate::storage::{copy_file_secure, sanitize_slug, unix_timestamp_str, ProfileStore};
use rclash_core::config::{AppPaths, Preferences, DEFAULT_MIXED_PORT};
use rclash_core::models::{
    LogLevel, Override, OverrideKind, SubscriptionUserinfo,
};
use rclash_core::CoreError;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportedCoreSettings {
    pub mixed_port: Option<u16>,
    pub allow_lan: Option<bool>,
    pub ipv6: Option<bool>,
    pub log_level: Option<LogLevel>,
    pub enable_tun_mode: Option<bool>,
    pub enable_system_proxy: Option<bool>,
}

impl ImportedCoreSettings {
    pub fn apply_to(&self, prefs: &mut Preferences, had_profiles: bool) {
        // Only seed the port during initial setup. Other apps may depend on it afterwards.
        if !had_profiles
            && !prefs.managed_mode_enabled
            && prefs.managed_mixed_port == DEFAULT_MIXED_PORT
        {
            if let Some(port) = self.mixed_port.filter(|&port| port != 0) {
                prefs.managed_mixed_port = port;
            }
        }
        if let Some(lan) = self.allow_lan {
            prefs.managed_allow_lan = lan;
        }
        if let Some(ipv6) = self.ipv6 {
            prefs.managed_ipv6 = ipv6;
        }
        if let Some(level) = self.log_level {
            prefs.managed_log_level = level;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedImportItem {
    pub feature: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    pub source_dir: PathBuf,
    pub imported_profiles: Vec<String>,
    pub imported_overrides: Vec<String>,
    pub imported_geodb: Vec<String>,
    pub active_profile_id: Option<String>,
    pub imported_settings: ImportedCoreSettings,
    pub skipped_items: Vec<SkippedImportItem>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
struct VergeProfilesYaml {
    current: Option<String>,
    #[serde(default)]
    chain: Vec<String>,
    #[serde(default)]
    items: Vec<VergeProfileItem>,
}

#[derive(Debug, Deserialize, Default)]
struct VergeProfileItem {
    uid: Option<String>,
    #[serde(rename = "type")]
    item_type: Option<String>,
    name: Option<String>,
    file: Option<String>,
    url: Option<String>,
    extra: Option<VergeExtra>,
    option: Option<VergeOption>,
}

#[derive(Debug, Deserialize, Default)]
struct VergeExtra {
    upload: Option<u64>,
    download: Option<u64>,
    total: Option<u64>,
    expire: Option<i64>,
}

#[derive(Debug, Deserialize, Default)]
struct VergeOption {
    update_interval: Option<u64>,
    user_agent: Option<String>,
    merge: Option<String>,
    script: Option<String>,
}

/// Returns standard Clash Verge Rev data directories for the current OS.
pub fn default_clash_verge_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(data_dir) = dirs::data_dir() {
        dirs.push(data_dir.join("io.github.clash-verge-rev.clash-verge-rev"));
        dirs.push(data_dir.join("clash-verge"));
    }
    if let Some(cfg_dir) = dirs::config_dir() {
        let p = cfg_dir.join("io.github.clash-verge-rev.clash-verge-rev");
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}

/// Read-only one-click importer from Clash Verge Rev into Rclash's independent data directory.
pub struct ClashVergeImporter;

impl ClashVergeImporter {
    pub fn detect_source_dir() -> Option<PathBuf> {
        default_clash_verge_dirs()
            .into_iter()
            .find(|d| d.join("profiles.yaml").is_file())
    }

    pub fn import_from_dir(source_dir: &Path, target_paths: &AppPaths) -> Result<ImportReport, CoreError> {
        if !source_dir.is_dir() {
            return Err(CoreError::Import(format!(
                "Clash Verge directory does not exist: {}",
                source_dir.display()
            )));
        }

        let store = ProfileStore::new(target_paths.clone());
        store.ensure_layout()?;

        let profiles_yaml_path = source_dir.join("profiles.yaml");
        if !profiles_yaml_path.is_file() {
            return Err(CoreError::Import(format!(
                "missing profiles.yaml in {}",
                source_dir.display()
            )));
        }

        let raw_profiles = fs::read_to_string(&profiles_yaml_path)?;
        let verge_profiles: VergeProfilesYaml = serde_yaml_ng::from_str(&raw_profiles)
            .map_err(|e| CoreError::Import(format!("failed to parse profiles.yaml: {e}")))?;

        let mut index = store.load_index();
        let mut report = ImportReport {
            source_dir: source_dir.to_path_buf(),
            imported_profiles: Vec::new(),
            imported_overrides: Vec::new(),
            imported_geodb: Vec::new(),
            active_profile_id: None,
            imported_settings: ImportedCoreSettings::default(),
            skipped_items: Vec::new(),
            warnings: Vec::new(),
        };

        let profiles_sub = source_dir.join("profiles");
        let item_by_uid: HashMap<String, &VergeProfileItem> = verge_profiles
            .items
            .iter()
            .filter_map(|it| it.uid.as_ref().map(|u| (u.clone(), it)))
            .collect();
        let mut imported_override_by_uid: HashMap<String, Override> = HashMap::new();
        let mut uid_to_rclash_profile_id: HashMap<String, String> = HashMap::new();

        // 1. Import override items (merge / script / rules / proxies / groups)
        for item in &verge_profiles.items {
            let kind_str = item.item_type.as_deref().unwrap_or("");
            let uid = item.uid.clone().unwrap_or_default();
            let name = item
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(uid.as_str())
                .to_string();
            let Some(file_rel) = item.file.as_deref() else {
                continue;
            };
            let src_file = resolve_safe_child(&profiles_sub, file_rel).or_else(|| resolve_safe_child(source_dir, file_rel));
            let Some(src_file) = src_file else {
                if matches!(kind_str, "merge" | "script" | "rules" | "proxies" | "groups") {
                    report.warnings.push(format!("missing override file for {name}: {file_rel}"));
                }
                continue;
            };

            let imported_ov = match kind_str {
                "merge" => {
                    let content = fs::read_to_string(&src_file)?;
                    Some(create_imported_override(
                        &store,
                        &uid,
                        &name,
                        OverrideKind::YamlMerge,
                        &content,
                    )?)
                }
                "script" => {
                    let content = fs::read_to_string(&src_file)?;
                    Some(create_imported_override(
                        &store,
                        &uid,
                        &name,
                        OverrideKind::JsScript,
                        &content,
                    )?)
                }
                "rules" | "proxies" | "groups" => {
                    let raw = fs::read_to_string(&src_file)?;
                    let converted = convert_chain_list_to_merge(kind_str, &raw)?;
                    Some(create_imported_override(
                        &store,
                        &uid,
                        &name,
                        OverrideKind::YamlMerge,
                        &converted,
                    )?)
                }
                _ => None,
            };

            if let Some(ov) = imported_ov {
                report.imported_overrides.push(ov.name.clone());
                imported_override_by_uid.insert(uid, ov);
            }
        }

        // Attach built-in Clash Verge global overrides (Merge, Script) then declared chain overrides
        for uid in ["Merge", "Script"]
            .into_iter()
            .chain(verge_profiles.chain.iter().map(String::as_str))
        {
            if let Some(ov) = imported_override_by_uid.get(uid) {
                if !index.global_overrides.iter().any(|o| o.id == ov.id) {
                    index.global_overrides.push(ov.clone());
                }
            }
        }

        // 2. Import remote & local profiles
        for item in &verge_profiles.items {
            let kind_str = item.item_type.as_deref().unwrap_or("");
            if !matches!(kind_str, "remote" | "local") {
                continue;
            }
            let uid = item.uid.clone().unwrap_or_else(|| "profile".into());
            let name = item.name.clone().unwrap_or_else(|| uid.clone());
            let file_rel = item
                .file
                .clone()
                .unwrap_or_else(|| format!("{uid}.yaml"));
            let Some(src_file) = resolve_safe_child(&profiles_sub, &file_rel)
                .or_else(|| resolve_safe_child(source_dir, &file_rel))
            else {
                report.warnings.push(format!("missing profile file for {name}: {file_rel}"));
                continue;
            };
            let yaml_content = fs::read_to_string(&src_file)?;

            let mut profile_overrides = Vec::new();
            if let Some(opt) = &item.option {
                for ov_uid in opt.merge.iter().chain(opt.script.iter()) {
                    if let Some(ov) = imported_override_by_uid.get(ov_uid) {
                        profile_overrides.push(ov.clone());
                    } else if let Some(ov_item) = item_by_uid.get(ov_uid) {
                        report.warnings.push(format!(
                            "referenced override {} for profile {} was not imported",
                            ov_item.name.as_deref().unwrap_or(ov_uid),
                            name
                        ));
                    }
                }
            }

            let mut prof = if kind_str == "remote" {
                let userinfo = item.extra.as_ref().map(|ex| SubscriptionUserinfo {
                    upload: ex.upload.unwrap_or(0),
                    download: ex.download.unwrap_or(0),
                    total: ex.total.unwrap_or(0),
                    expire: ex.expire,
                });
                store.create_subscription_profile(
                    &mut index,
                    name.clone(),
                    item.url.clone().unwrap_or_default(),
                    &yaml_content,
                    userinfo,
                    item.option.as_ref().and_then(|o| o.update_interval),
                    item.option.as_ref().and_then(|o| o.user_agent.clone()),
                )?
            } else {
                store.create_local_profile(&mut index, name.clone(), &yaml_content)?
            };

            if !profile_overrides.is_empty() {
                if let Some(stored) = index.profiles.iter_mut().find(|p| p.id == prof.id) {
                    stored.overrides = profile_overrides.clone();
                }
                prof.overrides = profile_overrides;
            }

            uid_to_rclash_profile_id.insert(uid, prof.id.clone());
            report.imported_profiles.push(name);
        }

        if let Some(cur_uid) = &verge_profiles.current {
            if let Some(mapped_id) = uid_to_rclash_profile_id.get(cur_uid) {
                index.active_profile_id = Some(mapped_id.clone());
                report.active_profile_id = Some(mapped_id.clone());
            }
        } else {
            report.active_profile_id = index.active_profile_id.clone();
        }

        // 3. Parse verge.yaml & clash.yaml (core settings + skipped features report)
        let verge_yaml_path = source_dir.join("verge.yaml");
        if verge_yaml_path.is_file() {
            let raw = fs::read_to_string(&verge_yaml_path)?;
            if let Ok(doc) = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&raw) {
                parse_verge_settings(&doc, &mut report);
            }
        }
        let clash_yaml_path = source_dir.join("clash.yaml");
        let clash_settings_path = if clash_yaml_path.is_file() {
            Some(clash_yaml_path)
        } else {
            let config_yaml_path = source_dir.join("config.yaml");
            config_yaml_path.is_file().then_some(config_yaml_path)
        };
        if let Some(settings_path) = clash_settings_path {
            let raw = fs::read_to_string(&settings_path)?;
            if let Ok(doc) = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&raw) {
                parse_clash_settings(&doc, &mut report.imported_settings);
            }
        }

        // 4. Copy GeoDB files read-only into Rclash geodb_dir
        for geodb_name in ["Country.mmdb", "geoip.dat", "geosite.dat", "ASN.mmdb"] {
            let src = source_dir.join(geodb_name);
            if src.is_file() {
                let dst = target_paths.geodb_dir().join(geodb_name);
                copy_file_secure(&src, &dst)?;
                report.imported_geodb.push(geodb_name.to_string());
            }
        }

        store.save_index(&index)?;
        Ok(report)
    }
}

fn resolve_safe_child(base: &Path, rel: &str) -> Option<PathBuf> {
    if rel.contains("..") || Path::new(rel).is_absolute() {
        return None;
    }
    let candidate = base.join(rel);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

fn create_imported_override(
    store: &ProfileStore,
    uid: &str,
    name: &str,
    kind: OverrideKind,
    content: &str,
) -> Result<Override, CoreError> {
    let ext = match kind {
        OverrideKind::YamlMerge => "yaml",
        OverrideKind::JsScript => "js",
    };
    let slug = sanitize_slug(uid);
    let id = format!("verge_{slug}");
    let file_name = format!("{id}.{ext}");
    let dst = store.paths().overrides_dir().join(&file_name);
    rclash_core::config::write_atomic_secure(&dst, content.as_bytes())?;
    Ok(Override {
        id,
        name: if name.trim().is_empty() {
            format!("imported_{}", unix_timestamp_str())
        } else {
            name.to_string()
        },
        kind,
        file_name,
        enabled: true,
    })
}

fn convert_chain_list_to_merge(kind: &str, raw_yaml: &str) -> Result<String, CoreError> {
    let doc: serde_yaml_ng::Value = serde_yaml_ng::from_str(raw_yaml)
        .map_err(|e| CoreError::Import(format!("invalid {kind} chain YAML: {e}")))?;
    let target = match kind {
        "rules" => "rules",
        "proxies" => "proxies",
        "groups" => "proxy-groups",
        _ => kind,
    };
    let mut out_map = serde_yaml_ng::Mapping::new();
    if let Some(map) = doc.as_mapping() {
        for op in ["prepend", "append", "delete"] {
            if let Some(val) = map.get(serde_yaml_ng::Value::String(op.to_string())) {
                out_map.insert(
                    serde_yaml_ng::Value::String(format!("{op}-{target}")),
                    val.clone(),
                );
            }
        }
    }
    serde_yaml_ng::to_string(&serde_yaml_ng::Value::Mapping(out_map))
        .map_err(|e| CoreError::Serialization(e.to_string()))
}

fn parse_verge_settings(doc: &serde_yaml_ng::Value, report: &mut ImportReport) {
    let Some(map) = doc.as_mapping() else {
        return;
    };
    let get_bool = |k: &str| {
        map.get(serde_yaml_ng::Value::String(k.to_string()))
            .and_then(|v| v.as_bool())
    };
    let has_non_empty = |k: &str| {
        map.get(serde_yaml_ng::Value::String(k.to_string()))
            .is_some_and(|v| match v {
                serde_yaml_ng::Value::String(s) => !s.trim().is_empty(),
                serde_yaml_ng::Value::Sequence(seq) => !seq.is_empty(),
                serde_yaml_ng::Value::Bool(b) => *b,
                serde_yaml_ng::Value::Mapping(m) => !m.is_empty(),
                _ => false,
            })
    };

    report.imported_settings.enable_tun_mode = get_bool("enable_tun_mode");
    report.imported_settings.enable_system_proxy = get_bool("enable_system_proxy");

    if has_non_empty("webdav_url") || has_non_empty("webdav_username") {
        report.skipped_items.push(SkippedImportItem {
            feature: "WebDAV Sync".into(),
            reason: "WebDAV cloud sync is out of scope for Rclash v1.0".into(),
        });
    }
    if has_non_empty("hotkeys") || get_bool("enable_global_hotkey") == Some(true) {
        report.skipped_items.push(SkippedImportItem {
            feature: "Global OS Hotkeys".into(),
            reason: "Global OS hotkeys are excluded in Rclash v1.0; use in-app shortcuts".into(),
        });
    }
    if let Some(theme_val) = map.get(serde_yaml_ng::Value::String("theme_setting".into())) {
        if let Some(theme_map) = theme_val.as_mapping() {
            if theme_map
                .get(serde_yaml_ng::Value::String("css_injection".into()))
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.trim().is_empty())
            {
                report.skipped_items.push(SkippedImportItem {
                    feature: "Verge CSS Injection".into(),
                    reason: "Rclash uses native GPUI themes instead of WebView CSS".into(),
                });
            }
        }
    }
}

fn parse_clash_settings(doc: &serde_yaml_ng::Value, settings: &mut ImportedCoreSettings) {
    let Some(map) = doc.as_mapping() else {
        return;
    };
    if let Some(p) = map
        .get(serde_yaml_ng::Value::String("mixed-port".into()))
        .and_then(|v| v.as_u64())
    {
        settings.mixed_port = u16::try_from(p).ok();
    }
    if let Some(b) = map
        .get(serde_yaml_ng::Value::String("allow-lan".into()))
        .and_then(|v| v.as_bool())
    {
        settings.allow_lan = Some(b);
    }
    if let Some(b) = map
        .get(serde_yaml_ng::Value::String("ipv6".into()))
        .and_then(|v| v.as_bool())
    {
        settings.ipv6 = Some(b);
    }
    if let Some(lvl) = map
        .get(serde_yaml_ng::Value::String("log-level".into()))
        .and_then(|v| v.as_str())
    {
        settings.log_level = match lvl.trim().to_ascii_lowercase().as_str() {
            "silent" => Some(LogLevel::Silent),
            "error" => Some(LogLevel::Error),
            "warning" | "warn" => Some(LogLevel::Warning),
            "info" => Some(LogLevel::Info),
            "debug" => Some(LogLevel::Debug),
            _ => None,
        };
    }
}
