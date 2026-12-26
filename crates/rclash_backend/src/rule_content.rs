//! Read only the active managed core's local rule data. Never fetch provider URLs.
use md5::{Digest, Md5};
use rclash_core::config::AppPaths;
use serde::Deserialize;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Take},
    path::Path,
};

const MAX_BYTES: u64 = 16 * 1024 * 1024;

fn open_file(path: &Path) -> Option<Take<fs::File>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    Some(fs::File::open(path).ok()?.take(MAX_BYTES + 1))
}

fn read_file(path: &Path) -> Option<String> {
    let mut body = String::new();
    open_file(path)?.read_to_string(&mut body).ok()?;
    (body.len() <= MAX_BYTES as usize).then_some(body)
}

#[derive(Deserialize)]
struct RuleFile {
    payload: Vec<String>,
}

/// None means the provider is unavailable, binary, or outside the runtime directory.
pub fn managed_payload(paths: &AppPaths, name: &str) -> Option<Vec<String>> {
    map_managed_payload(paths, name, str::to_owned)
}

/// Build the caller's final rows directly, reusing the text line buffer.
pub fn map_managed_payload<T>(
    paths: &AppPaths,
    name: &str,
    map: impl Fn(&str) -> T,
) -> Option<Vec<T>> {
    let mut doc: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&read_file(&paths.runtime_config_file())?).ok()?;
    let provider = std::mem::take(doc.get_mut("rule-providers")?.get_mut(name)?);
    drop(doc);
    if provider.get("type")?.as_str()? == "inline" {
        let file = serde_yaml_ng::from_value::<RuleFile>(provider).ok()?;
        return Some(file.payload.into_iter().map(|s| map(&s)).collect());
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
    if format == "text" {
        let mut reader = BufReader::new(open_file(&path)?);
        let mut rows = Vec::new();
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line).ok()? == 0 {
                break;
            }
            let value = line.trim();
            if !value.is_empty() && !value.starts_with('#') && !value.starts_with("//") {
                rows.push(map(value));
            }
        }
        // The file may have grown since the metadata check.
        return (reader.get_ref().limit() > 0).then_some(rows);
    }
    let file = serde_yaml_ng::from_str::<RuleFile>(&read_file(&path)?).ok()?;
    Some(file.payload.into_iter().map(|s| map(&s)).collect())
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
        fs::write(root.join("test.txt"), "  // comment\r\n  first\r\nlast").unwrap();
        assert_eq!(
            map_managed_payload(&paths, "txt", str::len).unwrap(),
            [5, 4]
        );
        fs::write(root.join("test.txt"), b"valid\n\xff").unwrap();
        assert!(managed_payload(&paths, "txt").is_none());
        assert!(managed_payload(&paths, "escaped").is_none());
        assert!(managed_payload(&paths, "binary").is_none());
    }
}
