#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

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
    if first_arg.as_deref() == Some("--update-helper") {
        rclash_backend::app_updater::run_helper()?;
        return Ok(());
    }

    #[cfg(debug_assertions)]
    if first_arg.as_deref() == Some("--mobile-preview") {
        return run_preview([], runtime);
    }

    // The preview runner passes a JSON endpoint array. Keep that isolated path
    // intact while the normal binary uses durable desktop storage.
    if let Some(input) = first_arg.as_deref() {
        if let Ok(endpoints) = serde_json::from_str::<[CoreEndpoint; 2]>(input) {
            return run_preview(endpoints, runtime);
        }
    }

    #[cfg(windows)]
    if first_arg.as_deref() == Some("--remove-autostart") {
        rclash_backend::autostart::set_launch_at_login(false)?;
        return Ok(());
    }
    let paths = AppPaths::resolve_with_portable(std::env::args_os().any(|arg| arg == "--portable"));
    if std::env::args_os().any(|arg| arg == "--import-verge") {
        rclash_backend::ClashVergeImporter::import_cli(&paths)?;
        return Ok(());
    }
    if !rune::single_instance("com.rclash.Rune") {
        return Ok(());
    }
    let _runtime_lock = rclash_backend::desktop::lock_runtime(&paths)?;
    let preferences = Preferences::load_or_default(&paths.preferences_file());
    let secrets = Arc::new(rclash_rune::secrets::FileSecrets::load(&paths)?);
    let host = Arc::new(rclash_rune::desktop::DesktopHost::new(
        paths.clone(),
        preferences.clone(),
        runtime.handle().clone(),
    )?);
    let mut backends: Vec<Arc<dyn CoreBackend>> = Vec::new();
    let discovered = runtime.block_on(discover_local_endpoints(&[]));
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
    let resume = rclash_backend::app_updater::resume_directory(&preferences);
    if matches!(resume, Some((_, false))) {
        return Err("Updated Rune preferences changed during installation".into());
    }
    let bootstrap_error = match runtime.block_on(host.bootstrap()) {
        Ok(()) => None,
        Err(err) if resume.is_some() => return Err(err.into()),
        Err(err) => {
            let message = rclash_core::buffers::redact_secrets(&err.to_string());
            eprintln!("Rune managed host: {message}");
            Some(message)
        }
    };
    if let Some((dir, _)) = resume {
        use rclash_state::managed::{LocalStatus, ManagedHost};
        let deadline = std::time::Instant::now() + rclash_backend::app_updater::RECOVERY_TIMEOUT;
        while preferences.managed_mode_enabled {
            let status = runtime.block_on(host.status());
            let proxy_ready = std::net::TcpStream::connect_timeout(
                &(
                    std::net::Ipv4Addr::LOCALHOST,
                    preferences.managed_mixed_port,
                )
                    .into(),
                std::time::Duration::from_millis(300),
            )
            .is_ok();
            let takeover_ready = status.is_ok_and(|status| match status {
                LocalStatus::Running(takeover) => {
                    takeover.system_proxy == preferences.sysproxy_enabled
                        && takeover.tun == preferences.tun_enabled
                }
                _ => false,
            });
            if takeover_ready && proxy_ready {
                break;
            }
            if std::time::Instant::now() >= deadline {
                return Err("Rune proxy did not recover after application update".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        rclash_backend::app_updater::acknowledge(dir);
        rclash_backend::app_update::discard(&paths);
    }
    use rclash_state::managed::ManagedHost;
    if let Some(backend) = host.backend() {
        backends.insert(0, backend);
    }
    rclash_rune::run(
        backends,
        runtime.handle().clone(),
        paths,
        secrets,
        Some(host),
        bootstrap_error,
    );
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn run_preview(
    endpoints: impl IntoIterator<Item = rclash_core::models::CoreEndpoint>,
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
    let secrets = Arc::new(preview::Secrets::default());
    let startup_error = None;
    #[cfg(debug_assertions)]
    let startup_error = if backends.is_empty() {
        runtime
            .block_on(rclash_rune::preview_data::seed(&paths, secrets.clone()))
            .err()
            .map(|error| format!("Preview subscription: {error}"))
    } else {
        startup_error
    };
    eprintln!("Rune preferences: {}", paths.preferences_file().display());
    rclash_rune::run(
        backends,
        runtime.handle().clone(),
        paths,
        secrets,
        None,
        startup_error,
    );
    Ok(())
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
fn main() {
    #[cfg(rclash_ios_device)]
    rclash_rune::run_mobile(|paths, _| Some(rclash_rune::ios_vpn::host(paths)));
    #[cfg(not(rclash_ios_device))]
    rclash_rune::run_mobile(|_, _| None);
}

#[cfg(target_arch = "wasm32")]
fn main() {
    rclash_rune::run_remote();
}
