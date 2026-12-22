#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use rclash_backend::ExternalCoreBackend;
    use rclash_core::{models::CoreEndpoint, traits::CoreBackend};
    use std::sync::Arc;

    let input = std::env::args()
        .nth(1)
        .ok_or("Launch via selection_preview.py with the preview executable path")?;
    let endpoints: [CoreEndpoint; 2] = serde_json::from_str(&input)?;
    let backends = endpoints
        .into_iter()
        .map(|endpoint| {
            ExternalCoreBackend::new(endpoint)
                .map(|backend| Arc::new(backend) as Arc<dyn CoreBackend>)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let directory = tempfile::Builder::new().prefix("rclash-rune-").tempdir()?;
    let paths = rclash_core::config::AppPaths {
        config_dir: directory.path().to_owned(),
        data_dir: directory.path().join("data"),
    };
    let prefs = paths.preferences_file();
    eprintln!("Rune preferences: {}", prefs.display());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    rclash_rune::run(
        backends,
        runtime.handle().clone(),
        paths,
        Arc::new(preview::Secrets::default()),
        None,
    );
    Ok(())
}

// Native mobile hosts enter through the library.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn main() {}

// The isolated desktop preview drops both the directory and URLs on exit.
// Production hosts supply their own durable, platform-backed storage.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod preview {
    use rclash_backend::profile_sync::SubscriptionSecrets;
    use rclash_core::CoreError;
    use std::{
        collections::HashMap,
        sync::{
            atomic::{AtomicU64, Ordering},
            Mutex,
        },
    };

    #[derive(Default)]
    pub(super) struct Secrets {
        serial: AtomicU64,
        values: Mutex<HashMap<String, String>>,
    }

    impl SubscriptionSecrets for Secrets {
        fn insert(&self, value: &str) -> Result<String, CoreError> {
            let key = self.serial.fetch_add(1, Ordering::Relaxed).to_string();
            self.values
                .lock()
                .unwrap()
                .insert(key.clone(), value.to_owned());
            Ok(key)
        }
        fn get(&self, key: &str) -> Result<String, CoreError> {
            self.values
                .lock()
                .unwrap()
                .get(key)
                .cloned()
                .ok_or_else(|| CoreError::NotFound("Stored secret".into()))
        }
        fn remove(&self, key: &str) -> Result<(), CoreError> {
            self.values.lock().unwrap().remove(key);
            Ok(())
        }
    }
}
