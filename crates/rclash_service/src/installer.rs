use std::path::Path;

pub const MACOS_SERVICE_LABEL: &str = "io.rclash.service";
pub const LINUX_SERVICE_NAME: &str = "rclash-service";
pub const WINDOWS_SERVICE_NAME: &str = "RclashService";

pub fn render_launchd_plist(service_bin: &Path, socket_path: &Path) -> String {
    let bin = service_bin.display();
    let sock = socket_path.display();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{MACOS_SERVICE_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{bin}</string>
        <string>--socket</string>
        <string>{sock}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>StandardOutPath</key>
    <string>/var/log/rclash-service.log</string>
    <key>StandardErrorPath</key>
    <string>/var/log/rclash-service.err.log</string>
</dict>
</plist>
"#
    )
}

pub fn render_systemd_unit(service_bin: &Path, socket_path: &Path) -> String {
    let bin = service_bin.display();
    let sock = socket_path.display();
    format!(
        r#"[Unit]
Description=Rclash Privileged TUN & Crash-Recovery Service
After=network-online.target

[Service]
Type=simple
ExecStart={bin} --socket {sock}
Restart=on-failure
RestartSec=2s
NoNewPrivileges=no
ProtectHome=read-only

[Install]
WantedBy=multi-user.target
"#
    )
}

pub fn windows_sc_create_args(service_bin: &Path) -> Vec<String> {
    vec![
        "create".into(),
        WINDOWS_SERVICE_NAME.into(),
        format!("binPath= \"{}\"", service_bin.display()),
        "start= auto".into(),
        "DisplayName= Rclash Privileged Service".into(),
    ]
}
