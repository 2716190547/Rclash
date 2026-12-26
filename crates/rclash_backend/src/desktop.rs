//! Desktop core validation, replacement and rollback shared by both shells.
#[cfg(windows)]
mod windows_tun;
#[cfg(windows)]
pub use windows_tun::prepare_windows_tun_service;

use crate::{
    sha256_file, ConcordCliValidator, CoreSupervisor, GeoDbManager, ManagedCoreBackend,
    ManagedCoreConfig, MihomoCliValidator, MihomoClient, OverridePipeline, PipelineOutcome,
    RuntimeInjection, ServiceIpcClient, SubprocessScriptEngine, YamlSyntaxValidator,
};
use rclash_core::{
    config::{AppPaths, ConcordRelease, CoreEngine, ProfileIndex},
    models::{CoreEndpoint, EndpointTransport, ProxiesSnapshot},
    traits::CoreBackend,
    CoreError,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Acquire before crash recovery or opening the shared runtime files.
pub fn lock_runtime(paths: &AppPaths) -> Result<std::fs::File, CoreError> {
    rclash_core::config::ensure_secure_dir(&paths.runtime_dir())?;
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(paths.runtime_dir().join("desktop.lock"))?;
    file.try_lock()
        .map_err(|err| CoreError::Transport(format!("Rclash runtime already in use: {err}")))?;
    // A pre-migration desktop build does not know about desktop.lock.
    let dirty = paths.sysproxy_dirty_lock_file();
    match std::fs::read(&dirty) {
        Ok(bytes) => {
            let owner: crate::DirtyLockRecord = serde_json::from_slice(&bytes)
                .map_err(|e| CoreError::Serialization(e.to_string()))?;
            if process_exists(owner.pid) {
                return Err(CoreError::Collision(format!(
                    "System proxy owned by running process {}",
                    owner.pid
                )));
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    Ok(file)
}

#[cfg(unix)]
fn process_exists(pid: u32) -> bool {
    // Signal 0 only queries existence and permissions.
    unsafe {
        libc::kill(pid as i32, 0) == 0
            || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
}
#[cfg(windows)]
fn process_exists(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_INVALID_PARAMETER},
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return GetLastError() != ERROR_INVALID_PARAMETER;
        }
        CloseHandle(handle);
        true
    }
}

pub async fn prepare_runtime(
    pipeline: &OverridePipeline,
    index: &ProfileIndex,
    profile: &rclash_core::models::Profile,
    injection: &RuntimeInjection,
    core_binary: Option<&std::path::Path>,
) -> PipelineOutcome {
    prepare_config(pipeline, index, profile, injection, core_binary, None).await
}

pub fn validator(
    engine: CoreEngine,
    binary: Option<&std::path::Path>,
) -> Box<dyn crate::ConfigValidator> {
    match binary.filter(|p| p.is_file()) {
        Some(bin) if engine == CoreEngine::Concord => Box::new(ConcordCliValidator {
            binary_path: bin.to_owned(),
        }),
        Some(bin) => Box::new(MihomoCliValidator {
            mihomo_bin: bin.to_owned(),
        }),
        None => Box::new(YamlSyntaxValidator),
    }
}

pub async fn prepare_config(
    pipeline: &OverridePipeline,
    index: &ProfileIndex,
    profile: &rclash_core::models::Profile,
    injection: &RuntimeInjection,
    core_binary: Option<&std::path::Path>,
    candidate: Option<String>,
) -> PipelineOutcome {
    let engine = match SubprocessScriptEngine::from_discovered() {
        Ok(engine) => engine,
        Err(err) if crate::override_pipeline::has_script_overrides(index, profile) => {
            return PipelineOutcome {
                success: false,
                rolled_back_to_last_good: false,
                error: Some(err.to_string()),
                console_logs: vec![],
                base_yaml: String::new(),
                runtime_yaml: None,
            }
        }
        Err(_) => SubprocessScriptEngine::new(Default::default()),
    };
    if injection.dns.strategy != rclash_core::config::DnsStrategy::Follow
        && !core_binary.is_some_and(|path| path.is_file())
    {
        return PipelineOutcome {
            success: false,
            rolled_back_to_last_good: false,
            error: Some("Managed DNS requires an installed core for validation".into()),
            console_logs: vec![],
            base_yaml: String::new(),
            runtime_yaml: None,
        };
    }
    let validator = validator(injection.engine, core_binary);
    match candidate {
        Some(yaml) => {
            pipeline
                .prepare_candidate(index, profile, yaml, injection, &engine, validator.as_ref())
                .await
        }
        None => {
            pipeline
                .prepare(index, profile, injection, &engine, validator.as_ref())
                .await
        }
    }
}

pub enum LaunchRuntime<'a> {
    Profile(crate::override_pipeline::RuntimeUpdate<'a>),
    // Both versions use the same validated file. No write or file rollback is needed.
    ConcordUpdate {
        release: &'a ConcordRelease,
        tun: bool,
        yaml: &'a str,
    },
}

pub struct ManagedLaunch<'a> {
    pub config: ManagedCoreConfig,
    pub mixed_port: u16,
    pub elevated: bool,
    pub socket: Option<&'a std::path::Path>,
    pub proxy_backup: Option<String>,
    pub runtime: LaunchRuntime<'a>,
}

impl ManagedLaunch<'_> {
    /// Prepare the previous binary, controller (including its secret) and file
    /// before stopping anything. Never re-run scripts during recovery.
    pub async fn replace(
        self,
        current: &mut Option<Arc<ManagedCoreBackend>>,
        previous_engine: CoreEngine,
        previous_port: u16,
    ) -> Result<Arc<ManagedCoreBackend>, CoreError> {
        let previous = if let Some(old) = current.as_ref() {
            let (binary_path, endpoint) = old
                .running_binary_path()
                .await
                .filter(|path| path.is_file())
                .zip(old.endpoint())
                .ok_or_else(|| {
                    CoreError::Validation("Cannot prepare managed core rollback".into())
                })?;
            let config = ManagedCoreConfig {
                engine: previous_engine,
                paths: self.config.paths.clone(),
                binary_path,
                runtime_config_path: self.config.runtime_config_path.clone(),
                controller_endpoint: endpoint.clone(),
            };
            Some((config, old.is_service_elevated()))
        } else {
            None
        };
        let yaml = match &self.runtime {
            LaunchRuntime::Profile(update) => {
                if current.is_some() && update.previous().is_none() {
                    return Err(CoreError::Validation(
                        "Missing previous runtime configuration".into(),
                    ));
                }
                update.yaml()
            }
            LaunchRuntime::ConcordUpdate { yaml, .. } => *yaml,
        };
        let paths = self.config.paths.clone();
        let result = async {
            if let Some(old) = current.take() {
                old.stop_managed().await?;
            }
            let managed = launch_managed_backend(
                self.config,
                self.mixed_port,
                self.elevated,
                self.socket,
                yaml,
                self.proxy_backup.clone(),
            )
            .await?;
            if let LaunchRuntime::ConcordUpdate { release, tun, .. } = &self.runtime {
                let confirm = async {
                    let version = managed.get_version().await?.version;
                    if !crate::concord::matches_controller(&version, &release.tag)
                        || managed.get_configs().await?.tun.map(|v| v.enable) != Some(*tun)
                    {
                        return Err(CoreError::Validation(format!(
                            "Concord did not confirm {} and tun.enable={tun}",
                            release.tag
                        )));
                    }
                    Ok(())
                };
                let checked = tokio::time::timeout(Duration::from_secs(3), confirm)
                    .await
                    .unwrap_or_else(|_| {
                        Err(CoreError::Transport(
                            "Concord confirmation timed out".into(),
                        ))
                    })
                    .and_then(|()| crate::concord::commit(&paths, release));
                if let Err(error) = checked {
                    managed.stop_managed().await?;
                    return Err(error);
                }
            }
            Ok(managed)
        }
        .await;
        match result {
            Ok(managed) => {
                if let LaunchRuntime::Profile(update) = self.runtime {
                    if let Err(err) = update.confirm() {
                        eprintln!("[rclash] could not save rollback config: {err}");
                    }
                }
                Ok(managed)
            }
            Err(err) => {
                let previous_yaml = match self.runtime {
                    LaunchRuntime::Profile(update) => {
                        let previous = update
                            .previous()
                            .map(|bytes| String::from_utf8_lossy(bytes).into_owned());
                        update.rollback().map_err(|restore| {
                            CoreError::Transport(format!(
                                "{err}. Runtime restore failed: {restore}"
                            ))
                        })?;
                        previous
                    }
                    LaunchRuntime::ConcordUpdate { yaml, .. } => Some(yaml.to_owned()),
                };
                if let (Some((config, elevated)), Some(yaml)) = (previous, previous_yaml) {
                    *current = Some(
                        launch_managed_backend(
                            config,
                            previous_port,
                            elevated,
                            self.socket,
                            &yaml,
                            self.proxy_backup,
                        )
                        .await
                        .map_err(|restore| {
                            CoreError::Transport(format!(
                                "{err}. Previous core restore failed: {restore}"
                            ))
                        })?,
                    );
                }
                Err(err)
            }
        }
    }
}

async fn launch_managed_backend(
    config: ManagedCoreConfig,
    mixed_port: u16,
    use_elevated: bool,
    service_socket: Option<&std::path::Path>,
    runtime_yaml: &str,
    sysproxy_backup_json: Option<String>,
) -> Result<Arc<ManagedCoreBackend>, CoreError> {
    let managed = if use_elevated {
        start_elevated_backend(
            &config.paths,
            config.engine,
            service_socket,
            &config.binary_path,
            runtime_yaml,
            sysproxy_backup_json,
        )
        .await
    } else {
        CoreSupervisor::spawn_and_wait(config, Duration::from_secs(10))
            .await
            .map(|supervisor| Arc::new(ManagedCoreBackend::from_supervisor(supervisor)))
    }?;
    if let Err(err) = managed.wait_for_mixed_port(mixed_port).await {
        managed.stop_managed().await?;
        return Err(err);
    }
    Ok(managed)
}

async fn connect_tun_service(
    socket: Option<&std::path::Path>,
) -> Result<ServiceIpcClient, CoreError> {
    #[cfg(unix)]
    if let Some(socket) = socket {
        return ServiceIpcClient::connect_unix(socket).await;
    }
    #[cfg(not(unix))]
    let _ = socket;
    ServiceIpcClient::connect_default().await
}

pub async fn sync_trusted_core(
    engine: CoreEngine,
    binary: &std::path::Path,
    running: Option<&std::path::Path>,
) -> Result<std::path::PathBuf, CoreError> {
    resolve_trusted_core(engine, binary, running, true).await
}

pub async fn resolve_trusted_core(
    engine: CoreEngine,
    binary: &std::path::Path,
    running: Option<&std::path::Path>,
    allow_prompt: bool,
) -> Result<std::path::PathBuf, CoreError> {
    use crate::tun_service::{service_sync_core_slot_command, trusted_core_slot};

    let expected = sha256_file(binary)?;
    for alternate in [false, true] {
        let path = trusted_core_slot(engine, alternate);
        if sha256_file(&path).is_ok_and(|sha| sha == expected) {
            return Ok(path);
        }
    }
    if !allow_prompt {
        return Err(CoreError::Privilege(
            "Trusted core changed during update".into(),
        ));
    }
    let alternate = running == Some(trusted_core_slot(engine, false).as_path());
    let trusted = trusted_core_slot(engine, alternate);
    let command = service_sync_core_slot_command(engine, binary, alternate);
    let sync_res = tokio::task::spawn_blocking(move || run_elevated_command(&command))
        .await
        .map_err(|err| CoreError::Privilege(err.to_string()))?;
    if sync_res.is_err() || !sha256_file(&trusted).is_ok_and(|sha| sha == expected) {
        return Err(CoreError::Privilege(format!(
            "Administrator authorization cancelled or failed while syncing {} to trusted service directory.",
            engine.display_name()
        )));
    }
    Ok(trusted)
}

async fn start_elevated_backend(
    paths: &AppPaths,
    engine: CoreEngine,
    socket_override: Option<&std::path::Path>,
    binary_path: &std::path::Path,
    runtime_yaml: &str,
    sysproxy_backup_json: Option<String>,
) -> Result<Arc<ManagedCoreBackend>, CoreError> {
    let mut ipc = connect_tun_service(socket_override).await?;

    let expected_sha = Some(sha256_file(binary_path)?);
    let geodb_sources: Vec<(String, std::path::PathBuf)> = GeoDbManager::new(paths.clone())
        .statuses()
        .into_iter()
        .filter(|s| s.exists)
        .map(|s| {
            let name = if engine == CoreEngine::Concord && s.name == "geosite.dat" {
                "GeoSite.dat".into()
            } else {
                s.name
            };
            (name, s.path)
        })
        .collect();

    let started = ipc
        .start_core(
            binary_path.to_path_buf(),
            expected_sha,
            runtime_yaml.to_string(),
            geodb_sources,
            sysproxy_backup_json,
            None,
        )
        .await?;

    let ctrl_addr = started.controller_addr.ok_or_else(|| {
        CoreError::Privilege("rclash_service did not return controller_addr".into())
    })?;
    let ep = CoreEndpoint {
        id: "managed-service".into(),
        name: "Rclash Managed Core (TUN)".into(),
        transport: EndpointTransport::Http {
            base_url: format!("http://{ctrl_addr}"),
            tls_mode: rclash_core::models::TlsMode::SystemRoots,
        },
        secret: started.controller_secret,
        is_auto_discovered: false,
        is_verge_managed: false,
        allow_runtime_config_patch: Some(true),
    };
    let client = Arc::new(MihomoClient::new(ep)?);

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if client.get_version().await.is_ok() {
            break;
        }
        if let Ok(status) = ipc.status_detail().await {
            if !status.running || status.pid.is_some_and(|pid| pid != started.pid) {
                let detail = status.last_exit_error.unwrap_or_else(|| {
                    format!(
                        "elevated {} exited before controller readiness",
                        engine.display_name()
                    )
                });
                return Err(CoreError::Transport(detail));
            }
        }
        if Instant::now() >= deadline {
            let _ = ipc.stop_core().await;
            return Err(CoreError::Transport(format!(
                "timed out waiting for elevated {} controller readiness",
                engine.display_name()
            )));
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }

    Ok(Arc::new(ManagedCoreBackend::from_service_elevated(
        client,
        ipc,
        binary_path.to_path_buf(),
        started.pid,
        started.isolated_runtime_dir,
    )))
}

pub async fn restore_selector_selections(
    backend: &dyn CoreBackend,
    saved_selections: &std::collections::BTreeMap<String, String>,
    previous_proxies: Option<ProxiesSnapshot>,
) {
    let mut desired = saved_selections.clone();
    if let Some(previous) = previous_proxies {
        for group in previous.groups.into_iter().filter(|g| g.is_selector()) {
            if !group.now.is_empty() {
                desired.insert(group.name, group.now);
            }
        }
    }
    if desired.is_empty() {
        return;
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        if let Ok(current) = backend.get_proxies().await {
            for next in current.groups.iter().filter(|g| g.is_selector()) {
                if let Some(target_node) = desired.get(&next.name) {
                    if &next.now != target_node && next.all.iter().any(|n| n == target_node) {
                        let _ = backend
                            .select_proxy(next.name.clone(), target_node.clone())
                            .await;
                    }
                }
            }
        }
    })
    .await;
}

#[cfg(target_os = "windows")]
fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                if backslashes > 0 {
                    out.push_str(&"\\".repeat(backslashes));
                    backslashes = 0;
                }
                out.push(ch);
            }
        }
    }
    if backslashes > 0 {
        out.push_str(&"\\".repeat(backslashes * 2));
    }
    out.push('"');
    out
}

#[cfg(target_os = "windows")]
pub fn run_elevated_command(command: &[String]) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, WaitForSingleObject, INFINITE,
    };
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    const ERROR_CANCELLED: u32 = 1223;

    let (program, args) = command
        .split_first()
        .ok_or_else(|| "empty elevated command".to_string())?;

    let temp_dir = tempfile::tempdir().map_err(|e| format!("failed to create temp dir: {e}"))?;
    let error_log = temp_dir.path().join("rclash_elevated_error.txt");

    let (target_exe, params_str) = if program.eq_ignore_ascii_case("cmd")
        && args.len() == 2
        && args[0].eq_ignore_ascii_case("/C")
    {
        let script_path = temp_dir.path().join("rclash_elevated.cmd");
        let body = &args[1];
        let script = format!(
            "@echo off\r\nchcp 65001 >nul\r\nsetlocal\r\n({body}) >\"{}\" 2>&1\r\nexit /b %ERRORLEVEL%\r\n",
            error_log.display()
        );
        std::fs::write(&script_path, script.as_bytes())
            .map_err(|e| format!("failed to write elevated script: {e}"))?;
        (
            "cmd.exe".to_string(),
            format!("/D /C \"{}\"", script_path.display()),
        )
    } else {
        let mut final_args: Vec<String> = args.to_vec();
        if final_args.iter().any(|a| {
            matches!(
                a.as_str(),
                "--install-service" | "--uninstall-service" | "--sync-core"
            )
        }) {
            final_args.push("--error-file".into());
            final_args.push(error_log.display().to_string());
        }
        let joined = final_args
            .iter()
            .map(|a| quote_windows_arg(a))
            .collect::<Vec<_>>()
            .join(" ");
        (program.clone(), joined)
    };

    let to_wide = |s: &str| -> Vec<u16> { OsStr::new(s).encode_wide().chain(Some(0)).collect() };
    let verb = to_wide("runas");
    let file = to_wide(&target_exe);
    let params = to_wide(&params_str);

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: params.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };

    let ok = unsafe { ShellExecuteExW(&mut sei) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_CANCELLED {
            return Err("Administrator authorization was cancelled.".to_string());
        }
        return Err(format!("UAC elevation failed (error {code})"));
    }

    if sei.hProcess.is_null() {
        return Err("UAC elevation did not return a process handle.".to_string());
    }

    unsafe {
        WaitForSingleObject(sei.hProcess, INFINITE);
    }
    let mut exit_code = 1u32;
    let got_code = unsafe { GetExitCodeProcess(sei.hProcess, &mut exit_code) };
    unsafe {
        CloseHandle(sei.hProcess);
    }

    if got_code == 0 {
        return Err("failed to read elevated command exit status".to_string());
    }
    if exit_code != 0 {
        if let Ok(detail) = std::fs::read_to_string(&error_log) {
            let trimmed = detail.trim();
            if !trimmed.is_empty() {
                return Err(trimmed.to_string());
            }
        }
        return Err(format!("elevated command exited with status {exit_code}"));
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn run_elevated_command(command: &[String]) -> Result<(), String> {
    let Some((prog, args)) = command.split_first() else {
        return Err("empty elevated command".to_string());
    };
    match std::process::Command::new(prog).args(args).output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if stderr.is_empty() {
                Err(format!("command exited with {}", out.status))
            } else {
                Err(format!("command failed ({}): {stderr}", out.status))
            }
        }
        Err(err) => Err(err.to_string()),
    }
}
