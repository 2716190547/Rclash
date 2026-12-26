mod icons;
#[cfg(all(debug_assertions, rclash_desktop))]
pub mod preview_data;
#[cfg(not(target_arch = "wasm32"))]
pub mod secrets;
mod ui;

fn client_app<S: 'static>(spec: rune::AppSpec<S>) -> rune::App<S> {
    // Leave live rows and overscan alone. Only cache a short scroll-back
    // window, and let Rune's native workers retire after the startup burst.
    rune::App::new(spec)
        .virtual_row_cold_budget(128 << 10, 64)
        .task_pool_keep_threads(0)
}

fn build_label() -> String {
    let platform = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        "android" => "Android",
        "ios" => "iOS",
        _ if cfg!(target_arch = "wasm32") => "Web",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    format!("v{} · Rune · {platform} {arch}", env!("CARGO_PKG_VERSION"))
}

// Shared scalar design tokens (migrated from Mark UI).
#[allow(dead_code)]
pub(crate) mod tk {
    include!("tokens.rs");
    pub use rclash_core::layout::*;
    pub const PROFILES_SPLIT_W: f32 = 780.0;
    pub const PROFILE_LIST_MIN_W: f32 = 272.0;
    pub const PROFILE_LIST_MAX_W: f32 = 360.0;
    pub const PROFILE_EDITOR_H: f32 = 360.0;
    pub const PROFILE_EDITOR_SPLIT_H: f32 = 560.0;
    pub const DNS_EDITOR_H: f32 = 240.0;
}

#[cfg(not(target_arch = "wasm32"))]
include!("native.rs");

#[cfg(rclash_ios_device)]
pub mod ios_vpn;
#[cfg(any(target_os = "ios", target_os = "android"))]
mod mobile;
#[cfg(any(target_os = "ios", target_os = "android"))]
pub use mobile::run_mobile;

#[cfg(target_arch = "wasm32")]
mod remote;
#[cfg(target_arch = "wasm32")]
pub use remote::run_remote;

#[cfg(target_os = "android")]
pub use mobile::{InstallResult, INSTALL_APK};
#[cfg(target_os = "android")]
pub use profiles::scan::{scan_finished, SCAN_QR};
