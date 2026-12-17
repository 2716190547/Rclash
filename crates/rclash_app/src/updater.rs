//! Stage while the old proxy is live. A separate copy of this executable owns
//! the swap and watches the replacement until it acknowledges a healthy start.
use rclash_backend::app_update::Package;
use rclash_core::{
    config::{AppPaths, Preferences},
    CoreError,
};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const PREFIX: &str = ".rclash-update-";
const EXE: &str = if cfg!(windows) {
    "rclash_app.exe"
} else {
    "Contents/MacOS/rclash_app"
};
const HELPER: &str = if cfg!(windows) {
    "helper.exe"
} else {
    "helper"
};

pub(crate) fn can_install() -> bool {
    static SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SUPPORTED.get_or_init(|| installation().is_some())
}

fn valid_root_name(name: &str) -> bool {
    let mut comps = Path::new(name).components();
    matches!(comps.next(), Some(Component::Normal(_)))
        && comps.next().is_none()
        && !name.contains(['/', '\\'])
}

fn installation() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        let root = exe.ancestors().nth(EXE.split('/').count())?;
        if root.ends_with("Rclash.app") && exe == root.join(EXE) {
            return Some(root.to_owned());
        }
        return None;
    }
    if cfg!(all(windows, target_arch = "x86_64")) {
        let root = exe.parent()?;
        if exe == root.join(EXE)
            && root.join("Uninstall.exe").is_file()
            && root.parent().is_some()
            && root.file_name().and_then(|n| n.to_str()).is_some_and(valid_root_name)
        {
            return Some(root.to_owned());
        }
    }
    None
}

pub(crate) struct Stage {
    dir: tempfile::TempDir,
    pub bundle: PathBuf,
    pub live: PathBuf,
}

pub(crate) struct Handoff {
    child: Child,
    lock: File,
    dir: tempfile::TempDir,
}

fn ensure(ok: bool, message: &str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(message))
    }
}

pub(crate) fn prepare(package: Package) -> Result<Stage, CoreError> {
    let live = installation().ok_or_else(|| CoreError::Unsupported("Manual install".into()))?;
    let root_name = live
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| valid_root_name(n))
        .ok_or_else(|| CoreError::Unsupported("Invalid install directory".into()))?;
    let parent = live.parent().unwrap();
    let dir = tempfile::Builder::new().prefix(PREFIX).tempdir_in(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))?;
    }
    let bundle = dir.path().join(root_name);
    let archive = package.verified_copy(dir.path())?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // NSIS requires /D= to be last, without quotes even when it contains spaces.
        let status = Command::new(&archive)
            .args(["/S", "/RCLASHSTAGE"])
            .raw_arg(format!("/D={}", bundle.display()))
            .status()?;
        ensure(
            status.success() && bundle.join("Uninstall.exe").is_file(),
            "NSIS staging failed",
        )?;
    }
    #[cfg(not(windows))]
    {
        let status = Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(&archive)
            .arg(dir.path())
            .status()?;
        ensure(status.success(), "Bundle extraction failed")?;
        let status = Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&bundle)
            .status()?;
        ensure(status.success(), "Bundle verification failed")?;
    }
    fs::remove_file(archive)?;
    ensure(bundle.join(EXE).is_file(), "Missing staged application")?;
    Ok(Stage { dir, bundle, live })
}

impl Stage {
    pub fn arm(self, version: &str, prefs: &Preferences) -> io::Result<Handoff> {
        let live_name = self
            .live
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| valid_root_name(n))
            .ok_or_else(|| io::Error::other("Invalid install directory"))?
            .to_owned();
        let dir = self.dir;
        let helper = dir.path().join(HELPER);
        fs::copy(std::env::current_exe()?, &helper)?;
        let lock = File::create(dir.path().join("parent"))?;
        lock.lock()?;
        let mut child = Command::new(helper)
            .arg("--update-helper")
            .current_dir(dir.path().parent().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let data = serde_json::to_vec(&(version, prefs, live_name)).map_err(io::Error::other)?;
        child.stdin.as_mut().unwrap().write_all(&data)?;
        child.stdin.as_mut().unwrap().write_all(b"\n")?;
        let mut ready = [0];
        child.stdout.take().unwrap().read_exact(&mut ready)?;
        ensure(ready == [1], "Updater failed to start")?;
        Ok(Handoff { child, lock, dir })
    }
}

impl Handoff {
    // The helper first confirms the rollback settings. Only an explicit commit
    // and the OS releasing this lock at process exit can start the swap.
    pub fn commit(mut self) -> io::Result<()> {
        self.child.stdin.take().unwrap().write_all(&[1])?;
        let _ = self.dir.keep();
        std::mem::forget(self.lock);
        Ok(())
    }
}

pub fn run_helper() -> io::Result<()> {
    let helper = std::env::current_exe()?;
    let dir = helper.parent().unwrap();
    ensure(
        helper.ends_with(HELPER) && valid_stage(dir),
        "Invalid update location",
    )?;
    let mut data = String::new();
    io::stdin().read_line(&mut data)?;
    let (version, prefs, live_name): (String, Preferences, String) =
        serde_json::from_str(&data).map_err(io::Error::other)?;
    ensure(valid_root_name(&live_name), "Invalid install directory")?;
    let live = dir.parent().unwrap().join(&live_name);
    let staged = dir.join(&live_name);
    let lock = File::options()
        .read(true)
        .write(true)
        .open(dir.join("parent"))?;
    ensure(
        live.join(EXE).is_file() && staged.join(EXE).is_file(),
        "Missing executable",
    )?;
    std::io::stdout().write_all(&[1])?;
    std::io::stdout().flush()?;
    let mut commit = [0];
    io::stdin().read_exact(&mut commit)?;
    ensure(commit == [1], "Update cancelled")?;
    lock.lock()?;
    drop(lock);
    let backup = dir.join("previous");
    let result = swap(&live, &staged, &backup, || {
        launch(&live, dir, &version, &prefs, false)
    });
    if let Err(err) = result {
        eprintln!("Update failed: {err}");
        // Keep the backup if the OS refused to restore its original name.
        let fallback = if backup.join(EXE).is_file() {
            &backup
        } else {
            &live
        };
        let _ = prefs.save_atomic(&AppPaths::resolve().preferences_file());
        launch(fallback, dir, env!("CARGO_PKG_VERSION"), &prefs, true)?;
        if fallback == &backup {
            return Err(err);
        }
    }
    let _ = fs::remove_file(dir.join("parent"));
    let _ = fs::remove_file(dir.join("ready"));
    // Never delete the only copy of an installation on rollback failure.
    if backup.exists() {
        #[cfg(windows)]
        cleanup_windows_install(&backup, &version);
        #[cfg(not(windows))]
        let _ = fs::remove_dir_all(&backup);
    } else {
        let _ = fs::remove_dir_all(&staged);
    }
    #[cfg(not(windows))]
    {
        let _ = fs::remove_file(&helper);
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}

#[cfg(windows)]
fn cleanup_windows_install(backup: &Path, version: &str) {
    use std::os::windows::process::CommandExt;
    // Match the NSIS uninstaller. Retain any extra user files in the backup.
    for file in [
        "rclash_app.exe",
        "rclash_script_runner.exe",
        "rclash_service.exe",
        "Uninstall.exe",
        "Anton-OFL.txt",
        "Concord-LICENSE",
        "Concord-THIRD_PARTY_NOTICES.md",
        "sidecar/concord.exe",
    ] {
        let _ = fs::remove_file(backup.join(file));
    }
    for sub in ["sidecar", "geodb", ""] {
        let _ = fs::remove_dir(backup.join(sub));
    }
    if let Some(system) = std::env::var_os("SystemRoot") {
        let _ = Command::new(PathBuf::from(system).join("System32/reg.exe"))
            .args([
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rclash",
                "/v",
                "DisplayVersion",
                "/d",
                version,
                "/f",
                "/reg:32",
            ])
            .creation_flags(0x08000000)
            .stdout(Stdio::null())
            .status();
    }
}

fn valid_stage(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with(PREFIX))
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    // Windows may still hold image files briefly after the process exits.
    for _ in 0..20 {
        match fs::rename(from, to) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
    fs::rename(from, to)
}

fn swap(
    live: &Path,
    staged: &Path,
    backup: &Path,
    start: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    rename(live, backup)?;
    if let Err(err) = rename(staged, live) {
        rename(backup, live)?;
        return Err(err);
    }
    if let Err(err) = start() {
        rename(live, staged)?;
        rename(backup, live)?;
        return Err(err);
    }
    Ok(())
}

fn launch(
    root: &Path,
    dir: &Path,
    version: &str,
    prefs: &Preferences,
    rollback: bool,
) -> io::Result<()> {
    let ready = dir.join("ready");
    let _ = fs::remove_file(&ready);
    let mut command = Command::new(root.join(EXE));
    command
        .arg("--update-resume")
        .arg(dir)
        .arg(expected_proxy(prefs));
    if rollback {
        command.arg("--update-rollback");
    }
    let mut child = command.stdout(Stdio::null()).spawn()?;
    let start = Instant::now();
    loop {
        ensure(
            child.try_wait()?.is_none(),
            "Application exited during startup",
        )?;
        if fs::read_to_string(&ready).is_ok_and(|v| v == version) {
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(20) {
            // The UI normally quits gracefully after its shorter watchdog.
            // Never terminate the last usable installation.
            if !rollback {
                child.kill()?;
                child.wait()?;
            }
            return Err(io::Error::other("Application did not recover its proxy"));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn expected_proxy(prefs: &Preferences) -> String {
    if prefs.managed_mode_enabled {
        format!(
            "{}-{}-{}-{}",
            prefs.core_engine.binary_stem(),
            prefs.managed_mixed_port,
            prefs.tun_enabled,
            prefs.sysproxy_enabled
        )
    } else {
        "external".into()
    }
}

pub(crate) fn resume_directory(prefs: &Preferences) -> Option<(PathBuf, bool)> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != "--update-resume" {
        return None;
    }
    let dir = PathBuf::from(args.next()?);
    let matches = args.next()?.to_str() == Some(expected_proxy(prefs).as_str());
    (valid_stage(&dir) && dir.join("parent").is_file()).then_some((dir, matches))
}

pub(crate) fn acknowledge(dir: PathBuf) {
    let Ok(mut ready) = File::create_new(dir.join("ready")) else {
        return;
    };
    let _ = ready.write_all(env!("CARGO_PKG_VERSION").as_bytes());
    #[cfg(windows)]
    thread::spawn(move || {
        // The helper cannot unlink its own mapped executable on Windows.
        for _ in 0..60 {
            thread::sleep(Duration::from_millis(500));
            if !dir.join("parent").exists() && fs::remove_file(dir.join(HELPER)).is_ok() {
                let _ = fs::remove_dir(dir);
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_configuration_cannot_confirm_a_managed_restart() {
        let mut prefs = Preferences::default();
        prefs.managed_mode_enabled = true;
        prefs.sysproxy_enabled = true;
        let expected = expected_proxy(&prefs);
        assert_ne!(expected, expected_proxy(&Preferences::default()));
        prefs.tun_enabled = true;
        assert_ne!(expected, expected_proxy(&prefs));
        prefs.tun_enabled = false;
        prefs.managed_mixed_port += 1;
        assert_ne!(expected, expected_proxy(&prefs));
    }

    #[test]
    fn recover_both_a_missing_stage_and_a_failed_restart() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("live");
        let staged = dir.path().join("stage");
        let backup = dir.path().join("backup");
        fs::create_dir(&live).unwrap();
        fs::write(live.join("old"), []).unwrap();
        assert!(swap(&live, &staged, &backup, || Ok(())).is_err());
        assert!(live.join("old").exists());
        fs::create_dir(&staged).unwrap();
        fs::write(staged.join("new"), []).unwrap();
        assert!(swap(&live, &staged, &backup, || Err(io::Error::other("failed"))).is_err());
        assert!(live.join("old").exists() && staged.join("new").exists());
        swap(&live, &staged, &backup, || Ok(())).unwrap();
        assert!(live.join("new").exists() && backup.join("old").exists());
    }

    #[test]
    fn valid_root_name_rejects_traversal_and_accepts_custom_names() {
        assert!(valid_root_name("Rclash"));
        assert!(valid_root_name("My Rclash"));
        assert!(!valid_root_name(""));
        assert!(!valid_root_name(".."));
        assert!(!valid_root_name("."));
        assert!(!valid_root_name("a/b"));
        assert!(!valid_root_name(r"a\b"));
    }
}
