//! Wire protocol between the app and `rclash_service`.
//! Each frame is a little-endian `u32` length followed by one JSON message.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
pub const DEFAULT_UNIX_SOCKET: &str = "/var/run/rclash-service.sock";
pub const DEFAULT_WINDOWS_PIPE: &str = r"\\.\pipe\rclash-service";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServiceRequest {
    Ping,
    Status,
    StartCore {
        binary_path: PathBuf,
        expected_sha256: Option<String>,
        config_yaml: String,
        #[serde(default)]
        geodb_sources: Vec<(String, PathBuf)>,
        #[serde(default)]
        sysproxy_backup_json: Option<String>,
        #[serde(default)]
        controller_addr: Option<String>,
    },
    ReloadConfig {
        config_yaml: String,
    },
    StopCore,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServiceResponse {
    Pong {
        version: String,
        protocol_version: u32,
    },
    Started {
        pid: u32,
        isolated_runtime_dir: PathBuf,
        #[serde(default)]
        controller_addr: Option<String>,
        #[serde(default)]
        controller_secret: Option<String>,
    },
    Reloaded,
    Stopped,
    Status {
        running: bool,
        pid: Option<u32>,
        owner_key: Option<String>,
        isolated_runtime_dir: Option<PathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_exit_error: Option<String>,
    },
    Error {
        code: String,
        message: String,
    },
}
