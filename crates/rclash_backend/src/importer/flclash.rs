use super::{SourceExtra, SourceItem, SourceOptions, SourceProfiles};
use rclash_core::CoreError;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub fn detect_flclash_dir() -> Option<PathBuf> {
    let data = dirs::data_dir()?;
    [data.join("com.follow.clash"), data.join("com.follow/clash")]
        .into_iter()
        .find(|dir| dir.join("profiles").is_dir())
}

fn read_preferences(dir: &Path) -> Option<Value> {
    let read_json = |name: &str| -> Option<Value> {
        serde_json::from_slice(&fs::read(dir.join(name)).ok()?).ok()
    };
    if let Some(config) = read_json("config.json") {
        return Some(config);
    }
    if let Some(prefs) = read_json("shared_preferences.json") {
        return serde_json::from_str(prefs.get("flutter.config")?.as_str()?).ok();
    }
    #[cfg(target_os = "macos")]
    if detect_flclash_dir().as_deref() == Some(dir) {
        let output = std::process::Command::new("/usr/bin/defaults")
            .args(["read", "com.follow.clash", "flutter.config"])
            .output()
            .ok()?;
        return serde_json::from_slice(&output.stdout).ok();
    }
    None
}

fn profile_id(value: &Value) -> Option<String> {
    match value {
        Value::String(id) if !id.is_empty() => Some(id.clone()),
        Value::Number(id) => Some(id.to_string()),
        _ => None,
    }
}

fn profile(id: String, label: &str, url: &str) -> SourceItem {
    let url = url.trim();
    let remote = url.starts_with("https://") || url.starts_with("http://");
    SourceItem {
        name: Some(if label.trim().is_empty() {
            format!("FlClash {id}")
        } else {
            label.to_owned()
        }),
        item_type: Some((if remote { "remote" } else { "local" }).into()),
        url: remote.then(|| url.to_owned()),
        uid: Some(id),
        ..Default::default()
    }
}

fn read_database(path: &Path) -> rusqlite::Result<Vec<SourceItem>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // Optional columns vary across FlClash releases. Only read profile metadata.
    let mut stmt = db.prepare("SELECT * FROM profiles ORDER BY id")?;
    let rows = stmt.query_map([], |row| {
        let id = row.get::<_, i64>("id")?.to_string();
        let label: String = row.get("label")?;
        let url: String = row.get("url")?;
        let kind = row.get::<_, String>("type").unwrap_or_default();
        let mut item = profile(id, &label, if kind == "file" { "" } else { &url });
        let encrypted = row
            .get::<_, String>("age_secret_key")
            .is_ok_and(|key| !key.is_empty());
        if kind == "custom" || encrypted {
            item.item_type = Some("unsupported".into());
        }
        item.extra = row
            .get::<_, String>("subscription_info")
            .ok()
            .and_then(|json| serde_json::from_str::<SourceExtra>(&json).ok());
        item.option = Some(SourceOptions {
            update_interval: row
                .get::<_, u64>("auto_update_duration_millis")
                .ok()
                .filter(|&ms| ms >= 60_000 && row.get::<_, bool>("auto_update").unwrap_or(true))
                .map(|ms| ms / 60_000),
            user_agent: row.get("user_agent").ok(),
            ..Default::default()
        });
        Ok(item)
    })?;
    rows.collect()
}

pub(super) fn read_profiles(dir: &Path) -> Result<SourceProfiles, CoreError> {
    let prefs = read_preferences(dir).unwrap_or_default();
    let current = profile_id(&prefs["currentProfileId"]);
    let mut items = Vec::new();
    if dir.join("database.sqlite").is_file() {
        // SQLite may create a shared-memory file even on a read-only WAL connection.
        // Open a private copy so the running client and its directory remain untouched.
        let snapshot = tempfile::tempdir()?;
        for name in ["database.sqlite", "database.sqlite-wal"] {
            let path = dir.join(name);
            if path.is_file() {
                fs::copy(path, snapshot.path().join(name))?;
            }
        }
        items = read_database(&snapshot.path().join("database.sqlite"))
            .map_err(|err| CoreError::Import(format!("FlClash database.sqlite: {err}")))?;
    } else if let Some(profiles) = prefs.get("profiles").and_then(Value::as_array) {
        for raw in profiles {
            let Some(id) = profile_id(&raw["id"]) else {
                continue;
            };
            let mut item = profile(
                id,
                raw["label"].as_str().unwrap_or_default(),
                raw["url"].as_str().unwrap_or_default(),
            );
            if raw["type"] == "custom"
                || raw["ageSecretKey"].as_str().is_some_and(|s| !s.is_empty())
            {
                item.item_type = Some("unsupported".into());
            }
            item.extra = serde_json::from_value(raw["subscriptionInfo"].clone()).ok();
            items.push(item);
        }
    } else {
        return Err(CoreError::Import(
            "Select a Clash Verge folder containing profiles.yaml or a FlClash data folder".into(),
        ));
    }
    Ok(SourceProfiles {
        current,
        items,
        chain: None,
    })
}
