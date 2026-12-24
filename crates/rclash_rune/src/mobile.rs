use rclash_core::config::AppPaths;
use std::sync::{Arc, OnceLock};

pub fn run_mobile(
    make_host: impl FnOnce(
        &AppPaths,
        &tokio::runtime::Handle,
    ) -> Option<Arc<dyn rclash_state::managed::ManagedHost>>,
) {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("mobile runtime")
    });
    #[cfg(target_os = "android")]
    let root = rune::android::files_dir().expect("Android application files");
    #[cfg(target_os = "ios")]
    let root = std::path::PathBuf::from(std::env::var_os("HOME").expect("iOS sandbox"))
        .join("Library/Application Support/Rclash");
    let paths = AppPaths {
        config_dir: root.join("config"),
        data_dir: root.join("data"),
    };
    let secrets = Arc::new(crate::secrets::FileSecrets::load(&paths).expect("app secrets"));
    let host = make_host(&paths, runtime.handle());
    crate::run(vec![], runtime.handle().clone(), paths, secrets, host);
}
