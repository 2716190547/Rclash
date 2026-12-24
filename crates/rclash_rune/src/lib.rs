mod icons;
#[cfg(not(target_arch = "wasm32"))]
pub mod secrets;
mod ui;

// Mark UI's scalar tokens are independent of GPUI.
#[allow(dead_code, unexpected_cfgs)]
pub(crate) mod tk {
    include!("../../../vendor/mark-ui/src/tokens.rs");
    pub use rclash_core::layout::*;
    pub const PROFILES_SPLIT_W: f32 = 780.0;
    pub const PROFILE_LIST_MIN_W: f32 = 272.0;
    pub const PROFILE_LIST_MAX_W: f32 = 360.0;
    pub const DNS_EDITOR_H: f32 = 240.0;
}

#[cfg(not(target_arch = "wasm32"))]
include!("native.rs");

#[cfg(any(target_os = "ios", target_os = "android"))]
mod mobile;
#[cfg(any(target_os = "ios", target_os = "android"))]
pub use mobile::run_mobile;

#[cfg(target_arch = "wasm32")]
mod remote;
#[cfg(target_arch = "wasm32")]
pub use remote::run_remote;
