#[cfg(target_os = "macos")]
fn macos_launch_agent_path() -> Option<std::path::PathBuf> {
    dirs::home_dir().map(|home| {
        home.join("Library")
            .join("LaunchAgents")
            .join("io.rclash.desktop.plist")
    })
}

#[cfg(target_os = "macos")]
fn legacy_macos_launch_agent_path() -> Option<std::path::PathBuf> {
    dirs::home_dir().map(|home| {
        home.join("Library")
            .join("LaunchAgents")
            .join("dev.rclash.app.plist")
    })
}

/// Removes the pre-`io.rclash.desktop` LaunchAgent left behind by older builds so a
/// login cannot launch two instances (and disabling autostart actually disables it).
#[cfg(target_os = "macos")]
fn remove_legacy_macos_launch_agent() {
    if let Some(path) = legacy_macos_launch_agent_path().filter(|path| path.exists()) {
        let _ = std::fs::remove_file(path);
        // Unload the label from the current launchd session as well, since it was
        // registered from the plist we just removed.
        let domain = format!("gui/{}/dev.rclash.app", unsafe { libc::getuid() });
        let _ = std::process::Command::new("/bin/launchctl")
            .args(["bootout", &domain])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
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
        remove_legacy_macos_launch_agent();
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
    #[cfg(target_os = "macos")]
    remove_legacy_macos_launch_agent();
    if enabled {
        #[cfg(target_os = "windows")]
        windows_autostart::sync_on_startup();
        #[cfg(not(target_os = "windows"))]
        let _ = set_launch_at_login(true);
    }
}

#[cfg(test)]
mod tests {
    use super::build_macos_launch_agent_plist;
    use std::path::Path;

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
