use rclash_service::{
    default_trusted_binary_dirs, render_launchd_plist, render_systemd_unit, BinaryPolicy,
    OsCrashRecoveryHandler, ServiceDaemon, DEFAULT_UNIX_SOCKET,
};
use std::path::PathBuf;
use std::sync::Arc;

fn default_runtime_root() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        PathBuf::from("/Library/Application Support/Rclash/service/runtime")
    }
    #[cfg(target_os = "windows")]
    {
        PathBuf::from(r"C:\ProgramData\Rclash\runtime")
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        PathBuf::from("/var/lib/rclash/runtime")
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut socket_path = PathBuf::from(DEFAULT_UNIX_SOCKET);
    let mut runtime_root = default_runtime_root();
    let mut trusted_dirs = default_trusted_binary_dirs();
    let mut print_unit = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => {
                if let Some(v) = args.next() {
                    socket_path = PathBuf::from(v);
                }
            }
            "--runtime-root" => {
                if let Some(v) = args.next() {
                    runtime_root = PathBuf::from(v);
                }
            }
            "--trusted-dir" => {
                if let Some(v) = args.next() {
                    trusted_dirs.push(PathBuf::from(v));
                }
            }
            "--print-install-unit" => {
                print_unit = true;
            }
            _ => {}
        }
    }

    if print_unit {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("rclash_service"));
        if cfg!(target_os = "macos") {
            println!("{}", render_launchd_plist(&exe, &socket_path));
        } else {
            println!("{}", render_systemd_unit(&exe, &socket_path));
        }
        return;
    }

    let policy = BinaryPolicy {
        trusted_dirs,
        require_root_owner: true,
    };
    let daemon = Arc::new(ServiceDaemon::new(
        policy,
        runtime_root,
        Arc::new(OsCrashRecoveryHandler),
    ));

    #[cfg(unix)]
    {
        if let Err(err) = daemon.serve_unix(&socket_path).await {
            eprintln!("rclash_service failed: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = daemon;
        eprintln!("rclash_service Windows SCM loop requires service host context");
    }
}
