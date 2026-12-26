#[cfg(not(target_arch = "wasm32"))]
pub mod app_update;
#[cfg(not(target_arch = "wasm32"))]
mod checksum;
#[cfg(not(target_arch = "wasm32"))]
pub use checksum::{sha256_file, verify_sha256_file};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod app_updater;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod autostart;
pub mod client;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod concord;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod core_supervisor;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod desktop;
#[cfg(not(target_arch = "wasm32"))]
pub mod diff;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod discovery;
#[cfg(not(target_arch = "wasm32"))]
pub mod external_backend;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod geodb;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod importer;
#[cfg(not(target_arch = "wasm32"))]
pub mod override_pipeline;
#[cfg(not(target_arch = "wasm32"))]
pub mod profile_sync;
#[cfg(not(target_arch = "wasm32"))]
pub mod proxy_chain;
#[cfg(not(target_arch = "wasm32"))]
pub mod retry;
#[cfg(not(target_arch = "wasm32"))]
pub mod rule_content;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod script_engine;
#[cfg(not(target_arch = "wasm32"))]
pub mod storage;
#[cfg(not(target_arch = "wasm32"))]
pub mod streams;
#[cfg(not(target_arch = "wasm32"))]
pub mod subscription;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod sysproxy;
#[cfg(not(target_arch = "wasm32"))]
pub mod telemetry;
#[cfg(not(target_arch = "wasm32"))]
pub mod transport;
#[cfg(target_arch = "wasm32")]
#[path = "web_transport.rs"]
pub mod transport;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod tun_service;

pub use client::MihomoClient;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use core_supervisor::verge_controller_socket_candidates;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use core_supervisor::{
    current_target_os_arch, detect_active_tun_collision, detect_active_verge_controller,
    detect_collisions, install_core_binary, install_core_binary_for_engine,
    managed_controller_endpoint, parse_macos_tun_collision_from_netstat, resolve_core_binary,
    resolve_core_binary_for_engine, resolve_core_binary_with_context,
    resolve_core_binary_with_context_for_engine, rust_target_triple_for_os_arch,
    select_release_asset, select_release_asset_for_engine, verify_and_extract_archive,
    verify_and_extract_archive_for_engine, CollisionKind, CollisionReport, CoreBinarySource,
    CoreReleaseAsset, CoreReleaseManager, CoreSupervisor, ManagedCoreBackend, ManagedCoreConfig,
    ManagedRuntimeHandle, ResolvedCoreBinary,
};
#[cfg(not(target_arch = "wasm32"))]
pub use diff::{
    compute_yaml_diff, DiffPreview, MAX_PREVIEW_HUNKS, MAX_SYNC_DIFF_BYTES, MAX_SYNC_DIFF_LINES,
};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use discovery::{default_discovery_candidates, discover_local_endpoints, probe_endpoint};
#[cfg(not(target_arch = "wasm32"))]
pub use external_backend::{ExternalCoreBackend, StreamPlan};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use geodb::{GeoDbAssetSpec, GeoDbFileStatus, GeoDbManager, GEODB_ASSETS};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use importer::{
    default_clash_verge_dirs, ClashVergeImporter, ImportReport, ImportedCoreSettings,
    SkippedImportItem,
};
#[cfg(not(target_arch = "wasm32"))]
pub use override_pipeline::{
    apply_yaml_merge, ConfigValidator, OverridePipeline, PipelineOutcome, RuntimeInjection,
    YamlSyntaxValidator,
};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use override_pipeline::{ConcordCliValidator, MihomoCliValidator};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use script_engine::{discover_runner_binary, SubprocessScriptEngine};
#[cfg(not(target_arch = "wasm32"))]
pub use storage::ProfileStore;
#[cfg(not(target_arch = "wasm32"))]
pub use streams::{
    batch_logs_stream, filter_rules_indices, throttle_connections_stream, ConnectionsTracker,
    CONNECTIONS_THROTTLE_MS, LOGS_THROTTLE_MS,
};
#[cfg(not(target_arch = "wasm32"))]
pub use subscription::{
    fetch_url, probe_url_via_proxy, FetchRoute, HttpFetchResponse, ProxyProbeOutcome,
    SubscriptionFetchResult, SubscriptionFetcher,
};
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use sysproxy::{
    collect_proxy_env_conflicts, detect_proxy_env_conflicts, format_proxy_env_conflict_summary,
    shell_proxy_export_snippet, CrashSafeSystemProxy, DirtyLockRecord, LinuxDesktopProxyKind,
    NicProxySnapshot, OsSystemProxyDriver, ProxyEnvConflict, ProxyEnvSource, RecoveryOutcome,
    SystemProxyBackup, SystemProxyDriver,
};
#[cfg(not(target_arch = "wasm32"))]
pub use telemetry::{
    current_process_memory, fetch_exit_ip, probe_service_url, trim_process_working_set, ExitIpInfo,
    ProcessMemory, ServiceProbeEntry, ServiceProbeStatus,
};
pub use transport::MihomoTransport;
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub use tun_service::{
    applescript_escape, is_path_on_nosuid_mount, linux_setcap_command, service_install_command,
    service_install_command_for_engine, service_sync_core_command, service_uninstall_command,
    sh_single_quote, trusted_service_bin_dir, trusted_service_core_path, DualTrackTunManager,
    ServiceIpcClient, ServiceStartedSession, TunTrackStatus, LINUX_MIHOMO_CAPS,
};

#[cfg(windows)]
pub(crate) fn hide_console_window(cmd: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn hide_console_window(_cmd: &mut tokio::process::Command) {}
