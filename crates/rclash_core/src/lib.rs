pub mod buffers;
pub mod capabilities;
pub mod config;
pub mod error;
pub mod formatting;
pub mod hotkeys;
pub mod i18n;
pub mod layout;
pub mod models;
pub mod navigation;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod service_ipc;
pub mod theme;
pub mod traffic_chart;
pub mod traits;
pub mod url_encode;

pub use capabilities::BackendCapabilities;
pub use error::CoreError;

/// Hints the OS allocator / memory manager to release unused physical pages.
/// Intended for idle, tray, and memory-warning transitions rather than hot ticks.
pub fn trim_process_working_set() {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
        }
        unsafe {
            let _ = malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
        }
    }
    #[cfg(target_os = "android")]
    {
        extern "C" {
            fn mallopt(option: i32, value: i32) -> i32;
        }
        const M_PURGE: i32 = -101;
        unsafe {
            let _ = mallopt(M_PURGE, 0);
        }
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: `malloc_trim` takes no pointers and returns unused heap arenas to the OS.
        unsafe {
            let _ = libc::malloc_trim(0);
        }
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        // Passing (SIZE_T)-1 for both bounds trims the current working set
        // without imposing a hard minimum or maximum cap.
        unsafe {
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }
}
