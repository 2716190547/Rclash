//! Read only the active managed core's local rule data. Never fetch provider URLs.
use md5::{Digest, Md5};
use rclash_core::config::AppPaths;
use serde::Deserialize;
use std::{fs, io::Read, path::Path};

const MAX_BYTES: u64 = 16 * 1024 * 1024;

fn read_file(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    let mut body = String::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut body)
        .ok()?;
    (body.len() <= MAX_BYTES as usize).then_some(body)
}

#[derive(Deserialize)]
struct RuleFile {
    payload: Vec<String>,
}

/// None means the provider is unavailable, binary, or outside the runtime directory.
pub fn managed_payload(paths: &AppPaths, name: &str) -> Option<Vec<String>> {
    let doc: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&read_file(&paths.runtime_config_file())?).ok()?;
    let provider = doc.get("rule-providers")?.get(name)?;
    if provider.get("type")?.as_str()? == "inline" {
        return Some(
            serde_yaml_ng::from_value::<RuleFile>(provider.clone())
                .ok()?
                .payload,
        );
    }
    let format = provider
        .get("format")
        .and_then(|v| v.as_str())
        .unwrap_or("yaml");
    if !matches!(format, "yaml" | "text") {
        return None;
    }
    let root = paths.runtime_dir().canonicalize().ok()?;
    let path = match provider.get("path").and_then(|v| v.as_str()) {
        Some(path) if !path.is_empty() => root.join(path),
        _ => {
            // Concord's default HTTP rule cache uses the URL digest as a filename.
            let url = provider.get("url")?.as_str()?;
            root.join(format!("rules/{:x}", Md5::digest(url.as_bytes())))
        }
    };
    let path = path.canonicalize().ok()?;
    if !path.starts_with(&root) || path == paths.runtime_config_file().canonicalize().ok()? {
        return None;
    }
    let body = read_file(&path)?;
    if format == "text" {
        return Some(
            body.lines()
                .map(str::trim)
                .filter(|line| {
                    !line.is_empty() && !line.starts_with('#') && !line.starts_with("//")
                })
                .map(str::to_owned)
                .collect(),
        );
    }
    Some(serde_yaml_ng::from_str::<RuleFile>(&body).ok()?.payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_rule_content_is_scoped_to_runtime() {
        let temp = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            config_dir: temp.path().into(),
            data_dir: temp.path().join("data"),
        };
        let root = paths.runtime_dir();
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("test.txt"), "# comment\nexample.org\n\n").unwrap();
        fs::write(root.join("test.yaml"), "payload: [example.com]").unwrap();
        fs::write(root.join("../outside"), "private").unwrap();
        fs::write(
            paths.runtime_config_file(),
            r#"rule-providers:
  embedded: {type: inline, payload: [example.net]}
  cached: {type: http, path: ./test.yaml}
  txt: {type: file, path: test.txt, format: text}
  escaped: {type: file, path: ../outside, format: text}
  binary: {type: file, path: test.txt, format: mrs}
"#,
        )
        .unwrap();
        assert_eq!(
            managed_payload(&paths, "embedded").unwrap(),
            ["example.net"]
        );
        assert_eq!(managed_payload(&paths, "cached").unwrap(), ["example.com"]);
        assert_eq!(managed_payload(&paths, "txt").unwrap(), ["example.org"]);
        assert!(managed_payload(&paths, "escaped").is_none());
        assert!(managed_payload(&paths, "binary").is_none());
    }
}
