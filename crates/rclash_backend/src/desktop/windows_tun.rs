use super::run_elevated_command;
use crate::{
    service_install_command_for_engine, sha256_file, trusted_service_bin_dir, ServiceIpcClient,
};
use rclash_core::{config::CoreEngine, CoreError};
use std::{io, path::Path, ptr};
use windows_sys::Win32::{
    Foundation::ERROR_SERVICE_DOES_NOT_EXIST,
    System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
        SERVICE_QUERY_STATUS, SERVICE_STATUS, SERVICE_STOPPED,
    },
};

// A missing pipe can also mean that a running service is busy or starting.
// Only a missing or stopped SCM entry allows installation without an IPC status.
fn missing_or_stopped() -> io::Result<bool> {
    let name: Vec<_> = "RclashService\0".encode_utf16().collect();
    // SAFETY: local SCM, terminated service name, handles closed after their last use.
    unsafe {
        let scm = OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return Err(io::Error::last_os_error());
        }
        let service = OpenServiceW(scm, name.as_ptr(), SERVICE_QUERY_STATUS);
        let result = if service.is_null() {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) {
                Ok(true)
            } else {
                Err(error)
            }
        } else {
            let mut status = SERVICE_STATUS::default();
            let state = if QueryServiceStatus(service, &mut status) == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(status.dwCurrentState == SERVICE_STOPPED)
            };
            CloseServiceHandle(service);
            state
        };
        CloseServiceHandle(scm);
        result
    }
}

/// Called only on explicit TUN activation, before the ordinary proxy is stopped.
/// The caller re-probes the protocol and checks the trusted core after elevation.
pub async fn prepare_windows_tun_service(
    engine: CoreEngine,
    binary: &Path,
) -> Result<(), CoreError> {
    let bundled = std::env::current_exe()?.with_file_name("rclash_service.exe");
    let installed = trusted_service_bin_dir().join("rclash_service.exe");
    let hash = sha256_file(&bundled);
    match ServiceIpcClient::connect_default().await {
        Ok(mut client) => {
            let (version, _) = client.ping().await?;
            if client.status_detail().await?.running {
                return Err(CoreError::Collision(
                    "RclashService already hosts a core".into(),
                ));
            }
            // A portable copy must not downgrade a newer system-wide service.
            let bundled_version =
                semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version");
            if semver::Version::parse(&version).is_ok_and(|v| v > bundled_version)
                || !bundled.is_file()
                || sha256_file(&installed).is_ok_and(|actual| hash.as_ref().ok() == Some(&actual))
            {
                return Ok(());
            }
        }
        Err(err) => {
            if !missing_or_stopped()
                .map_err(|e| CoreError::Privilege(format!("RclashService: {e} ({err})")))?
            {
                return Err(err);
            }
        }
    }

    let hash = hash.map_err(|e| CoreError::Privilege(format!("{}: {e}", bundled.display())))?;
    let command = service_install_command_for_engine(&bundled, engine, Some(binary));
    tokio::task::spawn_blocking(move || run_elevated_command(&command))
        .await
        .map_err(|e| CoreError::Privilege(e.to_string()))?
        .map_err(CoreError::Privilege)?;
    crate::verify_sha256_file(&installed, &hash)
}
