use gpui::{point, px, Decorations, TitlebarOptions, Window, WindowDecorations};
use std::sync::atomic::{AtomicBool, Ordering};

pub const DEFAULT_UI_FONT: &str = ".SystemUIFont";

pub const DEFAULT_MONO_FONT: &str = if cfg!(target_os = "macos") {
    ".AppleSystemUIFontMonospaced"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

pub const SHORTCUT_MODIFIER: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "secondary"
};

pub const MODIFIER_SYMBOL: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl+"
};

pub fn shortcut_hint(key: &str) -> String {
    format!("{MODIFIER_SYMBOL}{key}")
}

pub fn titlebar_options(title: &str, traffic_light_y: f32) -> Option<TitlebarOptions> {
    if cfg!(target_os = "macos") {
        Some(TitlebarOptions {
            title: Some(title.to_string().into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(traffic_light_y))),
        })
    } else if cfg!(target_os = "windows") {
        Some(TitlebarOptions {
            title: Some(title.to_string().into()),
            appears_transparent: true,
            traffic_light_position: None,
        })
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
pub fn compact_traffic_lights(window: &Window) {
    use objc2_app_kit::{NSView, NSWindowButton};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    if window.is_fullscreen() {
        return;
    }
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: GPUI lends the live NSView on the main thread for this callback.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let Some(native) = view.window() else {
        return;
    };
    let [Some(close), Some(minimize), Some(zoom)] = [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ]
    .map(|kind| native.standardWindowButton(kind)) else {
        return;
    };

    // GPUI preserves the spacing between the live buttons on subsequent layouts.
    let frame = close.frame();
    let step = frame.size.width + f64::from(crate::tokens::MACOS_TRAFFIC_LIGHT_GAP);
    let mut origin = frame.origin;
    for button in [minimize, zoom] {
        origin.x += step;
        if button.frame().origin != origin {
            button.setFrameOrigin(origin);
        }
    }
}

pub fn window_decorations() -> Option<WindowDecorations> {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        None
    } else {
        Some(WindowDecorations::Server)
    }
}

pub fn should_render_client_window_controls(
    is_macos: bool,
    is_windows: bool,
    decorations: Decorations,
    is_fullscreen: bool,
) -> bool {
    if is_fullscreen || is_macos {
        return false;
    }
    is_windows || matches!(decorations, Decorations::Client { .. })
}

pub fn window_uses_client_controls(window: &Window) -> bool {
    should_render_client_window_controls(
        cfg!(target_os = "macos"),
        cfg!(target_os = "windows"),
        window.window_decorations(),
        window.is_fullscreen(),
    )
}

pub fn window_uses_linux_csd(window: &Window) -> bool {
    !cfg!(target_os = "macos")
        && !cfg!(target_os = "windows")
        && matches!(window.window_decorations(), Decorations::Client { .. })
}

#[cfg(target_os = "windows")]
pub struct SingleInstanceGuard(windows_sys::Win32::Foundation::HANDLE);

#[cfg(target_os = "windows")]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub fn acquire_single_instance_lock() -> Option<SingleInstanceGuard> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, FindWindowExW, PostMessageW, ASFW_ANY, HWND_MESSAGE, WM_APP,
    };

    const WM_TRAY_SHOW_WINDOW: u32 = WM_APP + 2;

    let name: Vec<u16> = OsStr::new("Local\\RclashSingleInstanceMutex")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return Some(SingleInstanceGuard(std::ptr::null_mut()));
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // A residual Run entry must not bring a silent logon task to the foreground.
        if std::env::args_os().any(|arg| arg == "--autostart") {
            unsafe { CloseHandle(handle) };
            return None;
        }
        let class_name: Vec<u16> = OsStr::new("RclashTrayMsgClass")
            .encode_wide()
            .chain(Some(0))
            .collect();
        unsafe {
            let tray_hwnd = FindWindowExW(
                HWND_MESSAGE,
                std::ptr::null_mut(),
                class_name.as_ptr(),
                std::ptr::null(),
            );
            if !tray_hwnd.is_null() {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(tray_hwnd, WM_TRAY_SHOW_WINDOW, 0, 0);
            }
            CloseHandle(handle);
        }
        return None;
    }
    Some(SingleInstanceGuard(handle))
}

#[cfg(not(target_os = "windows"))]
pub struct SingleInstanceGuard;

#[cfg(not(target_os = "windows"))]
pub fn acquire_single_instance_lock() -> Option<SingleInstanceGuard> {
    Some(SingleInstanceGuard)
}

static SCREEN_ASLEEP: AtomicBool = AtomicBool::new(false);

pub fn is_screen_asleep() -> bool {
    SCREEN_ASLEEP.load(Ordering::Relaxed)
}

#[cfg(target_os = "macos")]
pub fn set_dock_policy(hide_dock: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let policy = if hide_dock {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    };
    app.setActivationPolicy(policy);
    if !hide_dock {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_dock_policy(_hide_dock: bool) {}

/// Hints the OS allocator to release unused resident pages back to the kernel when entering lightweight mode.
#[cfg(target_os = "macos")]
pub fn reclaim_memory() {
    extern "C" {
        fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
    }
    unsafe {
        let _ = malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn reclaim_memory() {}

#[cfg(target_os = "macos")]
pub fn install_screen_sleep_observer() {
    use block2::RcBlock;
    use objc2_app_kit::{
        NSWorkspace, NSWorkspaceScreensDidSleepNotification, NSWorkspaceScreensDidWakeNotification,
    };
    use objc2_foundation::NSNotification;
    use std::ptr::NonNull;
    use std::sync::Once;

    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        for (name, asleep) in unsafe {
            [
                (NSWorkspaceScreensDidSleepNotification, true),
                (NSWorkspaceScreensDidWakeNotification, false),
            ]
        } {
            let block = RcBlock::new(move |_: NonNull<NSNotification>| {
                SCREEN_ASLEEP.store(asleep, Ordering::Relaxed);
            });
            // The observer lives for the whole process, so its token is never removed.
            let token = unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            };
            std::mem::forget(token);
        }
    });
}

#[cfg(not(target_os = "macos"))]
pub fn install_screen_sleep_observer() {}

pub use rclash_backend::desktop::run_elevated_command;

/// Opens a directory or file in the OS file manager, creating the directory if needed.
pub fn open_path_in_file_manager(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// Detects the primary outbound LAN IPv4/IPv6 address without transmitting any packets.
pub fn detect_lan_ip() -> Option<String> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    if ip.is_loopback() || ip.is_unspecified() {
        return None;
    }
    Some(ip.to_string())
}

/// Returns the current process memory footprint in bytes (macOS `phys_footprint` matching
/// Activity Monitor with RSS fallback; Linux RSS).
pub fn current_process_rss_bytes() -> u64 {
    #[cfg(target_os = "macos")]
    unsafe {
        #[repr(C)]
        struct TaskVmInfoRev1 {
            virtual_size: u64,
            region_count: i32,
            page_size: i32,
            resident_size: u64,
            resident_size_peak: u64,
            device: u64,
            device_peak: u64,
            internal: u64,
            internal_peak: u64,
            external: u64,
            external_peak: u64,
            reusable: u64,
            reusable_peak: u64,
            purgeable_volatile_pmap: u64,
            purgeable_volatile_resident: u64,
            purgeable_volatile_virtual: u64,
            compressed: u64,
            compressed_peak: u64,
            compressed_lifetime: u64,
            phys_footprint: u64,
        }
        extern "C" {
            static mach_task_self_: u32;
            fn task_info(
                target_task: u32,
                flavor: u32,
                task_info_out: *mut TaskVmInfoRev1,
                task_info_outCnt: *mut u32,
            ) -> i32;
        }
        const TASK_VM_INFO: u32 = 22;
        let mut info = std::mem::zeroed::<TaskVmInfoRev1>();
        let mut count = (std::mem::size_of::<TaskVmInfoRev1>() / std::mem::size_of::<u32>()) as u32;
        let kr = task_info(mach_task_self_, TASK_VM_INFO, &mut info, &mut count);
        if kr == 0 {
            if info.phys_footprint > 0 {
                info.phys_footprint
            } else {
                info.resident_size
            }
        } else {
            0
        }
    }
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| {
                status.lines().find_map(|line| {
                    line.strip_prefix("VmRSS:")?
                        .split_whitespace()
                        .next()?
                        .parse::<u64>()
                        .ok()
                })
            })
            .unwrap_or_default()
            .saturating_mul(1024)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        0
    }
}

#[cfg(target_os = "macos")]
fn macos_launch_agent_path() -> Option<std::path::PathBuf> {
    dirs::home_dir().map(|home| {
        home.join("Library")
            .join("LaunchAgents")
            .join("io.rclash.desktop.plist")
    })
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(any(target_os = "macos", test))]
fn build_macos_launch_agent_plist(exe_path: &std::path::Path) -> String {
    let escaped = xml_escape(&exe_path.display().to_string());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>io.rclash.desktop</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped}</string>
        <string>--autostart</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
</dict>
</plist>
"#
    )
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn linux_autostart_desktop_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|dir| dir.join("autostart").join("rclash.desktop"))
}

#[cfg(target_os = "windows")]
mod windows_autostart;

#[cfg(any(target_os = "windows", test))]
fn windows_logon_task(sid: &str, exe: &std::path::Path) -> String {
    let command = xml_escape(&exe.to_string_lossy());
    format!(
        r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><LogonTrigger><UserId>{sid}</UserId></LogonTrigger></Triggers>
  <Principals>
    <Principal id="User">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="User">
    <Exec><Command>{command}</Command><Arguments>--autostart</Arguments></Exec>
  </Actions>
</Task>"#
    )
}

pub fn is_launch_at_login_enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_launch_agent_path().is_some_and(|p| p.exists())
    }
    #[cfg(target_os = "windows")]
    {
        windows_autostart::is_enabled()
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        linux_autostart_desktop_path().is_some_and(|p| p.exists())
    }
}

pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let path = macos_launch_agent_path()
            .ok_or_else(|| "Unable to resolve user LaunchAgents directory".to_string())?;
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Failed to resolve executable path: {e}"))?;
            let plist = build_macos_launch_agent_plist(&exe);
            rclash_core::config::write_atomic_secure(&path, plist.as_bytes())
                .map_err(|e| format!("Failed to write LaunchAgent plist: {e}"))?;
        } else if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("Failed to remove LaunchAgent plist: {e}"))?;
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        windows_autostart::set_enabled(enabled)
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let path = linux_autostart_desktop_path()
            .ok_or_else(|| "Unable to resolve XDG autostart directory".to_string())?;
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Failed to resolve executable path: {e}"))?;
            let desktop = format!(
                "[Desktop Entry]\nType=Application\nName=Rclash\nExec=\"{}\" --autostart\nX-GNOME-Autostart-enabled=true\n",
                exe.display()
            );
            rclash_core::config::write_atomic_secure(&path, desktop.as_bytes())
                .map_err(|e| format!("Failed to write autostart desktop entry: {e}"))?;
        } else if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("Failed to remove autostart desktop entry: {e}"))?;
        }
        Ok(())
    }
}

/// Refreshes the OS autostart entry on launch if Launch at Login is enabled,
/// keeping the target binary path accurate across app upgrades/moves.
pub fn sync_launch_at_login_if_enabled(enabled: bool) {
    if enabled {
        #[cfg(target_os = "windows")]
        windows_autostart::sync_on_startup();
        #[cfg(not(target_os = "windows"))]
        let _ = set_launch_at_login(true);
    }
}

#[cfg(test)]
mod tests {
    use super::{build_macos_launch_agent_plist, current_process_rss_bytes};
    use std::path::Path;

    #[test]
    fn rss_bytes_nonzero_on_unix() {
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            assert!(current_process_rss_bytes() > 0);
        }
    }

    #[test]
    fn windows_task_targets_only_the_current_user_and_preserves_silent_start() {
        let xml = super::windows_logon_task("S-1-5-21-123", Path::new(r"C:\R&D App\代理.exe"));
        assert_eq!(xml.matches("<UserId>S-1-5-21-123</UserId>").count(), 2);
        assert!(xml.contains("<LogonTrigger>"));
        assert!(!xml.contains("<Delay>"));
        assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
        assert!(xml.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(xml.contains(r"<Command>C:\R&amp;D App\代理.exe</Command>"));
        assert!(xml.contains("<Arguments>--autostart</Arguments>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
    }

    #[test]
    fn macos_launch_agent_plist_escapes_path_and_sets_autostart_arg() {
        let plist = build_macos_launch_agent_plist(Path::new(
            "/Applications/R&D/Rclash.app/Contents/MacOS/rclash_app",
        ));
        assert!(plist.contains("io.rclash.desktop"));
        assert!(plist.contains("/Applications/R&amp;D/Rclash.app/Contents/MacOS/rclash_app"));
        assert!(plist.contains("<string>--autostart</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
    }
}
