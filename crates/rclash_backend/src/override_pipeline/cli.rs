use super::ConfigValidator;
use futures::future::BoxFuture;
use rclash_core::CoreError;
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// Validates candidate YAML by invoking `mihomo -t -d <runtime_dir> -f <candidate_file>`.
#[derive(Debug, Clone)]
pub struct MihomoCliValidator {
    pub mihomo_bin: PathBuf,
}

impl ConfigValidator for MihomoCliValidator {
    fn validate<'a>(
        &'a self,
        runtime_dir: &'a Path,
        candidate_file: &'a Path,
    ) -> BoxFuture<'a, Result<(), CoreError>> {
        Box::pin(async move {
            let mut cmd = Command::new(&self.mihomo_bin);
            crate::hide_console_window(&mut cmd);
            let output = cmd
                .arg("-t")
                .arg("-d")
                .arg(runtime_dir)
                .arg("-f")
                .arg(candidate_file)
                .env("CLASH_RS_COMPATIBILITY_MODE", "1")
                .output()
                .await
                .map_err(|e| CoreError::Validation(format!("failed to run mihomo -t: {e}")))?;
            if output.status.success() {
                Ok(())
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stdout = String::from_utf8_lossy(&output.stdout);
                Err(CoreError::Validation(format!(
                    "mihomo -t failed: {}{}",
                    stdout.trim(),
                    stderr.trim()
                )))
            }
        })
    }
}

/// Validates a profile using Concord's standalone configuration check.
#[derive(Debug, Clone)]
pub struct ConcordCliValidator {
    pub binary_path: PathBuf,
}

impl ConfigValidator for ConcordCliValidator {
    fn validate<'a>(
        &'a self,
        _runtime_dir: &'a Path,
        candidate_file: &'a Path,
    ) -> BoxFuture<'a, Result<(), CoreError>> {
        Box::pin(async move {
            let mut cmd = Command::new(&self.binary_path);
            crate::hide_console_window(&mut cmd);
            let output = cmd
                .args(["-t", "-c"])
                .arg(candidate_file)
                .kill_on_drop(true)
                .output()
                .await
                .map_err(|e| CoreError::Validation(format!("failed to run concord -t: {e}")))?;
            if output.status.success() {
                return Ok(());
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(CoreError::Validation(format!(
                "concord -t failed: {}{}",
                stdout.trim(),
                stderr.trim()
            )))
        })
    }
}
