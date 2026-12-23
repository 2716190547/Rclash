#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use rclash_backend::{discover_local_endpoints, ExternalCoreBackend};
    use rclash_core::{
        config::{AppPaths, Preferences},
        models::{CoreEndpoint, EndpointDiscoveryState},
        traits::CoreBackend,
    };
    use std::sync::Arc;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let first_arg = std::env::args().nth(1);

    // The preview runner passes a JSON endpoint array. Keep that isolated path
    // intact while the normal binary uses durable desktop storage.
    if let Some(input) = first_arg.as_deref() {
        if let Ok(endpoints) = serde_json::from_str::<[CoreEndpoint; 2]>(input) {
            return run_preview(endpoints, runtime);
        }
    }

    let paths = AppPaths::resolve();
    let preferences = Preferences::load_or_default(&paths.preferences_file());
    let secrets = Arc::new(production::FileSecrets::load(&paths)?);
    let host = Arc::new(rclash_rune::desktop::DesktopHost::new(
        paths.clone(),
        preferences.clone(),
        runtime.handle().clone(),
    )?);
    let mut backends: Vec<Arc<dyn CoreBackend>> = Vec::new();
    let discovered = runtime.block_on(discover_local_endpoints(&preferences.endpoints));
    for item in discovered {
        if matches!(
            item.state,
            EndpointDiscoveryState::Ready { .. } | EndpointDiscoveryState::RequiresSecret
        ) {
            if let Ok(backend) = ExternalCoreBackend::new(item.endpoint) {
                backends.push(Arc::new(backend));
            }
        }
    }
    if let Some(error) = rclash_rune::endpoints::restore_saved_endpoints(
        &mut backends,
        &preferences.endpoints,
        secrets.as_ref(),
    ) {
        eprintln!("Rune endpoint restore: {error}");
    }

    let bootstrap_error = runtime.block_on(host.bootstrap()).err();
    if host.should_bootstrap() {
        if let Ok(managed) = rclash_rune::desktop::make_managed_backend(&host) {
            backends.insert(0, managed);
        }
    }
    rclash_rune::run(
        backends,
        runtime.handle().clone(),
        paths,
        secrets,
        Some(host),
    );
    if let Some(error) = bootstrap_error {
        eprintln!("Rune managed host: {error}");
    }
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn run_preview(
    endpoints: [rclash_core::models::CoreEndpoint; 2],
    runtime: tokio::runtime::Runtime,
) -> Result<(), Box<dyn std::error::Error>> {
    use rclash_backend::ExternalCoreBackend;
    use rclash_core::traits::CoreBackend;
    use std::sync::Arc;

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
    eprintln!("Rune preferences: {}", paths.preferences_file().display());
    rclash_rune::run(
        backends,
        runtime.handle().clone(),
        paths,
        Arc::new(preview::Secrets::default()),
        None,
    );
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod production {
    use rclash_backend::profile_sync::SubscriptionSecrets;
    use rclash_core::{
        config::{ensure_secure_dir, write_atomic_secure, AppPaths},
        CoreError,
    };
    use std::{
        collections::HashMap,
        fs,
        path::PathBuf,
        sync::{
            atomic::{AtomicU64, Ordering},
            Mutex,
        },
    };

    pub struct FileSecrets {
        path: PathBuf,
        serial: AtomicU64,
        values: Mutex<HashMap<String, String>>,
    }

    impl FileSecrets {
        pub fn load(paths: &AppPaths) -> Result<Self, CoreError> {
            ensure_secure_dir(&paths.config_dir)?;
            let path = paths.config_dir.join("secrets.json");
            let values: HashMap<String, String> = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            Ok(Self {
                path,
                serial: AtomicU64::new(values.len() as u64),
                values: Mutex::new(values),
            })
        }

        fn persist(&self, values: &HashMap<String, String>) -> Result<(), CoreError> {
            let bytes =
                serde_json::to_vec(values).map_err(|e| CoreError::Serialization(e.to_string()))?;
            write_atomic_secure(&self.path, &bytes)
        }
    }

    impl SubscriptionSecrets for FileSecrets {
        fn insert(&self, value: &str) -> Result<String, CoreError> {
            let key = self.serial.fetch_add(1, Ordering::Relaxed).to_string();
            let mut values = self
                .values
                .lock()
                .map_err(|_| CoreError::Transport("secret vault lock poisoned".into()))?;
            values.insert(key.clone(), value.to_owned());
            self.persist(&values)?;
            Ok(key)
        }
        fn get(&self, key: &str) -> Result<String, CoreError> {
            self.values
                .lock()
                .map_err(|_| CoreError::Transport("secret vault lock poisoned".into()))?
                .get(key)
                .cloned()
                .ok_or_else(|| CoreError::NotFound("Stored secret".into()))
        }
        fn remove(&self, key: &str) -> Result<(), CoreError> {
            let mut values = self
                .values
                .lock()
                .map_err(|_| CoreError::Transport("secret vault lock poisoned".into()))?;
            values.remove(key);
            self.persist(&values)
        }
    }
}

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

#[cfg(any(target_os = "ios", target_os = "android"))]
fn main() {}
