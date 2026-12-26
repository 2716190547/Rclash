//! Official stable Concord binaries. A verified download is inert until the host
//! has started it and atomically committed its tag and digest.
use crate::{app_update::fetch, verify_sha256_file};
use rclash_core::{
    config::{ensure_secure_dir, write_atomic_secure, AppPaths, ConcordRelease, CoreEngine},
    CoreError,
};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

const API: &str = "https://api.github.com/repos/concord-net/concord/releases/latest";
const RELEASES: &str = "https://github.com/concord-net/concord/releases";
const ACTIVE: &str = "concord-current.json";

fn invalid() -> CoreError {
    CoreError::Validation("Invalid or incomplete Concord stable release".into())
}

// A build is a number in Concord's release process, not SemVer precedence.
fn version(tag: &str) -> Option<(u64, u64, u64, u64)> {
    numeric_version(tag.strip_prefix('v')?)
}

fn numeric_version(raw: &str) -> Option<(u64, u64, u64, u64)> {
    let (base, build) = raw.split_once('+').unwrap_or((raw, "0"));
    if !build.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v = semver::Version::parse(base).ok()?;
    if !v.pre.is_empty() {
        return None;
    }
    Some((v.major, v.minor, v.patch, build.parse().ok()?))
}

pub fn newer(candidate: &str, current: &str) -> bool {
    numeric_version(candidate.strip_prefix('v').unwrap_or(candidate))
        .zip(numeric_version(
            current.strip_prefix('v').unwrap_or(current),
        ))
        .is_some_and(|(a, b)| a > b)
}

// Some controllers omit the build number. The binary digest still pins it.
pub(crate) fn matches_controller(reported: &str, tag: &str) -> bool {
    let reported = reported.strip_prefix('v').unwrap_or(reported);
    let Some(full) = tag.strip_prefix('v') else {
        return false;
    };
    reported == full
        || full
            .split_once('+')
            .is_some_and(|(base, _)| reported == base)
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn asset_name(tag: &str) -> Result<String, CoreError> {
    version(tag).ok_or_else(invalid)?;
    let arch = std::env::consts::ARCH;
    let suffix = match std::env::consts::OS {
        "windows" => "pc-windows-msvc.exe",
        "macos" => "apple-darwin",
        "linux" if cfg!(target_env = "musl") => "unknown-linux-musl",
        "linux" => "unknown-linux-gnu",
        _ => return Err(invalid()),
    };
    Ok(format!("concord-{}-{arch}-{suffix}", tag.replace('+', ".")))
}

pub fn notes_url(release: &ConcordRelease) -> String {
    format!("{RELEASES}/tag/{}", release.tag.replace('+', "%2B"))
}

fn parse(bytes: &[u8]) -> Result<(ConcordRelease, String), CoreError> {
    #[derive(Deserialize)]
    struct Metadata {
        tag_name: String,
        body: Option<String>,
        draft: bool,
        prerelease: bool,
        assets: Vec<Asset>,
    }
    #[derive(Deserialize)]
    struct Asset {
        name: String,
        digest: Option<String>,
    }
    let meta: Metadata = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if meta.draft || meta.prerelease {
        return Err(invalid());
    }
    let name = asset_name(&meta.tag_name)?;
    let mut assets = meta.assets.into_iter().filter(|a| a.name == name);
    let digest = assets.next().and_then(|a| a.digest).ok_or_else(invalid)?;
    let sha256 = digest
        .strip_prefix("sha256:")
        .filter(|v| valid_digest(v))
        .ok_or_else(invalid)?;
    if assets.next().is_some() {
        return Err(invalid());
    }
    let release = ConcordRelease {
        tag: meta.tag_name,
        sha256: sha256.to_ascii_lowercase(),
    };
    Ok((release, meta.body.unwrap_or_default()))
}

pub async fn latest(proxy: Option<&str>) -> Result<(ConcordRelease, String), CoreError> {
    let (bytes, _) = fetch(API, proxy, 512 * 1024, || Ok(Vec::new())).await?;
    parse(&bytes)
}

fn binary(paths: &AppPaths, release: &ConcordRelease) -> Result<PathBuf, CoreError> {
    if !valid_digest(&release.sha256) || version(&release.tag).is_none() {
        return Err(invalid());
    }
    Ok(paths
        .cores_dir()
        .join(format!("concord-{}", release.sha256))
        .join(CoreEngine::Concord.executable_name()))
}

pub fn verified_binary(paths: &AppPaths, release: &ConcordRelease) -> Result<PathBuf, CoreError> {
    let path = binary(paths, release)?;
    verify_sha256_file(&path, &release.sha256)?;
    Ok(path)
}

pub async fn download(
    paths: &AppPaths,
    release: &ConcordRelease,
    proxy: Option<&str>,
) -> Result<(), CoreError> {
    let path = binary(paths, release)?;
    if path.is_file() && verify_sha256_file(&path, &release.sha256).is_ok() {
        return Ok(());
    }
    let dir = path.parent().ok_or_else(invalid)?;
    ensure_secure_dir(dir)?;
    let name = asset_name(&release.tag)?;
    let url = format!(
        "{RELEASES}/download/{}/{name}",
        release.tag.replace('+', "%2B")
    );
    let (file, _) = fetch(&url, proxy, 128 * 1024 * 1024, || {
        tempfile::NamedTempFile::new_in(dir)
    })
    .await?;
    verify_sha256_file(file.path(), &release.sha256)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(0o700))?;
    }
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| CoreError::Io(e.error))?;
    Ok(())
}

fn active(paths: &AppPaths) -> Option<ConcordRelease> {
    serde_json::from_slice(&fs::read(paths.cores_dir().join(ACTIVE)).ok()?).ok()
}

pub fn bundled_tag(path: &Path) -> Option<String> {
    let root = path.parent()?;
    let root = if root.ends_with("sidecar") {
        root.parent()?
    } else {
        root
    };
    let text = fs::read_to_string(root.join("Concord-version")).ok()?;
    version(text.trim())?;
    Some(text.trim().into())
}

pub fn installed_tag(paths: &AppPaths, path: &Path) -> Option<String> {
    if let Some(release) = active(paths) {
        if binary(paths, &release).ok().as_deref() == Some(path) {
            return Some(release.tag);
        }
    }
    bundled_tag(path)
}

pub(crate) fn preferred_download(paths: &AppPaths, bundled: Option<&Path>) -> Option<PathBuf> {
    let release = active(paths)?;
    if bundled
        .and_then(bundled_tag)
        .is_some_and(|tag| newer(&tag, &release.tag))
    {
        return None;
    }
    verified_binary(paths, &release).ok()
}

pub(crate) fn commit(paths: &AppPaths, release: &ConcordRelease) -> Result<(), CoreError> {
    let bytes = serde_json::to_vec(release).map_err(|_| invalid())?;
    write_atomic_secure(&paths.cores_dir().join(ACTIVE), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_numeric_builds_and_rejects_non_stable_tags() {
        assert!(newer("v0.1.1+10", "v0.1.1+9"));
        assert!(newer("v0.1.2", "v0.1.1+99"));
        assert!(!newer("v0.1.1+3", "v0.1.1+3"));
        assert!(newer("v0.1.1+3", "0.1.1"));
        assert!(matches_controller("v0.1.1", "v0.1.1+3"));
        assert!(matches_controller("0.1.1+3", "v0.1.1+3"));
        assert!(!matches_controller("v0.1.1+2", "v0.1.1+3"));
        assert!(!matches_controller("v0.1.2", "v0.1.1+3"));
        for tag in ["v0.2.0-beta.1", "v0.2.0+foo", "v0.2.0/../core", "v0.2.0+"] {
            assert!(version(tag).is_none());
        }
    }

    #[test]
    fn only_accepts_the_exact_binary_with_a_digest() {
        let name = asset_name("v0.1.1+3").unwrap();
        assert!(name.starts_with("concord-v0.1.1.3-"));
        let mut data = serde_json::json!({"tag_name":"v0.1.1+3","draft":false,"prerelease":false,
            "assets":[{"name":name,"digest":format!("sha256:{}", "a".repeat(64))}]});
        let read = |v: &serde_json::Value| parse(&serde_json::to_vec(v).unwrap());
        assert!(read(&data).unwrap().1.is_empty());
        data["body"] = "Changes".into();
        assert_eq!(read(&data).unwrap().1, "Changes");
        let duplicate = data["assets"][0].clone();
        data["assets"].as_array_mut().unwrap().push(duplicate);
        assert!(read(&data).is_err());
        data["assets"].as_array_mut().unwrap().pop();
        data["prerelease"] = true.into();
        assert!(read(&data).is_err());
        data["prerelease"] = false.into();
        data["assets"][0]["digest"] = "sha256:bad".into();
        assert!(read(&data).is_err());
    }

    #[test]
    fn staged_or_modified_binaries_never_override_a_healthy_bundle() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            config_dir: tmp.path().into(),
            data_dir: tmp.path().into(),
        };
        let bytes = b"example";
        let release = ConcordRelease {
            tag: "v1.0.1+2".into(),
            sha256: hex::encode(ring::digest::digest(&ring::digest::SHA256, bytes)),
        };
        let path = binary(&paths, &release).unwrap();
        write_atomic_secure(&path, bytes).unwrap();
        assert_eq!(preferred_download(&paths, None), None);
        commit(&paths, &release).unwrap();
        assert_eq!(preferred_download(&paths, None), Some(path.clone()));
        fs::write(tmp.path().join("Concord-version"), "v1.0.1+3").unwrap();
        assert_eq!(
            preferred_download(&paths, Some(&tmp.path().join("concord"))),
            None
        );
        fs::write(path, b"corrupted").unwrap();
        assert_eq!(preferred_download(&paths, None), None);
    }
}
