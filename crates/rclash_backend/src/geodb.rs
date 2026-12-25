use crate::core_supervisor::sha256_file;
use crate::storage::copy_file_secure;
use crate::subscription::{fetch_url_limited, MAX_LARGE_ASSET_BYTES};
use rclash_core::config::{
    ensure_secure_dir, write_atomic_secure, AppPaths, SubscriptionProxyMode,
};
use rclash_core::CoreError;
use ring::digest;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
pub struct GeoDbAssetSpec {
    pub name: &'static str,
    pub required: bool,
    pub default_url: &'static str,
}

pub const GEODB_ASSETS: &[GeoDbAssetSpec] = &[
    GeoDbAssetSpec {
        name: "Country.mmdb",
        required: true,
        default_url:
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb",
    },
    GeoDbAssetSpec {
        name: "geoip.dat",
        required: true,
        default_url:
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat",
    },
    GeoDbAssetSpec {
        name: "geosite.dat",
        required: true,
        default_url:
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat",
    },
    GeoDbAssetSpec {
        name: "ASN.mmdb",
        required: false,
        default_url:
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/GeoLite2-ASN.mmdb",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeoDbFileStatus {
    pub name: String,
    pub path: PathBuf,
    pub exists: bool,
    pub size_bytes: u64,
    pub required: bool,
}

#[derive(Debug, Clone)]
pub struct GeoDbManager {
    paths: AppPaths,
}

impl GeoDbManager {
    pub fn new(paths: AppPaths) -> Self {
        Self { paths }
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    /// Initializes baseline GeoDB files from `bundled_dir` (or auto-discovered bundle dir) if missing.
    pub fn initialize_from_bundled(
        &self,
        bundled_dir: Option<&Path>,
    ) -> Result<Vec<String>, CoreError> {
        ensure_secure_dir(&self.paths.geodb_dir())?;
        ensure_secure_dir(&self.paths.runtime_dir())?;

        let source_dir = bundled_dir
            .map(PathBuf::from)
            .or_else(discover_bundled_geodb_dir);

        let mut initialized = Vec::new();
        if let Some(src_dir) = source_dir {
            for spec in GEODB_ASSETS {
                let src = src_dir.join(spec.name);
                let dst = self.paths.geodb_dir().join(spec.name);
                if src.is_file() && !dst.exists() {
                    copy_file_secure(&src, &dst)?;
                    initialized.push(spec.name.to_string());
                }
            }
        }

        self.sync_to_runtime_dir()?;
        Ok(initialized)
    }

    /// Ensures GeoDB files are available under the names the cores read from `-d`.
    pub fn sync_to_runtime_dir(&self) -> Result<(), CoreError> {
        ensure_secure_dir(&self.paths.runtime_dir())?;
        for spec in GEODB_ASSETS {
            let src = self.paths.geodb_dir().join(spec.name);
            let dst = self.paths.runtime_dir().join(spec.name);
            if src.is_file() {
                let need_copy = match (fs::metadata(&src), fs::metadata(&dst)) {
                    (Ok(sm), Ok(dm)) => {
                        sm.len() != dm.len() || sha256_file(&src).ok() != sha256_file(&dst).ok()
                    }
                    (Ok(_), Err(_)) => true,
                    _ => false,
                };
                if need_copy {
                    copy_file_secure(&src, &dst)?;
                }
                if spec.name == "geosite.dat" {
                    self.sync_concord_geosite(&dst)?;
                }
            }
        }
        Ok(())
    }

    pub fn statuses(&self) -> Vec<GeoDbFileStatus> {
        GEODB_ASSETS
            .iter()
            .map(|spec| {
                let path = self.paths.geodb_dir().join(spec.name);
                let meta = fs::metadata(&path).ok();
                GeoDbFileStatus {
                    name: spec.name.to_string(),
                    path,
                    exists: meta.as_ref().is_some_and(|m| m.is_file() && m.len() > 0),
                    size_bytes: meta.map(|m| m.len()).unwrap_or(0),
                    required: spec.required,
                }
            })
            .collect()
    }

    pub async fn update_asset(
        &self,
        name: &str,
        url: &str,
        expected_sha256: Option<&str>,
        proxy_addr: Option<&str>,
        proxy_mode: SubscriptionProxyMode,
    ) -> Result<GeoDbFileStatus, CoreError> {
        let spec = GEODB_ASSETS
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| CoreError::NotFound(format!("unknown GeoDB asset: {name}")))?;

        let resp = fetch_url_limited(
            url,
            "Rclash/1.0",
            proxy_mode,
            proxy_addr,
            MAX_LARGE_ASSET_BYTES,
        )
        .await?;
        if resp.body.is_empty() {
            return Err(CoreError::Validation(format!(
                "downloaded GeoDB asset {name} is empty"
            )));
        }

        if let Some(expected) = expected_sha256 {
            let actual = hex::encode(digest::digest(&digest::SHA256, &resp.body).as_ref());
            let expected_norm = expected.trim().to_ascii_lowercase();
            if actual != expected_norm {
                return Err(CoreError::Validation(format!(
                    "GeoDB {name} SHA-256 mismatch: expected {expected_norm}, got {actual}"
                )));
            }
        }

        ensure_secure_dir(&self.paths.geodb_dir())?;
        ensure_secure_dir(&self.paths.runtime_dir())?;

        let geodb_dst = self.paths.geodb_dir().join(spec.name);
        let runtime_dst = self.paths.runtime_dir().join(spec.name);
        write_atomic_secure(&geodb_dst, &resp.body)?;
        write_atomic_secure(&runtime_dst, &resp.body)?;
        if spec.name == "geosite.dat" {
            let concord = self.paths.runtime_dir().join("GeoSite.dat");
            write_atomic_secure(&concord, &resp.body)?;
        }

        Ok(GeoDbFileStatus {
            name: spec.name.to_string(),
            path: geodb_dst,
            exists: true,
            size_bytes: resp.body.len() as u64,
            required: spec.required,
        })
    }

    fn sync_concord_geosite(&self, lowercase: &Path) -> Result<(), CoreError> {
        let concord = self.paths.runtime_dir().join("GeoSite.dat");
        let need_copy = match (fs::metadata(lowercase), fs::metadata(&concord)) {
            (Ok(sm), Ok(dm)) => {
                sm.len() != dm.len() || sha256_file(&concord).ok() != Some(sha256_file(lowercase)?)
            }
            (Ok(_), Err(_)) => true,
            _ => false,
        };
        if need_copy {
            copy_file_secure(lowercase, &concord)?;
        }
        Ok(())
    }

    pub async fn update_all_default(
        &self,
        proxy_addr: Option<&str>,
        proxy_mode: SubscriptionProxyMode,
    ) -> Result<Vec<GeoDbFileStatus>, CoreError> {
        let mut results = Vec::new();
        for spec in GEODB_ASSETS.iter().filter(|s| s.required) {
            let status = self
                .update_asset(spec.name, spec.default_url, None, proxy_addr, proxy_mode)
                .await?;
            results.push(status);
        }
        Ok(results)
    }
}

pub fn discover_bundled_geodb_dir() -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("RCLASH_GEODB_DIR") {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(5) {
            let geodb = ancestor.join("geodb");
            if geodb.is_dir() {
                return Some(geodb);
            }
            let macos_res = ancestor.join("Resources").join("geodb");
            if macos_res.is_dir() {
                return Some(macos_res);
            }
        }
    }
    None
}
