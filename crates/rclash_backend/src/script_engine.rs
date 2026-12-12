use futures::future::BoxFuture;
use rclash_core::traits::{ScriptEngine, ScriptExecutionOutput};
use rclash_core::CoreError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

pub const DEFAULT_SCRIPT_TIMEOUT_SECS: u64 = 5;

#[derive(Debug, Serialize)]
struct RunnerRequest<'a> {
    script: &'a str,
    config: serde_json::Value,
    profile_name: &'a str,
}

#[derive(Debug, Deserialize)]
struct RunnerResponse {
    ok: bool,
    config: Option<serde_json::Value>,
    error: Option<String>,
    #[serde(default)]
    console_logs: Vec<String>,
}

/// Discovers `rclash_script_runner` binary from env, sibling of `current_exe`, or target dir.
pub fn discover_runner_binary() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("RCLASH_SCRIPT_RUNNER_BIN") {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) {
        "rclash_script_runner.exe"
    } else {
        "rclash_script_runner"
    };
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(6) {
            let candidate = ancestor.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Executes Clash Verge-compatible `main(config, profileName)` scripts inside `rclash_script_runner`.
#[derive(Debug, Clone)]
pub struct SubprocessScriptEngine {
    binary_path: PathBuf,
    timeout: Duration,
    heap_limit_mb: Option<usize>,
}

impl SubprocessScriptEngine {
    pub fn new(binary_path: PathBuf) -> Self {
        Self {
            binary_path,
            timeout: Duration::from_secs(DEFAULT_SCRIPT_TIMEOUT_SECS),
            heap_limit_mb: None,
        }
    }

    pub fn from_discovered() -> Result<Self, CoreError> {
        let bin = discover_runner_binary().ok_or_else(|| {
            CoreError::ScriptSandbox(
                "rclash_script_runner binary not found; build it with `cargo build -p rclash_script_runner`".into(),
            )
        })?;
        Ok(Self::new(bin))
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn with_heap_limit_mb(mut self, mb: usize) -> Self {
        self.heap_limit_mb = Some(mb);
        self
    }

    pub fn binary_path(&self) -> &Path {
        &self.binary_path
    }

    pub async fn execute_with_logs(
        &self,
        script: &str,
        config_json: &str,
        profile_name: &str,
    ) -> Result<ScriptExecutionOutput, (CoreError, Vec<String>)> {
        let config_val: serde_json::Value = serde_json::from_str(config_json).map_err(|e| {
            (
                CoreError::Serialization(format!("invalid config JSON for script: {e}")),
                Vec::new(),
            )
        })?;
        let req_bytes = serde_json::to_vec(&RunnerRequest {
            script,
            config: config_val,
            profile_name,
        })
        .map_err(|e| (CoreError::Serialization(e.to_string()), Vec::new()))?;

        let mut cmd = Command::new(&self.binary_path);
        cmd.env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(mb) = self.heap_limit_mb {
            cmd.env("RCLASH_SCRIPT_HEAP_LIMIT_MB", mb.to_string());
        }

        let mut child = cmd.spawn().map_err(|e| {
            (
                CoreError::ScriptSandbox(format!(
                    "failed to spawn {}: {e}",
                    self.binary_path.display()
                )),
                Vec::new(),
            )
        })?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&req_bytes).await;
            let _ = stdin.shutdown().await;
        }

        let wait_fut = child.wait_with_output();
        let output = match tokio::time::timeout(self.timeout, wait_fut).await {
            Ok(Ok(out)) => out,
            Ok(Err(e)) => {
                return Err((
                    CoreError::ScriptSandbox(format!("script runner wait failed: {e}")),
                    Vec::new(),
                ));
            }
            Err(_) => {
                return Err((
                    CoreError::ScriptSandbox(format!(
                        "script execution timed out after {}ms and was terminated",
                        self.timeout.as_millis()
                    )),
                    Vec::new(),
                ));
            }
        };

        let stdout_str = String::from_utf8_lossy(&output.stdout);
        let stderr_str = String::from_utf8_lossy(&output.stderr);

        if let Ok(resp) = serde_json::from_str::<RunnerResponse>(stdout_str.trim()) {
            if resp.ok {
                let cfg = resp.config.ok_or_else(|| {
                    (
                        CoreError::ScriptSandbox("runner returned ok=true without config".into()),
                        resp.console_logs.clone(),
                    )
                })?;
                let out_json = serde_json::to_string(&cfg)
                    .map_err(|e| (CoreError::Serialization(e.to_string()), resp.console_logs.clone()))?;
                return Ok(ScriptExecutionOutput {
                    config_json: out_json,
                    console_logs: resp.console_logs,
                });
            }
            let err_msg = resp
                .error
                .unwrap_or_else(|| "script execution failed".to_string());
            return Err((CoreError::ScriptSandbox(err_msg), resp.console_logs));
        }

        let status_desc = output
            .status
            .code()
            .map(|c| format!("exit code {c}"))
            .unwrap_or_else(|| "killed by signal (possible 256 MiB memory limit exceeded)".into());
        let stderr_excerpt = stderr_str.trim();
        let msg = if stderr_excerpt.is_empty() {
            format!("script sandbox terminated ({status_desc})")
        } else {
            format!("script sandbox terminated ({status_desc}): {stderr_excerpt}")
        };
        Err((CoreError::ScriptSandbox(msg), Vec::new()))
    }
}

impl ScriptEngine for SubprocessScriptEngine {
    fn execute_override(
        &self,
        script: &str,
        config_json: &str,
        profile_name: &str,
    ) -> BoxFuture<'_, Result<ScriptExecutionOutput, CoreError>> {
        let script = script.to_string();
        let config_json = config_json.to_string();
        let profile_name = profile_name.to_string();
        Box::pin(async move {
            self.execute_with_logs(&script, &config_json, &profile_name)
                .await
                .map_err(|(err, _)| err)
        })
    }
}
