//! The build fixes the trust root. Neither the feed nor redirects choose what to execute.
use crate::{subscription::get_response, verify_sha256_file};
use http_body_util::BodyExt;
use rclash_core::CoreError;
use ring::signature;
use serde::Deserialize;
use std::{collections::BTreeMap, fs::File, io::Write, path::PathBuf, time::Duration};

pub const RELEASES: &str = "https://github.com/2716190547/Rclash/releases";
const KEY: Option<&str> = option_env!("RCLASH_UPDATE_PUBLIC_KEY");
const PACKAGE_NAME: &str = if cfg!(windows) {
    "setup.exe"
} else {
    "Rclash.zip"
};
const MAX_PACKAGE: u64 = 512 * 1024 * 1024;

#[derive(Deserialize)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
pub struct Release {
    pub version: String,
    assets: BTreeMap<String, Asset>,
}

#[derive(Deserialize)]
struct Asset {
    size: u64,
    sha256: String,
}

pub struct Package {
    directory: tempfile::TempDir,
    hash: String,
}

impl Package {
    pub fn verified_path(&self) -> Result<PathBuf, CoreError> {
        let path = self.directory.path().join(PACKAGE_NAME);
        verify_sha256_file(&path, &self.hash)?;
        Ok(path)
    }
}

fn invalid() -> CoreError {
    CoreError::Validation("Invalid Rclash update manifest or signature".into())
}

pub fn configured() -> bool {
    KEY.is_some_and(|key| hex::decode(key).is_ok_and(|bytes| bytes.len() == 32))
}

fn version(value: &str) -> Result<[u64; 3], CoreError> {
    let mut parts = value.split('.');
    let mut result = [0; 3];
    for item in &mut result {
        let part = parts.next().ok_or_else(invalid)?;
        *item = part.parse().map_err(|_| invalid())?;
        if item.to_string() != part {
            return Err(invalid());
        }
    }
    if parts.next().is_some() {
        return Err(invalid());
    }
    Ok(result)
}

fn verify(bytes: &[u8], key: &[u8], installed: &str) -> Result<Option<Release>, CoreError> {
    let signed: Envelope = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let sig = hex::decode(signed.signature).map_err(|_| invalid())?;
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(signed.payload.as_bytes(), &sig)
        .map_err(|_| invalid())?;
    let release: Release = serde_json::from_str(&signed.payload).map_err(|_| invalid())?;
    Ok((version(&release.version)? > version(installed)?).then_some(release))
}

// Retry via the other route with a fresh output. Never buffer a whole installer in memory.
async fn fetch<W: Write>(
    url: &str,
    proxy: Option<&str>,
    limit: u64,
    mut open: impl FnMut() -> std::io::Result<W>,
) -> Result<(W, u64), CoreError> {
    let mut last_error = invalid();
    for route in proxy.map(Some).into_iter().chain([None]) {
        let request = async {
            let mut current = url.to_owned();
            for _ in 0..=5 {
                let response = get_response(&current, "Rclash-Updater", route).await?;
                if response.status().is_redirection() {
                    current = response
                        .headers()
                        .get("location")
                        .and_then(|v| v.to_str().ok())
                        .filter(|v| v.starts_with("https://"))
                        .ok_or_else(invalid)?
                        .to_owned();
                    continue;
                }
                if response.status() != hyper::StatusCode::OK {
                    return Err(CoreError::HttpStatus {
                        status: response.status().as_u16(),
                        body: "Rclash update unavailable".into(),
                    });
                }
                let mut body = response.into_body();
                let mut writer = open()?;
                let mut size = 0;
                while let Some(frame) = body.frame().await {
                    let frame = frame.map_err(|e| CoreError::Transport(e.to_string()))?;
                    if let Some(data) = frame.data_ref() {
                        size += data.len() as u64;
                        if size > limit {
                            return Err(invalid());
                        }
                        writer.write_all(data)?;
                    }
                }
                writer.flush()?;
                return Ok((writer, size));
            }
            Err(invalid())
        };
        let timeout = if limit <= 65536 { 20 } else { 600 };
        match tokio::time::timeout(Duration::from_secs(timeout), request).await {
            Ok(Ok(result)) => return Ok(result),
            Ok(Err(err)) => last_error = err,
            Err(_) => last_error = CoreError::Transport("Rclash update timed out".into()),
        }
    }
    Err(last_error)
}

pub async fn check(proxy: Option<&str>) -> Result<Option<Release>, CoreError> {
    let key = hex::decode(KEY.ok_or_else(invalid)?).map_err(|_| invalid())?;
    let url = format!("{RELEASES}/latest/download/Rclash-update.json");
    let (bytes, _) = fetch(&url, proxy, 65536, || Ok(Vec::new())).await?;
    verify(&bytes, &key, env!("CARGO_PKG_VERSION"))
}

impl Release {
    pub async fn download(&self, proxy: Option<&str>) -> Result<Package, CoreError> {
        let suffix = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => "macos-arm64.zip",
            ("windows", "x86_64") => "windows-x86_64-setup.exe",
            _ => return Err(CoreError::Unsupported("Manual update required".into())),
        };
        let name = format!("Rclash-v{}-{suffix}", self.version);
        let asset = self.assets.get(&name).ok_or_else(invalid)?;
        if !(1..=MAX_PACKAGE).contains(&asset.size) {
            return Err(invalid());
        }
        let url = format!("{RELEASES}/download/v{}/{name}", self.version);
        let directory = tempfile::Builder::new()
            .prefix("rclash-download-")
            .tempdir()?;
        let path = directory.path().join(PACKAGE_NAME);
        let (file, size) = fetch(&url, proxy, asset.size, || File::create(&path)).await?;
        drop(file);
        if size != asset.size {
            return Err(invalid());
        }
        verify_sha256_file(&path, &asset.sha256)?;
        Ok(Package {
            directory,
            hash: asset.sha256.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    #[test]
    fn recheck_the_download_before_installation() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(PACKAGE_NAME);
        std::fs::write(&path, b"signed package").unwrap();
        let hash = crate::sha256_file(&path).unwrap();
        let package = Package { directory, hash };
        assert_eq!(package.verified_path().unwrap(), path);
        std::fs::write(&path, b"modified").unwrap();
        assert!(package.verified_path().is_err());
    }

    #[test]
    fn only_newer_signed_stable_releases_are_offered() {
        let key = Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap();
        let public = key.public_key().as_ref();
        let payload = r#"{"version":"0.2.10","assets":{}}"#;
        let mut signed = serde_json::json!({
            "payload": payload, "signature": hex::encode(key.sign(payload.as_bytes()).as_ref())
        });
        let bytes = serde_json::to_vec(&signed).unwrap();
        assert!(verify(&bytes, public, "0.2.9").unwrap().is_some());
        assert!(verify(&bytes, public, "0.2.10").unwrap().is_none());
        assert!(verify(&bytes, public, "0.3.0").unwrap().is_none());
        assert!(verify(&bytes, &[0; 32], "0.2.9").is_err());
        signed["payload"] = payload.replace("10", "11").into();
        assert!(verify(&serde_json::to_vec(&signed).unwrap(), public, "0.2.9").is_err());
        for bad in ["1.0", "1.0.0-beta", "01.0.0", "1.0.0.0", "+1.0.0"] {
            assert!(version(bad).is_err());
        }
    }
}
