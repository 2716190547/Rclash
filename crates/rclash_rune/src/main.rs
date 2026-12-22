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
    let prefs = directory.path().join("preferences.toml");
    eprintln!("Rune preferences: {}", prefs.display());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    rclash_rune::run(backends, runtime.handle().clone(), prefs);
    Ok(())
}

// Native mobile hosts enter through the library.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn main() {}
