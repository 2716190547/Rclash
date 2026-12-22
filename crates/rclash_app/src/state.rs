mod managed_core;
mod updates;
pub(crate) use updates::AppUpdate;
mod logs;
mod profiles;
mod proxies;
mod rules;
mod subscriptions;
pub use rules::RuleSnapshot;
mod connections;
mod telemetry;
use futures::{future::Shared, FutureExt, StreamExt};
use gpui::*;
use rclash_backend::core_supervisor::is_port_available;
use rclash_backend::{
    batch_logs_stream, compute_yaml_diff_async, detect_active_tun_collision,
    detect_active_verge_controller, detect_collisions, detect_proxy_env_conflicts,
    discover_local_endpoints, fetch_url, filter_rules_indices, format_proxy_env_conflict_summary,
    managed_controller_endpoint, probe_url_via_proxy, resolve_core_binary_for_engine,
    service_install_command_for_engine, service_uninstall_command, sha256_file,
    shell_proxy_export_snippet, ClashVergeImporter, CollisionKind, CollisionReport,
    ConcordCliValidator, ConnectionsTracker, CoreReleaseManager, CoreSupervisor,
    CrashSafeSystemProxy, DiffPreview, DualTrackTunManager, ExternalCoreBackend, GeoDbFileStatus,
    GeoDbManager, ImportReport, ManagedCoreBackend, ManagedCoreConfig, MihomoCliValidator,
    MihomoClient, OsSystemProxyDriver, OverridePipeline, PipelineOutcome, ProfileStore,
    ProxyProbeOutcome, RecoveryOutcome, ResolvedCoreBinary, RuntimeInjection, ServiceIpcClient,
    StreamPlan, StreamViewMode, SubprocessScriptEngine, SubscriptionFetcher, SystemProxyDriver,
    YamlSyntaxValidator, SEARCH_DEBOUNCE_MS,
};
use rclash_core::buffers::{redact_secrets, LogBuffer, TrafficHistory};
use rclash_core::config::{
    default_sysproxy_bypass, normalize_hex_rgb, write_atomic_secure, AppPaths, CoreChannel,
    CoreEngine, CustomThemePalette, Preferences, ProfileIndex, ProxySortMode, ProxyViewMode,
    SubscriptionProxyMode, SupportedLocale, ThemeMode, TunPrivilegeTrack, CUSTOM_PALETTE_ID,
};
use rclash_core::formatting::format_speed_fixed;
use rclash_core::i18n::I18nStrings;
use rclash_core::models::{
    ConnectionRow, ConnectionSnapshot, ConnectionSortColumn, ConnectionStatusFilter, CoreConfig,
    CoreConfigPatch, CoreEndpoint, DiscoveredEndpoint, EndpointDiscoveryState, EndpointHealth,
    EndpointTransport, LogEntry, LogLevel, MemorySample, OverrideKind, ProfileKind,
    ProxiesSnapshot, ProxyGroup, ProxyProvider, RoutingMode, RuleEntry, RuleProvider,
    SortDirection, TrafficSample,
};
use rclash_core::traits::CoreBackend;
use rclash_core::CoreError;
use rclash_state::{EndpointSession, HostCapabilities};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::tokio_bridge::{AbortOnDropHandle, TokioBridge};
use crate::tray::{TrayController, TraySnapshot};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExitIpInfo {
    pub ip: String,
    pub country_code: String,
    pub org: String,
    pub is_datacenter: Option<bool>,
}

impl ExitIpInfo {
    fn parse(body: &[u8]) -> Option<Self> {
        let data: serde_json::Value = serde_json::from_slice(body).ok()?;
        let field = |key: &str| {
            data.get(key)?
                .as_str()
                .map(str::trim)
                .filter(|v| !v.is_empty())
        };
        if field("status").is_some_and(|status| status != "success") {
            return None;
        }
        let ip = field("query").or_else(|| field("ip"))?;
        ip.parse::<std::net::IpAddr>().ok()?;
        Some(Self {
            ip: ip.to_owned(),
            country_code: field("countryCode")
                .or_else(|| field("country_code"))
                .unwrap_or_default()
                .to_owned(),
            org: field("org")
                .or_else(|| field("organization"))
                .or_else(|| field("isp"))
                .unwrap_or_default()
                .to_owned(),
            is_datacenter: data.get("hosting").and_then(|v| v.as_bool()),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceProbeStatus {
    Idle,
    Probing,
    Ok(u32),
    Failed,
}

#[derive(Debug, Clone)]
pub struct ServiceProbeEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub badge: &'static str,
    pub url: &'static str,
    pub status: ServiceProbeStatus,
    pub generation: u64,
}

impl ServiceProbeEntry {
    pub fn default_probes() -> Vec<Self> {
        vec![
            Self {
                id: "google",
                name: "Google",
                badge: "G",
                url: "https://www.gstatic.com/generate_204",
                status: ServiceProbeStatus::Idle,
                generation: 0,
            },
            Self {
                id: "github",
                name: "GitHub",
                badge: "GH",
                url: "https://github.com",
                status: ServiceProbeStatus::Idle,
                generation: 0,
            },
            Self {
                id: "youtube",
                name: "YouTube",
                badge: "YT",
                url: "https://www.youtube.com/generate_204",
                status: ServiceProbeStatus::Idle,
                generation: 0,
            },
            Self {
                id: "openai",
                name: "OpenAI",
                badge: "AI",
                url: "https://openai.com",
                status: ServiceProbeStatus::Idle,
                generation: 0,
            },
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProfilesTab {
    Managed,
    #[default]
    Endpoints,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorTarget {
    Profile(String),
    GlobalOverride(String),
    ProfileOverride {
        profile_id: String,
        override_id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavPage {
    Home,
    Proxies,
    Profiles,
    Connections,
    Rules,
    Logs,
    Settings,
}

impl NavPage {
    pub const ALL: [NavPage; 7] = [
        NavPage::Home,
        NavPage::Proxies,
        NavPage::Profiles,
        NavPage::Connections,
        NavPage::Rules,
        NavPage::Logs,
        NavPage::Settings,
    ];
}

#[derive(Clone)]
pub struct GlobalAppStore(pub Entity<AppStore>);
impl Global for GlobalAppStore {}

#[derive(Clone, Default)]
pub struct GlobalMainWindow(pub Arc<Mutex<Option<WindowHandle<gpui_component::Root>>>>);
impl Global for GlobalMainWindow {}

#[derive(Clone)]
pub struct GlobalTray(pub Arc<Mutex<TrayController>>);
impl Global for GlobalTray {}

pub enum SubscriptionTask {
    Add(String),
    Refresh(String),
}

pub(crate) struct ProxyNodesUpdated;
impl EventEmitter<ProxyNodesUpdated> for AppStore {}

pub(crate) struct TrafficUpdated;
impl EventEmitter<TrafficUpdated> for AppStore {}

pub struct AppStore {
    pub session: EndpointSession,
    pub discovered_endpoints: Vec<DiscoveredEndpoint>,
    pub core_config: CoreConfig,
    pub traffic_history: TrafficHistory,
    pub latest_traffic: TrafficSample,
    pub latest_memory: MemorySample,
    pub proxies: ProxiesSnapshot,
    selection_error: Option<String>,
    quick_nodes: std::cell::RefCell<Option<(String, Arc<[usize]>)>>,
    proxy_list: std::cell::RefCell<Option<proxies::ProxyList>>,
    pub proxy_providers: Vec<ProxyProvider>,
    pub selected_proxy_group: Option<String>,
    pub testing_groups: HashMap<String, Task<()>>,
    pub streaming_testing_groups: HashSet<String>,
    pub testing_nodes: HashSet<Arc<str>>,
    single_node_tests: HashMap<Arc<str>, Task<()>>,
    pub refreshing_proxy_providers: HashMap<String, Task<()>>,
    pub group_delay_gen: HashMap<String, u64>,
    pub node_delay_gen: HashMap<String, u64>,
    pub preferences: Preferences,
    preference_revision: std::cell::Cell<u64>,
    saved_revision: Arc<Mutex<u64>>,
    pub paths: AppPaths,
    pub nav_page: NavPage,
    // Temporary override while a compact sidebar is on screen.
    pub compact_sidebar_collapsed: Option<bool>,
    pub command_palette_open: bool,
    pub window_open: bool,
    pub tray_available: bool,
    pub last_error: Option<String>,
    active_streams: Vec<telemetry::ActiveStream>,
    snapshot_refresh: Option<telemetry::SnapshotRefresh>,
    pub current_stream_plan: StreamPlan,
    // Stage 3: Connections, Rules, Logs
    pub connections_tracker: ConnectionsTracker,
    pub connections_rows: Vec<Arc<ConnectionRow>>,
    pub connections_status_filter: ConnectionStatusFilter,
    pub connections_search: String,
    pub connections_sort: Vec<(ConnectionSortColumn, SortDirection)>,
    pub selected_connection_id: Option<String>,
    connection_query: Option<Task<()>>,
    connection_revision: u64,
    pub rules: Arc<RuleSnapshot>,
    /// None means the virtual list can address the original rules directly.
    pub filtered_rule_indices: Option<Arc<Vec<usize>>>,
    pub rules_search: String,
    pub rule_providers: Vec<RuleProvider>,
    pub refreshing_rule_providers: HashMap<String, Task<()>>,
    rules_refresh: Option<telemetry::SnapshotRefresh>,
    pub rules_providers_expanded: bool,
    rules_query: Option<Task<()>>,
    pub log_buffer: LogBuffer,
    pub log_level: LogLevel,
    pub log_search: String,
    paused_logs: Option<logs::LogRows>,
    log_view: std::cell::OnceCell<logs::LogRows>,
    pub logs_copied_feedback: bool,
    // Stage 4: Managed Profiles, Overrides, Pipeline, Importer
    pub profile_index: ProfileIndex,
    pub selected_profile_id: Option<String>,
    pub editing_target: Option<EditorTarget>,
    pub editing_language: &'static str,
    pub editing_content: String,
    pub editing_revision: u64,
    pub profiles_tab: ProfilesTab,
    pub show_diff_preview: bool,
    pub last_pipeline_outcome: Option<PipelineOutcome>,
    pub last_diff_preview: Option<DiffPreview>,
    pub diff_revision: u64,
    pub import_sources: Vec<(&'static str, std::path::PathBuf)>,
    pub importing_profiles: bool,
    pub last_import_report: Option<ImportReport>,
    // Stage 5 & 6: Managed Core, GeoDB, Subscriptions, System Proxy & Dual-Track TUN
    pub sysproxy_enabled: bool,
    pub sysproxy_recovery_notice: Option<String>,
    pub sysproxy_shell_export_hint: Option<String>,
    last_proxy_env_check_key: Option<(u16, bool)>,
    last_logged_proxy_env_warning: Option<String>,
    pub tun_enabled: bool,
    pub tun_track: TunPrivilegeTrack,
    pub service_installed: bool,
    pub service_running: bool,
    pub collision_report: Option<CollisionReport>,
    collision_recheck_running: bool,
    collision_recheck_generation: u64,
    pub geodb_statuses: Vec<GeoDbFileStatus>,
    pub subscription_task: Option<SubscriptionTask>,
    pub geodb_busy: bool,
    pub managed_core_status: Option<String>,
    pub managed_stopping: bool,
    pub managed_backend: Option<Arc<ManagedCoreBackend>>,
    pub managed_exit_watcher: Option<AbortOnDropHandle>,
    managed_collision_probe: bool,
    managed_start_generation: u64,
    pub(crate) app_update: AppUpdate,
    pub(crate) settings_scroll_to_about: bool,
    resuming_update: bool,
    pub core_download_busy: bool,
    pub core_download_status: Option<String>,
    pub sysproxy_busy: bool,
    pending_proxy_operation: Option<Shared<Task<Result<(), String>>>>,
    pub tun_busy: bool,
    pub service_busy: bool,
    pub tun_guidance: Option<String>,
    pub tun_service_socket_override: Option<std::path::PathBuf>,
    #[doc(hidden)]
    pub disable_exit_watcher: bool,
    // Home Dashboard (Image 2) telemetry & state
    pub peak_up_bps: u64,
    pub peak_down_bps: u64,
    pub connected_since: Option<Instant>,
    pub lan_ip: Option<String>,
    pub lan_ip_copied: bool,
    pub app_memory_bytes: u64,
    pub exit_ip: Option<ExitIpInfo>,
    pub exit_ip_loading: bool,
    pub exit_ip_failed: bool,
    pub exit_ip_revision: u64,
    exit_ip_generation: u64,
    exit_ip_stale: bool,
    exit_ip_debounce: Option<Task<()>>,
    exit_ip_task: Option<AbortOnDropHandle>,
    pub service_probes: Vec<ServiceProbeEntry>,
    window_epoch: u64,
    config_lock: Arc<tokio::sync::Mutex<()>>,
    reload_running: bool,
    reload_pending: bool,
    pending_core_settings: Option<(CoreChannel, Option<std::path::PathBuf>)>,
}

impl AppStore {
    pub fn new(preferences: Preferences, paths: AppPaths) -> Self {
        let log_level = preferences.managed_log_level;
        let initial_routing_mode = preferences.routing_mode;
        let selected_proxy_group = preferences.selected_proxy_group.clone();
        let profile_index = ProfileIndex::load_or_default(&paths.profiles_file());
        let selected_profile_id = profile_index
            .active_profile_or_first()
            .map(|profile| profile.id.clone());
        let geodb_statuses = GeoDbManager::new(paths.clone()).statuses();
        let mut core_config = CoreConfig::default();
        core_config.mode = initial_routing_mode;
        Self {
            session: EndpointSession::default(),
            discovered_endpoints: Vec::new(),
            core_config,
            traffic_history: TrafficHistory::default(),
            latest_traffic: TrafficSample::default(),
            latest_memory: MemorySample::default(),
            proxies: ProxiesSnapshot::default(),
            selection_error: None,
            quick_nodes: Default::default(),
            proxy_list: Default::default(),
            proxy_providers: Vec::new(),
            selected_proxy_group,
            testing_groups: HashMap::new(),
            streaming_testing_groups: HashSet::new(),
            testing_nodes: HashSet::new(),
            single_node_tests: HashMap::new(),
            refreshing_proxy_providers: HashMap::new(),
            group_delay_gen: HashMap::new(),
            node_delay_gen: HashMap::new(),
            preferences,
            preference_revision: Default::default(),
            saved_revision: Default::default(),
            paths,
            nav_page: NavPage::Home,
            compact_sidebar_collapsed: None,
            command_palette_open: false,
            window_open: false,
            tray_available: true,
            last_error: None,
            active_streams: Vec::new(),
            snapshot_refresh: None,
            current_stream_plan: StreamPlan::default(),
            connections_tracker: ConnectionsTracker::new(),
            connections_rows: Vec::new(),
            connections_status_filter: ConnectionStatusFilter::Active,
            connections_search: String::new(),
            connections_sort: Vec::new(),
            selected_connection_id: None,
            connection_query: None,
            connection_revision: 0,
            rules: Arc::default(),
            filtered_rule_indices: None,
            rules_search: String::new(),
            rule_providers: Vec::new(),
            refreshing_rule_providers: HashMap::new(),
            rules_refresh: None,
            rules_providers_expanded: true,
            rules_query: None,
            log_buffer: LogBuffer::default(),
            log_level,
            log_search: String::new(),
            paused_logs: None,
            log_view: Default::default(),
            logs_copied_feedback: false,
            profile_index,
            selected_profile_id,
            editing_target: None,
            editing_language: "yaml",
            editing_content: String::new(),
            editing_revision: 0,
            profiles_tab: ProfilesTab::Managed,
            show_diff_preview: false,
            last_pipeline_outcome: None,
            last_diff_preview: None,
            diff_revision: 0,
            import_sources: [
                ("Clash Verge", ClashVergeImporter::detect_source_dir()),
                ("FlClash", rclash_backend::importer::detect_flclash_dir()),
            ]
            .into_iter()
            .filter_map(|(name, dir)| dir.map(|path| (name, path)))
            .collect(),
            importing_profiles: false,
            last_import_report: None,
            sysproxy_enabled: false,
            sysproxy_recovery_notice: None,
            sysproxy_shell_export_hint: None,
            last_proxy_env_check_key: None,
            last_logged_proxy_env_warning: None,
            tun_enabled: false,
            tun_track: TunPrivilegeTrack::Fallback,
            service_installed: false,
            service_running: false,
            collision_report: None,
            collision_recheck_running: false,
            collision_recheck_generation: 0,
            geodb_statuses,
            subscription_task: None,
            geodb_busy: false,
            managed_core_status: None,
            managed_stopping: false,
            managed_backend: None,
            managed_exit_watcher: None,
            managed_collision_probe: false,
            managed_start_generation: 0,
            app_update: AppUpdate::Idle,
            settings_scroll_to_about: false,
            resuming_update: false,
            core_download_busy: false,
            core_download_status: None,
            sysproxy_busy: false,
            pending_proxy_operation: None,
            tun_busy: false,
            service_busy: false,
            tun_guidance: None,
            tun_service_socket_override: None,
            disable_exit_watcher: false,
            peak_up_bps: 0,
            peak_down_bps: 0,
            connected_since: None,
            lan_ip: crate::platform::detect_lan_ip(),
            lan_ip_copied: false,
            app_memory_bytes: crate::platform::current_process_rss_bytes(),
            exit_ip: None,
            exit_ip_loading: false,
            exit_ip_failed: false,
            exit_ip_revision: 0,
            exit_ip_generation: 0,
            exit_ip_stale: false,
            exit_ip_debounce: None,
            exit_ip_task: None,
            service_probes: ServiceProbeEntry::default_probes(),
            window_epoch: 0,
            config_lock: Arc::default(),
            reload_running: false,
            reload_pending: false,
            pending_core_settings: None,
        }
    }

    pub fn new_with_backend(
        preferences: Preferences,
        paths: AppPaths,
        backend: Arc<dyn CoreBackend>,
    ) -> Self {
        let mut store = Self::new(preferences, paths);
        store.session.connect(backend, HostCapabilities::DESKTOP);
        store.session.health = EndpointHealth::Connected;
        store.connected_since = Some(Instant::now());
        store
    }

    pub fn stream_view_mode(&self) -> StreamViewMode {
        if !self.window_open {
            StreamViewMode::WindowClosed {
                keep_traffic_for_menubar: cfg!(target_os = "macos")
                    && self.preferences.macos_menubar_speed,
            }
        } else {
            match self.nav_page {
                NavPage::Home => StreamViewMode::HomeActive,
                NavPage::Proxies => StreamViewMode::ProxiesActive,
                NavPage::Connections => StreamViewMode::ConnectionsActive,
                NavPage::Logs => StreamViewMode::LogsActive,
                _ => StreamViewMode::OtherActive,
            }
        }
    }

    pub fn effective_tun_enabled(&self) -> bool {
        // A remote controller's TUN flag says nothing about the local device.
        self.tun_enabled
    }

    pub fn tray_snapshot(&self) -> TraySnapshot {
        let selector_groups = self
            .proxies
            .groups
            .iter()
            .filter(|g| !g.hidden && g.is_selector() && g.name != "GLOBAL")
            .take(8)
            .map(|g| {
                (
                    g.name.clone(),
                    g.now.clone(),
                    g.all.iter().take(40).cloned().collect(),
                )
            })
            .collect();
        let connected = matches!(self.session.health, EndpointHealth::Connected);
        let active_outbound = if connected {
            self.active_outbound().map(|resolved| {
                let group = resolved.chain()[0];
                if resolved.chain().len() == 1 {
                    group.to_owned()
                } else {
                    format!("{group} → {}", resolved.leaf())
                }
            })
        } else {
            None
        };
        let mixed_port = if self.core_config.mixed_port > 0 {
            self.core_config.mixed_port
        } else if self.session.capabilities.is_managed {
            self.preferences.managed_mixed_port
        } else {
            0
        };
        TraySnapshot {
            routing_mode: self.core_config.mode,
            capabilities: self.session.capabilities,
            connected,
            is_reconnecting: matches!(self.session.health, EndpointHealth::Reconnecting),
            sysproxy_enabled: self.sysproxy_enabled,
            tun_enabled: self.effective_tun_enabled(),
            mixed_port,
            active_outbound,
            selector_groups,
            locale: self.preferences.effective_locale(),
            menubar_speed_enabled: self.preferences.macos_menubar_speed,
        }
    }

    pub fn app_menu_snapshot(&self) -> crate::app_menu::AppMenuSnapshot {
        crate::app_menu::AppMenuSnapshot {
            locale: self.preferences.effective_locale(),
            connected: matches!(self.session.health, EndpointHealth::Connected),
            is_managed: self.session.capabilities.is_managed,
            can_change_mode: self.session.can_change_mode(),
            routing_mode: self.core_config.mode,
            can_control_sysproxy: self.session.capabilities.can_control_sysproxy,
            sysproxy_enabled: self.sysproxy_enabled,
            can_control_tun: self.session.capabilities.can_control_tun,
            tun_enabled: self.effective_tun_enabled(),
        }
    }

    pub fn notify_tray(&self, cx: &App) {
        crate::app_menu::sync_app_menus_if_changed(self.app_menu_snapshot(), cx);
        if let Some(tray) = cx.try_global::<GlobalTray>() {
            if let Ok(mut guard) = tray.0.lock() {
                guard.update_menu_if_changed(self.tray_snapshot());
            }
        }
        self.notify_speed(cx);
    }

    fn notify_speed(&self, cx: &App) {
        if let Some(tray) = cx.try_global::<GlobalTray>() {
            if let Ok(mut guard) = tray.0.lock() {
                if cfg!(target_os = "macos") && self.preferences.macos_menubar_speed {
                    guard.update_speed_title(Some(format_speed_fixed(
                        self.latest_traffic.up,
                        self.latest_traffic.down,
                    )));
                } else {
                    guard.update_speed_title(None);
                }
            }
        }
    }

    // Serialize writes with synchronous saves (including quit). A delayed worker
    // must never overwrite a newer snapshot that reached disk first.
    fn preference_write(&self) -> impl FnOnce() + Send + 'static {
        let revision = self.preference_revision.get() + 1;
        self.preference_revision.set(revision);
        let saved = self.saved_revision.clone();
        let prefs = self.preferences.clone();
        let path = self.paths.preferences_file();
        move || {
            let mut latest = saved.lock().unwrap_or_else(|err| err.into_inner());
            if revision > *latest {
                *latest = revision;
                if let Err(err) = prefs.save_atomic(&path) {
                    eprintln!("Failed to save preferences: {err}");
                }
            }
        }
    }

    pub fn save_preferences(&self) {
        let write = self.preference_write();
        write();
    }

    /// Releases transient UI-only buffers (connections, rules, logs, diff previews) when the window closes.
    pub fn trim_caches_for_lightweight_mode(&mut self) {
        self.connection_query = None;
        // Search inputs and sort indicators belong to the destroyed window.
        self.connections_search = String::new();
        self.connections_sort = Vec::new();
        self.log_search = String::new();
        self.logs_copied_feedback = false;
        self.rules_search = String::new();
        self.rules_query = None;
        self.rules_refresh = None;
        self.refreshing_rule_providers.clear();
        self.last_diff_preview = None;
        self.last_pipeline_outcome = None;

        self.quick_nodes.get_mut().take();
        self.proxy_list.get_mut().take();
        self.node_delay_gen = HashMap::new();
        self.group_delay_gen = HashMap::new();
        self.testing_nodes.shrink_to_fit();
        self.connections_tracker = self.connections_tracker.totals_only();
        self.connections_rows = Vec::new();
        self.selected_connection_id = None;

        self.rule_providers = Vec::new();
        self.rules = Arc::default();
        self.filtered_rule_indices = None;

        self.log_view.take();
        self.paused_logs = None;
        self.log_buffer.clear_and_shrink();
        self.last_proxy_env_check_key = None;
        self.last_logged_proxy_env_warning = None;

        if self.editing_target.is_none() {
            self.editing_content.clear();
            self.editing_content.shrink_to_fit();
        }
    }

    pub fn set_window_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.window_open == open {
            return;
        }
        self.window_open = open;
        self.window_epoch = self.window_epoch.wrapping_add(1);
        if !open {
            self.command_palette_open = false;
            self.sync_streams(cx);
            self.trim_caches_for_lightweight_mode();
        } else {
            self.sync_streams(cx);
            self.app_memory_bytes = crate::platform::current_process_rss_bytes();
            if self.session.backend.is_some()
                && matches!(self.session.health, EndpointHealth::Connected)
            {
                self.refresh_all_snapshot(cx);
                if self.exit_ip_stale {
                    self.exit_ip_stale = false;
                    self.refresh_exit_ip_inner(true, cx);
                }
                if self.nav_page == NavPage::Rules && self.rules.is_empty() {
                    self.refresh_rules_and_providers(cx);
                }
            }
        }
        cx.notify();
    }

    pub fn set_nav_page(&mut self, page: NavPage, cx: &mut Context<Self>) {
        if self.nav_page == page {
            return;
        }
        self.nav_page = page;
        if page != NavPage::Proxies {
            self.proxy_list.get_mut().take();
        }
        if page == NavPage::Connections {
            self.recompute_connection_rows(cx);
        } else {
            self.connection_query = None;
            self.connections_rows = Vec::new();
        }
        self.sync_streams(cx);
        if page == NavPage::Rules && self.rules.is_empty() {
            self.refresh_rules_and_providers(cx);
        }
        cx.notify();
    }

    pub fn sidebar_collapsed(&self) -> bool {
        self.compact_sidebar_collapsed
            .unwrap_or(self.preferences.sidebar_collapsed)
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.set_sidebar_collapsed(!self.sidebar_collapsed(), cx);
    }

    pub fn set_sidebar_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        if self.sidebar_collapsed() == collapsed {
            return;
        }
        if let Some(temporary) = &mut self.compact_sidebar_collapsed {
            *temporary = collapsed;
        } else {
            self.preferences.sidebar_collapsed = collapsed;
            self.save_preferences();
        }
        cx.notify();
    }

    pub fn set_sidebar_width(&mut self, width: f32, cx: &mut Context<Self>) {
        let clamped = width.clamp(
            crate::tokens::SIDEBAR_MIN_EXPANDED_W,
            crate::tokens::SIDEBAR_MAX_W,
        );
        if (self.preferences.sidebar_width - clamped).abs() > 0.5 {
            self.preferences.sidebar_width = clamped;
            self.save_preferences();
            cx.notify();
        }
    }

    pub fn toggle_rules_providers_expanded(&mut self, cx: &mut Context<Self>) {
        self.rules_providers_expanded = !self.rules_providers_expanded;
        cx.notify();
    }

    pub fn set_command_palette_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.command_palette_open != open {
            self.command_palette_open = open;
            cx.notify();
        }
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode, cx: &mut Context<Self>) {
        self.preferences.theme_mode = mode;
        self.save_preferences();
        cx.notify();
    }

    pub fn set_palette(&mut self, palette: String, cx: &mut Context<Self>) {
        self.preferences.palette = palette;
        self.save_preferences();
        cx.notify();
    }

    pub fn set_ui_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.preferences.ui_zoom = zoom.clamp(0.8, 1.5);
        self.save_preferences();
        cx.notify();
    }

    pub fn set_reduce_motion(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.preferences.reduce_motion = enabled;
        self.save_preferences();
        cx.notify();
    }

    pub fn set_locale(&mut self, locale: SupportedLocale, cx: &mut Context<Self>) {
        self.preferences.locale = Some(locale);
        self.save_preferences();
        self.notify_tray(cx);
        cx.notify();
    }

    pub fn set_macos_menubar_speed(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.preferences.macos_menubar_speed = enabled;
        self.save_preferences();
        self.sync_streams(cx);
        self.notify_tray(cx);
        cx.notify();
    }

    pub fn set_macos_hide_dock_when_closed(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.preferences.macos_hide_dock_when_closed = enabled;
        self.save_preferences();
        cx.notify();
    }

    pub fn set_launch_at_login(&mut self, enabled: bool, cx: &mut Context<Self>) {
        match crate::platform::set_launch_at_login(enabled) {
            Ok(()) => {
                self.preferences.launch_at_login = enabled;
                self.last_error = None;
                self.save_preferences();
            }
            Err(err) => {
                self.last_error = Some(err);
            }
        }
        cx.notify();
    }

    pub fn set_silent_start(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.preferences.silent_start = enabled;
        self.save_preferences();
        cx.notify();
    }

    pub fn discover_and_connect(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let epoch = self.session.epoch;
        let saved_endpoints = self.preferences.endpoints.clone();
        let preferred_id = self.preferences.active_endpoint_id.clone();
        let task = bridge.spawn(async move { discover_local_endpoints(&saved_endpoints).await });

        cx.spawn(async move |this, cx| {
            if let Ok(discovered) = task.await {
                let _ = this.update(cx, |store, cx| {
                    if store.session.epoch != epoch
                        || store.managed_core_status.as_deref() == Some("Starting...")
                    {
                        return;
                    }
                    store.discovered_endpoints = discovered;
                    let chosen = preferred_id
                        .as_deref()
                        .and_then(|id| {
                            store
                                .discovered_endpoints
                                .iter()
                                .find(|d| {
                                    d.endpoint.id == id
                                        && matches!(d.state, EndpointDiscoveryState::Ready { .. })
                                })
                                .map(|d| d.endpoint.clone())
                        })
                        .or_else(|| {
                            store
                                .discovered_endpoints
                                .iter()
                                .find(|d| matches!(d.state, EndpointDiscoveryState::Ready { .. }))
                                .map(|d| d.endpoint.clone())
                        });

                    if let Some(ep) = chosen {
                        store.connect_endpoint(ep, cx);
                    } else if let Some(auth_ep) = store
                        .discovered_endpoints
                        .iter()
                        .find(|d| matches!(d.state, EndpointDiscoveryState::RequiresSecret))
                        .map(|d| d.endpoint.clone())
                    {
                        store.session.active_endpoint = Some(auth_ep);
                        store.session.health = EndpointHealth::RequiresSecret;
                        cx.notify();
                    } else {
                        store.session.health = EndpointHealth::Disconnected;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn reset_runtime_telemetry(&mut self) {
        self.cancel_telemetry_tasks();
        self.rules_query = None;
        self.reload_running = false;
        self.reload_pending = false;
        self.core_config = CoreConfig {
            mode: self.preferences.routing_mode,
            ..Default::default()
        };
        self.tun_enabled = self
            .managed_backend
            .as_ref()
            .is_some_and(|m| m.is_service_elevated());
        self.traffic_history.clear();
        self.latest_traffic = TrafficSample::default();
        self.latest_memory = MemorySample::default();
        self.peak_up_bps = 0;
        self.peak_down_bps = 0;
        self.connected_since = None;
        self.exit_ip = None;
        self.exit_ip_loading = false;
        self.exit_ip_failed = false;
        self.exit_ip_generation = self.exit_ip_generation.wrapping_add(1);
        self.exit_ip_stale = false;
        self.exit_ip_debounce = None;
        self.exit_ip_task = None;
        self.connection_query = None;
        self.connections_tracker = ConnectionsTracker::new();
        self.connections_rows = Vec::new();
        self.selected_connection_id = None;
        self.replace_proxies(ProxiesSnapshot::default());
        self.proxy_providers.clear();
        self.selected_proxy_group = self.preferences.selected_proxy_group.clone();
        self.rules = Arc::default();
        self.filtered_rule_indices = None;
        self.rule_providers.clear();
        for probe in &mut self.service_probes {
            probe.status = ServiceProbeStatus::Idle;
        }
    }

    pub fn connect_endpoint(&mut self, endpoint: CoreEndpoint, cx: &mut Context<Self>) {
        if self.tun_busy || self.sysproxy_busy {
            self.last_error = Some(
                "Wait for the local proxy change to finish before switching endpoints.".into(),
            );
            cx.notify();
            return;
        }
        if (self.managed_core_status.as_deref() == Some("Starting...")
            && !self.managed_collision_probe)
            || self.managed_stopping
        {
            self.last_error = Some(if self.managed_stopping {
                "Wait for the managed core to finish stopping before connecting another endpoint."
                    .into()
            } else {
                "Wait for the managed core start to finish before connecting another endpoint."
                    .into()
            });
            cx.notify();
            return;
        }
        match ExternalCoreBackend::new(endpoint.clone()) {
            Ok(backend) => {
                self.collision_recheck_generation =
                    self.collision_recheck_generation.wrapping_add(1);
                self.collision_recheck_running = false;
                self.collision_report = None;
                if self.managed_core_status.as_deref() == Some("Starting...")
                    && self.managed_collision_probe
                {
                    self.managed_collision_probe = false;
                    self.managed_core_status = None;
                }
                self.reset_runtime_telemetry();
                self.session
                    .connect(Arc::new(backend), HostCapabilities::DESKTOP);
                self.last_error = None;
                self.preferences.active_endpoint_id = Some(endpoint.id.clone());
                if !self
                    .preferences
                    .endpoints
                    .iter()
                    .any(|e| e.id == endpoint.id)
                    && !endpoint.is_auto_discovered
                {
                    self.preferences.endpoints.push(endpoint);
                }
                self.save_preferences();
                self.refresh_all_snapshot(cx);
                self.sync_streams(cx);
                self.notify_tray(cx);
                cx.notify();
            }
            Err(err) => {
                if self.session.backend.is_none() {
                    self.session.health = EndpointHealth::Error(err.to_string());
                }
                self.last_error = Some(err.to_string());
                cx.notify();
            }
        }
    }

    pub fn add_or_update_custom_endpoint(
        &mut self,
        endpoint: CoreEndpoint,
        cx: &mut Context<Self>,
    ) {
        if let Some(existing) = self
            .preferences
            .endpoints
            .iter_mut()
            .find(|e| e.id == endpoint.id)
        {
            *existing = endpoint.clone();
        } else {
            self.preferences.endpoints.push(endpoint.clone());
        }
        self.save_preferences();
        self.connect_endpoint(endpoint, cx);
    }

    pub fn set_routing_mode(&mut self, mode: RoutingMode, cx: &mut Context<Self>) {
        let Some(backend) = self.session.backend.clone() else {
            // Offline, this is the startup preference for the next managed core.
            if self.session.active_endpoint.is_none() {
                self.preferences.routing_mode = mode;
                self.core_config.mode = mode;
                self.save_preferences();
                self.notify_tray(cx);
                cx.notify();
            }
            return;
        };
        if let Some(request) = self.session.begin_mode(mode) {
            self.send_mode(backend, request, cx);
        }
        cx.notify();
    }

    fn send_mode(
        &self,
        backend: Arc<dyn CoreBackend>,
        request: rclash_state::ModeRequest,
        cx: &mut Context<Self>,
    ) {
        let bridge = cx.try_global::<TokioBridge>().cloned();
        cx.spawn(async move |this, cx| {
            let source = backend.clone();
            let execute = async move { request.execute(source.as_ref()).await };
            let result = match bridge {
                Some(bridge) => bridge
                    .spawn(execute)
                    .await
                    .unwrap_or_else(|e| Err(CoreError::Transport(e.to_string()))),
                None => execute.await,
            };
            let _ = this.update(cx, |store, cx| {
                let Some(update) = store.session.finish_mode(
                    request,
                    result,
                    &mut store.core_config,
                    &mut store.preferences,
                ) else {
                    return;
                };
                if update.save {
                    store.save_preferences();
                }
                if let Some(error) = update.error {
                    store.last_error = Some(error);
                }
                if update.refresh_exit {
                    store.schedule_exit_ip_refresh_after_route_change(cx);
                }
                if let Some(next) = update.next {
                    store.send_mode(backend, next, cx);
                }
                store.notify_tray(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn proxy_port(&self) -> u16 {
        if self.core_config.mixed_port > 0 {
            self.core_config.mixed_port
        } else {
            self.preferences.managed_mixed_port
        }
    }

    fn local_proxy_addr(&self) -> Option<String> {
        let is_local = self.session.capabilities.is_managed
            || self
                .session
                .active_endpoint
                .as_ref()
                .is_some_and(|ep| !ep.transport.is_remote());
        if !is_local {
            return None;
        }
        let port = if self.core_config.mixed_port > 0 {
            self.core_config.mixed_port
        } else if self.session.capabilities.is_managed {
            self.preferences.managed_mixed_port
        } else {
            0
        };
        if port > 0 {
            Some(format!("127.0.0.1:{port}"))
        } else {
            None
        }
    }

    pub fn set_delay_test_config(&mut self, url: String, timeout_ms: u32, cx: &mut Context<Self>) {
        if !url.trim().is_empty() {
            self.preferences.delay_test_url = url.trim().to_string();
        }
        self.preferences.delay_test_timeout_ms = timeout_ms.clamp(500, 30_000);
        self.save_preferences();
        cx.notify();
    }

    pub fn set_custom_theme_field(
        &mut self,
        is_dark: bool,
        field: &str,
        hex: &str,
        cx: &mut Context<Self>,
    ) {
        let normalized = if hex.trim().is_empty() {
            None
        } else {
            normalize_hex_rgb(hex)
        };
        let target = if is_dark {
            &mut self.preferences.custom_theme.dark
        } else {
            &mut self.preferences.custom_theme.light
        };
        match field {
            "bg" => target.bg = normalized,
            "surface" => target.surface = normalized,
            "border" => target.border = normalized,
            "text_primary" => target.text_primary = normalized,
            "text_muted" => target.text_muted = normalized,
            "accent" => target.accent = normalized,
            _ => return,
        }
        self.preferences.palette = CUSTOM_PALETTE_ID.to_string();
        self.save_preferences();
        cx.notify();
    }

    pub fn reset_custom_theme(&mut self, is_dark: bool, cx: &mut Context<Self>) {
        if is_dark {
            self.preferences.custom_theme.dark = CustomThemePalette::default();
        } else {
            self.preferences.custom_theme.light = CustomThemePalette::default();
        }
        self.save_preferences();
        cx.notify();
    }

    pub fn remove_custom_endpoint(&mut self, id: &str, cx: &mut Context<Self>) {
        self.preferences.endpoints.retain(|e| e.id != id);
        if self.preferences.active_endpoint_id.as_deref() == Some(id) {
            self.preferences.active_endpoint_id = None;
        }
        self.save_preferences();
        cx.notify();
    }

    pub fn clear_error(&mut self, cx: &mut Context<Self>) {
        if self.last_error.is_some() {
            self.last_error = None;
            cx.notify();
        }
    }

    pub fn dismiss_sysproxy_recovery_notice(&mut self, cx: &mut Context<Self>) {
        if self.sysproxy_recovery_notice.take().is_some() {
            cx.notify();
        }
    }

    pub fn run_startup_crash_recovery(&mut self, cx: &mut Context<Self>) {
        let proxy = CrashSafeSystemProxy::new(self.paths.clone(), Arc::new(OsSystemProxyDriver));
        if proxy.driver().needs_shell_export_fallback() {
            let port = self.preferences.managed_mixed_port;
            self.sysproxy_shell_export_hint = Some(shell_proxy_export_snippet(
                "127.0.0.1",
                port,
                &self.preferences.sysproxy_bypass,
            ));
        }
        match proxy.recover_if_dirty() {
            Ok(RecoveryOutcome::RestoredFromCrash {
                interfaces_restored,
            }) => {
                self.sysproxy_enabled = false;
                if !self.preferences.managed_mode_enabled {
                    self.preferences.sysproxy_enabled = false;
                    self.save_preferences();
                }
                self.sysproxy_recovery_notice = Some(format!(
                    "System Proxy restored on {interfaces_restored} interface(s) after previous unclean exit."
                ));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(4)).await;
                    let _ = this.update(cx, |store, cx| {
                        if store.sysproxy_recovery_notice.take().is_some() {
                            cx.notify();
                        }
                    });
                })
                .detach();
                cx.notify();
            }
            Ok(RecoveryOutcome::Clean) => {}
            Err(err) => {
                self.last_error = Some(err.to_string());
                cx.notify();
            }
        }
    }

    pub fn toggle_allow_lan(&mut self, cx: &mut Context<Self>) {
        if !self.session.capabilities.allow_runtime_config_patch {
            return;
        }
        let next = !self.core_config.allow_lan;
        self.core_config.allow_lan = next;
        if self.session.capabilities.is_managed {
            self.preferences.managed_allow_lan = next;
            self.save_preferences();
        }
        cx.notify();

        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        bridge.spawn(async move {
            let _ = backend
                .patch_configs(CoreConfigPatch {
                    allow_lan: Some(next),
                    ..Default::default()
                })
                .await;
        });
    }

    pub fn copy_lan_ip(&mut self, cx: &mut Context<Self>) {
        let Some(ip) = self.lan_ip.clone() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(ip));
        self.lan_ip_copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |store, cx| {
                store.lan_ip_copied = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_exit_ip(&mut self, cx: &mut Context<Self>) {
        self.refresh_exit_ip_inner(false, cx);
    }

    pub(super) fn schedule_exit_ip_refresh_after_route_change(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.session.health, EndpointHealth::Connected) {
            return;
        }
        if !self.window_open {
            self.exit_ip_stale = true;
            return;
        }
        self.exit_ip_debounce = None;
        self.exit_ip_task = None;
        self.exit_ip_generation = self.exit_ip_generation.wrapping_add(1);
        self.exit_ip_loading = true;
        self.exit_ip_failed = false;
        self.exit_ip_stale = false;
        let epoch = self.session.epoch;
        let gen = self.exit_ip_generation;
        cx.notify();

        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            let _ = this.update(cx, |store, cx| {
                if store.session.epoch != epoch || store.exit_ip_generation != gen {
                    return;
                }
                store.exit_ip_debounce = None;
                store.refresh_exit_ip_inner(true, cx);
            });
        });
        self.exit_ip_debounce = Some(task);
    }

    pub(super) fn refresh_exit_ip_inner(&mut self, force: bool, cx: &mut Context<Self>) {
        if !matches!(self.session.health, EndpointHealth::Connected) {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        if !force && self.exit_ip_loading {
            return;
        }
        self.exit_ip_debounce = None;
        self.exit_ip_task = None;
        self.exit_ip_generation = self.exit_ip_generation.wrapping_add(1);
        self.exit_ip_loading = true;
        self.exit_ip_stale = false;
        let epoch = self.session.epoch;
        let gen = self.exit_ip_generation;
        cx.notify();

        let proxy_addr = self.local_proxy_addr();
        let proxy_mode = if proxy_addr.is_some() {
            SubscriptionProxyMode::ViaProxy
        } else {
            SubscriptionProxyMode::Direct
        };

        let (tx, rx) = async_channel::bounded(1);
        let handle = bridge.spawn_cancellable(async move {
            // Give the fallback its own deadline even if the primary stalls during startup.
            for url in [
                "http://ip-api.com/json/?fields=status,countryCode,isp,org,hosting,query",
                "https://api.ip.sb/geoip",
            ] {
                let request = fetch_url(url, "Rclash/1.0", proxy_mode, proxy_addr.as_deref());
                let Ok(Ok(resp)) = tokio::time::timeout(Duration::from_secs(4), request).await
                else {
                    continue;
                };
                if resp.status == 200 {
                    if let Some(info) = ExitIpInfo::parse(&resp.body) {
                        let _ = tx.send(Some(info)).await;
                        return;
                    }
                }
            }
            let _ = tx.send(None).await;
        });
        self.exit_ip_task = Some(handle);

        cx.spawn(async move |this, cx| {
            if let Ok(info) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.session.epoch != epoch || store.exit_ip_generation != gen {
                        return;
                    }
                    store.exit_ip_task = None;
                    store.exit_ip_loading = false;
                    store.exit_ip_failed = info.is_none();
                    if store.exit_ip != info || info.is_some() {
                        store.exit_ip_revision = store.exit_ip_revision.wrapping_add(1);
                    }
                    store.exit_ip = info;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn probe_service_statuses(&mut self, cx: &mut Context<Self>) {
        self.probe_service_targets(None, cx);
    }

    pub fn probe_single_service(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.probe_service_targets(Some(id), cx);
    }

    fn probe_service_targets(&mut self, only_id: Option<&'static str>, cx: &mut Context<Self>) {
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };

        let mut targets: Vec<(&'static str, &'static str)> = Vec::new();
        for p in &mut self.service_probes {
            let matches = only_id.is_none_or(|id| p.id == id);
            if matches && p.status != ServiceProbeStatus::Probing {
                p.status = ServiceProbeStatus::Probing;
                targets.push((p.id, p.url));
            }
        }
        if targets.is_empty() {
            return;
        }
        cx.notify();

        let local_proxy = self.local_proxy_addr();
        let target_node = self
            .active_outbound()
            .map_or("DIRECT", |resolved| resolved.leaf());
        let timeout_ms = self.preferences.delay_test_timeout_ms.clamp(1000, 8000);
        let epoch = self.session.epoch;

        let (tx, rx) = async_channel::unbounded::<(&'static str, ServiceProbeStatus)>();
        for (id, url) in targets {
            let tx_c = tx.clone();
            let backend_c = backend.clone();
            let local_proxy_c = local_proxy.clone();
            let target_node_c = target_node.to_owned();
            bridge.spawn(async move {
                let status = if let Some(proxy_addr) = local_proxy_c.as_deref() {
                    match probe_url_via_proxy(url, proxy_addr, timeout_ms).await {
                        ProxyProbeOutcome::Ok(ms) => ServiceProbeStatus::Ok(ms),
                        ProxyProbeOutcome::Failed => ServiceProbeStatus::Failed,
                        ProxyProbeOutcome::ProxyUnreachable => {
                            match backend_c
                                .test_proxy_delay(target_node_c, url.to_string(), timeout_ms)
                                .await
                            {
                                Ok(ms) if ms > 0 => ServiceProbeStatus::Ok(ms),
                                _ => ServiceProbeStatus::Failed,
                            }
                        }
                    }
                } else {
                    match backend_c
                        .test_proxy_delay(target_node_c, url.to_string(), timeout_ms)
                        .await
                    {
                        Ok(ms) if ms > 0 => ServiceProbeStatus::Ok(ms),
                        _ => ServiceProbeStatus::Failed,
                    }
                };
                let _ = tx_c.send((id, status)).await;
            });
        }
        drop(tx);

        cx.spawn(async move |this, cx| {
            while let Ok((id, st)) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.session.epoch != epoch {
                        return;
                    }
                    if let Some(entry) = store.service_probes.iter_mut().find(|p| p.id == id) {
                        entry.status = st;
                        entry.generation = entry.generation.wrapping_add(1);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn toggle_system_proxy(&mut self, cx: &mut Context<Self>) {
        if self.session.capabilities.can_control_sysproxy
            && !self.sysproxy_busy
            && !self.tun_busy
            && !self.managed_stopping
            && self.managed_core_status.as_deref() != Some("Starting...")
        {
            self.apply_system_proxy(!self.sysproxy_enabled, cx);
        }
    }

    pub fn sync_system_proxy_if_enabled(&mut self, cx: &mut Context<Self>) {
        if self.session.capabilities.can_control_sysproxy
            && self.sysproxy_enabled
            && !self.sysproxy_busy
        {
            self.apply_system_proxy(true, cx);
        }
    }

    fn apply_system_proxy(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let proxy = CrashSafeSystemProxy::new(self.paths.clone(), Arc::new(OsSystemProxyDriver));
        let port = self.proxy_port();
        let bypass = self.preferences.sysproxy_bypass.clone();
        let requested_bypass = bypass.clone();
        let operation = cx
            .background_executor()
            .spawn(async move {
                if enabled {
                    proxy.set_system_proxy("127.0.0.1", port, &requested_bypass)
                } else {
                    proxy.clear_system_proxy()
                }
                .map_err(|err| err.to_string())
            })
            .shared();
        self.pending_proxy_operation = Some(operation.clone());
        self.sysproxy_busy = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = operation.await;
            let _ = this.update(cx, |store, cx| {
                if store.pending_proxy_operation.take().is_none() {
                    return;
                }
                store.sysproxy_busy = false;
                match result {
                    Ok(()) => {
                        let changed = store.sysproxy_enabled != enabled;
                        if changed {
                            store.sysproxy_enabled = enabled;
                            store.preferences.sysproxy_enabled = enabled;
                            store.last_error = None;
                            let write = store.preference_write();
                            cx.background_executor()
                                .spawn(async move { write() })
                                .detach();
                            store.notify_tray(cx);
                        }
                        if enabled {
                            if OsSystemProxyDriver.needs_shell_export_fallback() {
                                store.sysproxy_shell_export_hint =
                                    Some(shell_proxy_export_snippet("127.0.0.1", port, &bypass));
                            }
                            let action = if changed { "enabled" } else { "synced" };
                            store.push_app_log(
                                LogLevel::Info,
                                format!("System proxy {action} -> 127.0.0.1:{port}."),
                            );
                            store.check_and_log_proxy_env_conflicts(true, cx);
                        } else {
                            store.push_app_log(LogLevel::Info, "System proxy cleared.".to_string());
                        }
                    }
                    Err(err) => store.last_error = Some(err),
                }
                if port != store.proxy_port() || bypass != store.preferences.sysproxy_bypass {
                    store.sync_system_proxy_if_enabled(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_sysproxy_bypass(&mut self, raw: String, cx: &mut Context<Self>) {
        let parsed: Vec<String> = raw
            .split([',', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        self.preferences.sysproxy_bypass = if parsed.is_empty() {
            default_sysproxy_bypass()
        } else {
            parsed
        };
        self.save_preferences();
        self.sync_system_proxy_if_enabled(cx);
        cx.notify();
    }

    pub fn reset_sysproxy_bypass(&mut self, cx: &mut Context<Self>) {
        self.preferences.sysproxy_bypass = default_sysproxy_bypass();
        self.save_preferences();
        self.sync_system_proxy_if_enabled(cx);
        cx.notify();
    }

    pub fn dismiss_tun_guidance(&mut self, cx: &mut Context<Self>) {
        self.tun_guidance = None;
        cx.notify();
    }

    pub fn toggle_tun(&mut self, cx: &mut Context<Self>) {
        if self.managed_core_status.as_deref() == Some("Starting...") || self.managed_stopping {
            return;
        }
        if !self.session.capabilities.can_control_tun
            || self.tun_busy
            || self.sysproxy_busy
            || self.service_busy
        {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let next = !self.tun_enabled;
        let paths = self.paths.clone();
        let store_fs = ProfileStore::new(paths.clone());
        let index = self.profile_index.clone();
        let active_prof = index.active_profile_or_first().cloned();

        let Some(profile) = active_prof else {
            self.last_error = Some("No active profile available for TUN mode.".into());
            cx.notify();
            return;
        };

        let channel = self.preferences.core_channel;
        let custom_path = self.preferences.custom_core_path.clone();
        let sock_override = self.tun_service_socket_override.clone();
        let current_managed = self.managed_backend.clone();
        let engine = self.preferences.core_engine;
        let update_guidance =
            I18nStrings::for_locale(self.preferences.effective_locale()).home_tun_update_guidance;
        let mixed_port = self.preferences.managed_mixed_port;
        let allow_lan = self.preferences.managed_allow_lan;
        let ipv6 = self.preferences.managed_ipv6;
        let log_level = self.preferences.managed_log_level;
        let routing_mode = self.preferences.routing_mode;
        let saved_selections = self.preferences.selected_proxies.clone();

        self.tun_busy = true;
        self.tun_guidance = None;
        cx.notify();

        enum TunTransitionOutcome {
            PreparationFailed(String),
            Switched {
                managed: Arc<ManagedCoreBackend>,
                tun_enabled: bool,
                track: TunPrivilegeTrack,
                service_reachable: bool,
            },
            ServiceRequired {
                guidance: String,
                service_reachable: bool,
            },
            Collision {
                report: CollisionReport,
                message: String,
            },
            RolledBack {
                managed: Option<Arc<ManagedCoreBackend>>,
                error: String,
            },
        }

        let (tx, rx) = async_channel::bounded::<TunTransitionOutcome>(1);
        let prep_paths = paths.clone();
        let preparation = bridge.spawn_blocking(move || {
            let bin = resolve_core_binary_for_engine(
                &prep_paths,
                engine,
                channel,
                custom_path.as_deref(),
            )
            .ok_or_else(|| format!("No {} binary found for TUN mode.", engine.display_name()))?;
            let endpoint =
                managed_controller_endpoint(&prep_paths, engine).map_err(|err| err.to_string())?;
            let backup = if next {
                CrashSafeSystemProxy::new(prep_paths, Arc::new(OsSystemProxyDriver))
                    .current_backup_json()
            } else {
                None
            };
            Ok::<_, String>((bin.path, endpoint, backup))
        });
        let config_lock = self.config_lock.clone();
        bridge.spawn(async move {
            let _guard = config_lock.lock().await;
            let (unpriv_bin, ctrl_ep, sysproxy_backup_json) =
                match preparation.await.unwrap_or_else(|err| Err(err.to_string())) {
                    Ok(prepared) => prepared,
                    Err(err) => {
                        let _ = tx.send(TunTransitionOutcome::PreparationFailed(err)).await;
                        return;
                    }
                };
            let mgr = match sock_override.as_ref() {
                Some(s) => DualTrackTunManager::new(s.clone()),
                None => DualTrackTunManager::default(),
            };
            let track_status = mgr.detect_available_track().await;

            if next {
                if !track_status.supports_engine(engine) {
                    let _ = tx
                        .send(TunTransitionOutcome::ServiceRequired {
                            guidance: if track_status.service_reachable {
                                update_guidance.into()
                            } else {
                                track_status.guidance
                            },
                            service_reachable: track_status.service_reachable,
                        })
                        .await;
                    return;
                }

                if sock_override.is_none() {
                    if let Some(device) = detect_active_tun_collision() {
                        let mut collisions = vec![CollisionKind::TunInterfaceInUse {
                            device: device.clone(),
                        }];
                        if let Some(hint) = detect_active_verge_controller(None) {
                            collisions.push(CollisionKind::ClashVergeRunning {
                                endpoint_hint: hint,
                            });
                        }
                        let report = CollisionReport {
                            collisions,
                            suggested_port: mixed_port,
                        };
                        let _ = tx
                            .send(TunTransitionOutcome::Collision {
                                report,
                                message: format!(
                                    "Active TUN interface ({device}) detected. Quit Clash Verge or disable its TUN mode before enabling Rclash TUN."
                                ),
                            })
                            .await;
                        return;
                    }
                }

                let service_bin = if sock_override.is_some() {
                    unpriv_bin.clone()
                } else {
                    match sync_trusted_core(engine, &unpriv_bin, None).await {
                        Ok(path) => path,
                        Err(err) => {
                            let _ = tx.send(TunTransitionOutcome::PreparationFailed(err.to_string())).await;
                            return;
                        }
                    }
                };

                let geodb = GeoDbManager::new(paths.clone());
                let _ = geodb.initialize_from_bundled(None);
                let inj_tun = RuntimeInjection {
                    engine,
                    mixed_port,
                    allow_lan,
                    ipv6,
                    log_level,
                    routing_mode: Some(routing_mode),
                    tun_enable: Some(true),
                    external_controller: None,
                    external_controller_unix: None,
                    external_controller_pipe: None,
                    secret: None,
                };
                let outcome = run_pipeline_with_best_validator(
                    store_fs.clone(),
                    &index,
                    &profile,
                    &inj_tun,
                    Some(&unpriv_bin),
                )
                .await;
                if !outcome.success {
                    let _ = tx
                        .send(TunTransitionOutcome::RolledBack {
                            managed: current_managed,
                            error: outcome
                                .error
                                .unwrap_or_else(|| "TUN override pipeline failed".into()),
                        })
                        .await;
                    return;
                }
                let runtime_yaml = outcome.runtime_yaml.unwrap_or_default();

                if let Some(prev) = current_managed.as_ref() {
                    let _ = prev.stop_managed().await;
                }

                match start_elevated_backend(
                    &paths,
                    engine,
                    sock_override.as_deref(),
                    &service_bin,
                    &runtime_yaml,
                    sysproxy_backup_json,
                )
                .await
                {
                    Ok(elevated) => {
                        restore_selector_selections(elevated.as_ref(), &saved_selections, None)
                            .await;
                        let _ = tx
                            .send(TunTransitionOutcome::Switched {
                                managed: elevated,
                                tun_enabled: true,
                                track: TunPrivilegeTrack::Service,
                                service_reachable: true,
                            })
                            .await;
                    }
                    Err(err) => {
                        // Roll back to unprivileged CoreSupervisor
                        let inj_unpriv = RuntimeInjection {
                            engine,
                            mixed_port,
                            allow_lan,
                            ipv6,
                            log_level,
                            routing_mode: Some(routing_mode),
                            tun_enable: Some(false),
                            ..Default::default()
                        }.with_controller(Some(&ctrl_ep));
                        let _ = run_pipeline_with_best_validator(
                            store_fs,
                            &index,
                            &profile,
                            &inj_unpriv,
                            Some(&unpriv_bin),
                        )
                        .await;
                        let cfg = ManagedCoreConfig {
                            engine,
                            paths: paths.clone(),
                            binary_path: unpriv_bin,
                            runtime_config_path: paths.runtime_config_file(),
                            controller_endpoint: ctrl_ep,
                        };
                        let fallback = CoreSupervisor::spawn_and_wait(cfg, Duration::from_secs(10))
                            .await
                            .ok()
                            .map(|sup| Arc::new(ManagedCoreBackend::from_supervisor(sup)));
                        let _ = tx
                            .send(TunTransitionOutcome::RolledBack {
                                managed: fallback,
                                error: err.to_string(),
                            })
                            .await;
                    }
                }
            } else {
                // Turning TUN off: switch back to unprivileged CoreSupervisor
                let geodb = GeoDbManager::new(paths.clone());
                let _ = geodb.initialize_from_bundled(None);
                let inj_unpriv = RuntimeInjection {
                    engine,
                    mixed_port,
                    allow_lan,
                    ipv6,
                    log_level,
                    routing_mode: Some(routing_mode),
                    tun_enable: Some(false),
                    ..Default::default()
                }.with_controller(Some(&ctrl_ep));
                let outcome = run_pipeline_with_best_validator(
                    store_fs,
                    &index,
                    &profile,
                    &inj_unpriv,
                    Some(&unpriv_bin),
                )
                .await;
                if !outcome.success {
                    let _ = tx
                        .send(TunTransitionOutcome::RolledBack {
                            managed: current_managed,
                            error: outcome
                                .error
                                .unwrap_or_else(|| "override pipeline failed".into()),
                        })
                        .await;
                    return;
                }

                if let Some(prev) = current_managed.as_ref() {
                    let _ = prev.stop_managed().await;
                }

                let cfg = ManagedCoreConfig {
                    engine,
                    paths: paths.clone(),
                    binary_path: unpriv_bin,
                    runtime_config_path: paths.runtime_config_file(),
                    controller_endpoint: ctrl_ep,
                };
                match CoreSupervisor::spawn_and_wait(cfg, Duration::from_secs(10)).await {
                    Ok(sup) => {
                        let unpriv = Arc::new(ManagedCoreBackend::from_supervisor(sup));
                        restore_selector_selections(unpriv.as_ref(), &saved_selections, None)
                            .await;
                        let _ = tx
                            .send(TunTransitionOutcome::Switched {
                                managed: unpriv,
                                tun_enabled: false,
                                track: track_status.track,
                                service_reachable: track_status.service_reachable,
                            })
                            .await;
                    }
                    Err(err) => {
                        let _ = tx
                            .send(TunTransitionOutcome::RolledBack {
                                managed: None,
                                error: err.to_string(),
                            })
                            .await;
                    }
                }
            }
        });

        cx.spawn(async move |this, cx| {
            let outcome = rx
                .recv()
                .await
                .unwrap_or_else(|err| TunTransitionOutcome::PreparationFailed(err.to_string()));
            let _ = this.update(cx, |store, cx| {
                store.tun_busy = false;
                if matches!(
                    &outcome,
                    TunTransitionOutcome::Switched { .. } | TunTransitionOutcome::RolledBack { .. }
                ) {
                    store.cancel_telemetry_tasks();
                }
                match outcome {
                    TunTransitionOutcome::PreparationFailed(error) => {
                        store.last_error = Some(error);
                        cx.notify();
                        return;
                    }
                    TunTransitionOutcome::Switched {
                        managed,
                        tun_enabled,
                        track,
                        service_reachable,
                    } => {
                        store
                            .session
                            .connect(managed.clone(), HostCapabilities::DESKTOP);
                        store.managed_backend = Some(managed.clone());
                        store.session.health = EndpointHealth::Connected;
                        store.tun_enabled = tun_enabled;
                        store.preferences.tun_enabled = tun_enabled;
                        store.tun_track = track;
                        store.service_running = service_reachable;
                        store.last_error = None;
                        if !tun_enabled {
                            store.attach_managed_exit_watcher(&managed, cx);
                        } else {
                            store.managed_exit_watcher = None;
                        }
                        store.push_app_log(
                            LogLevel::Info,
                            format!(
                                "TUN {} (track={:?}, port={}).",
                                if tun_enabled { "enabled" } else { "disabled" },
                                track,
                                store.preferences.managed_mixed_port
                            ),
                        );
                        if store.sysproxy_enabled {
                            store.sync_system_proxy_if_enabled(cx);
                        }
                        store.check_and_log_proxy_env_conflicts(true, cx);
                        store.refresh_all_snapshot(cx);
                        store.sync_streams(cx);
                    }
                    TunTransitionOutcome::ServiceRequired {
                        guidance,
                        service_reachable,
                    } => {
                        store.tun_enabled = false;
                        store.preferences.tun_enabled = false;
                        store.tun_track = TunPrivilegeTrack::Fallback;
                        store.service_running = service_reachable;
                        store.service_installed = service_reachable;
                        store.tun_guidance = Some(guidance);
                        store.last_error = None;
                    }
                    TunTransitionOutcome::Collision { report, message } => {
                        store.tun_enabled = false;
                        store.preferences.tun_enabled = false;
                        store.collision_report = Some(report);
                        store.last_error = Some(message);
                    }
                    TunTransitionOutcome::RolledBack { managed, error } => {
                        store.tun_enabled =
                            managed.as_ref().is_some_and(|m| m.is_service_elevated());
                        store.preferences.tun_enabled = store.tun_enabled;
                        store.last_error = Some(error);
                        if let Some(m) = managed {
                            store.session.connect(m.clone(), HostCapabilities::DESKTOP);
                            store.managed_backend = Some(m.clone());
                            store.session.health = EndpointHealth::Connected;
                            if !m.is_service_elevated() {
                                store.attach_managed_exit_watcher(&m, cx);
                            }
                            store.refresh_all_snapshot(cx);
                            store.sync_streams(cx);
                        } else {
                            store.managed_backend = None;
                            store.reset_runtime_telemetry();
                        }
                    }
                }
                bridge.spawn_blocking(store.preference_write());
                store.notify_tray(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_geodb_statuses(&mut self) {
        self.geodb_statuses = GeoDbManager::new(self.paths.clone()).statuses();
    }

    pub fn update_geodb(&mut self, cx: &mut Context<Self>) {
        if self.importing_profiles {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let mgr = GeoDbManager::new(self.paths.clone());
        let proxy_mode = self.preferences.subscription_proxy_mode;
        let proxy_addr = (self.preferences.managed_mixed_port > 0)
            .then(|| format!("127.0.0.1:{}", self.preferences.managed_mixed_port));

        self.geodb_busy = true;
        cx.notify();

        let task = bridge.spawn(async move {
            let res = mgr
                .update_all_default(proxy_addr.as_deref(), proxy_mode)
                .await;
            (res, mgr.statuses())
        });

        cx.spawn(async move |this, cx| {
            if let Ok((res, statuses)) = task.await {
                let _ = this.update(cx, |store, cx| {
                    store.geodb_busy = false;
                    store.geodb_statuses = statuses;
                    if let Err(err) = res {
                        store.last_error = Some(err.to_string());
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn refresh_service_status(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let sock_override = self.tun_service_socket_override.clone();
        let task = bridge.spawn(async move {
            let mgr = match sock_override {
                Some(s) => DualTrackTunManager::new(s),
                None => DualTrackTunManager::default(),
            };
            mgr.detect_available_track().await
        });

        cx.spawn(async move |this, cx| {
            if let Ok(status) = task.await {
                let _ = this.update(cx, |store, cx| {
                    store.tun_track = status.track;
                    store.service_running = status.service_reachable;
                    store.service_installed = status.service_reachable;
                    if status.supports_engine(store.preferences.core_engine) {
                        store.tun_guidance = None;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn install_rclash_service(&mut self, cx: &mut Context<Self>) {
        self.install_rclash_service_inner(false, cx);
    }

    pub fn install_rclash_service_and_enable_tun(&mut self, cx: &mut Context<Self>) {
        self.install_rclash_service_inner(true, cx);
    }

    fn install_rclash_service_inner(&mut self, enable_tun_after: bool, cx: &mut Context<Self>) {
        if self.service_busy || self.tun_busy {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let service_bin = std::env::current_exe()
            .ok()
            .and_then(|e| {
                e.parent().map(|d| {
                    d.join(if cfg!(windows) {
                        "rclash_service.exe"
                    } else {
                        "rclash_service"
                    })
                })
            })
            .unwrap_or_else(|| std::path::PathBuf::from("rclash_service"));
        if !service_bin.is_file() {
            self.last_error = Some(format!(
                "Service binary not found: {}",
                service_bin.display()
            ));
            cx.notify();
            return;
        }
        let core_bin = self.resolved_core_binary().map(|r| r.path);
        let engine = self.preferences.core_engine;
        let cmd_args =
            service_install_command_for_engine(&service_bin, engine, core_bin.as_deref());
        let sock_override = self.tun_service_socket_override.clone();

        self.service_busy = true;
        cx.notify();

        let (tx, rx) = async_channel::bounded::<Result<rclash_backend::TunTrackStatus, String>>(1);
        bridge.spawn(async move {
            let install_res = tokio::task::spawn_blocking(move || {
                crate::platform::run_elevated_command(&cmd_args)
            })
            .await
            .unwrap_or_else(|e| Err(format!("service install task failed: {e}")))
            .map_err(|err| format!("service install failed: {err}"));

            let res = match install_res {
                Ok(()) => {
                    let mgr = match sock_override {
                        Some(s) => DualTrackTunManager::new(s),
                        None => DualTrackTunManager::default(),
                    };
                    let mut status = mgr.detect_available_track().await;
                    if !status.supports_engine(engine) {
                        for _ in 0..12 {
                            tokio::time::sleep(Duration::from_millis(200)).await;
                            status = mgr.detect_available_track().await;
                            if status.supports_engine(engine) {
                                break;
                            }
                        }
                    }
                    Ok(status)
                }
                Err(err) => Err(err),
            };
            let _ = tx.send(res).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.service_busy = false;
                    match res {
                        Ok(status) => {
                            store.tun_track = status.track;
                            store.service_running = status.service_reachable;
                            store.service_installed = status.service_reachable;
                            if status.supports_engine(store.preferences.core_engine) {
                                store.tun_guidance = None;
                                store.last_error = None;
                                if enable_tun_after
                                    && !store.tun_enabled
                                    && store.session.capabilities.can_control_tun
                                {
                                    store.toggle_tun(cx);
                                }
                            } else if status.service_reachable {
                                store.last_error = Some(
                                    I18nStrings::for_locale(store.preferences.effective_locale())
                                        .home_tun_update_guidance
                                        .into(),
                                );
                            } else {
                                store.last_error = Some(if cfg!(target_os = "windows") {
                                    "Service installation finished, but rclash_service pipe is not reachable yet. Check Windows Services (RclashService) or Event Viewer."
                                } else {
                                    "Service installation finished, but rclash_service socket is not reachable yet. Check /var/log/rclash-service.err.log."
                                }
                                .into());
                            }
                        }
                        Err(err) => {
                            store.last_error = Some(err);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn uninstall_rclash_service(&mut self, cx: &mut Context<Self>) {
        if self.service_busy {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let cmd_args = service_uninstall_command();
        self.service_busy = true;
        cx.notify();

        let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
        bridge.spawn_blocking(move || {
            let res = crate::platform::run_elevated_command(&cmd_args)
                .map_err(|err| format!("service uninstall failed: {err}"));
            let _ = tx.send_blocking(res);
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.service_busy = false;
                    match res {
                        Ok(()) => {
                            store.service_installed = false;
                            store.service_running = false;
                            store.tun_track = TunPrivilegeTrack::Fallback;
                            store.last_error = None;
                        }
                        Err(err) => {
                            store.last_error = Some(err);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn copy_shell_proxy_export(&self, cx: &mut App) {
        let port = self.proxy_port();
        let snippet =
            shell_proxy_export_snippet("127.0.0.1", port, &self.preferences.sysproxy_bypass);
        cx.write_to_clipboard(ClipboardItem::new_string(snippet));
    }
}

static MAIN_WINDOW_OPENING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Enters lightweight background mode (or quits when no tray is available) after main window close.
pub fn handle_main_window_closed(cx: &mut App) {
    MAIN_WINDOW_OPENING.store(false, std::sync::atomic::Ordering::SeqCst);
    if let Some(win_slot) = cx.try_global::<GlobalMainWindow>() {
        if let Ok(mut guard) = win_slot.0.lock() {
            *guard = None;
        }
    }

    let Some(store_entity) = cx.try_global::<GlobalAppStore>().map(|g| g.0.clone()) else {
        return;
    };
    let (was_open, tray_ok, hide_dock) = store_entity.update(cx, |store, cx| {
        let was_open = store.window_open;
        store.set_window_open(false, cx);
        (
            was_open,
            store.tray_available,
            store.preferences.macos_hide_dock_when_closed,
        )
    });
    if !was_open {
        return;
    }
    if tray_ok {
        let store_check = store_entity.clone();
        cx.spawn(async move |cx| {
            // Allow GPUI & AppKit to finish tearing down the NSWindow / Metal swapchain first.
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let _ = cx.update(|cx| {
                if !store_check.read(cx).window_open {
                    if hide_dock {
                        crate::platform::set_dock_policy(true);
                    }
                    crate::platform::reclaim_memory();
                }
            });
        })
        .detach();
    } else {
        store_entity.update(cx, |store, cx| {
            store.shutdown_for_quit(cx);
        });
        cx.quit();
    }
}

/// Opens the main window or focuses it if already open (`QuitMode::Explicit` destroy-on-close).
pub fn open_or_focus_main_window(cx: &mut App) {
    if let Some(win_arc) = cx.try_global::<GlobalMainWindow>().map(|g| g.0.clone()) {
        let existing = win_arc.lock().ok().and_then(|l| *l);
        if let Some(existing) = existing {
            crate::platform::set_dock_policy(false);
            cx.activate(true);
            if existing
                .update(cx, |_, window, _| {
                    window.activate_window();
                })
                .is_ok()
            {
                return;
            }
            if let Ok(mut guard) = win_arc.lock() {
                *guard = None;
            }
        }
    }

    if MAIN_WINDOW_OPENING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }

    let Some(store_entity) = cx.try_global::<GlobalAppStore>().map(|g| g.0.clone()) else {
        MAIN_WINDOW_OPENING.store(false, std::sync::atomic::Ordering::SeqCst);
        return;
    };

    crate::platform::set_dock_policy(false);
    cx.activate(true);
    let store_for_open = store_entity.clone();
    store_entity.update(cx, |store, cx| {
        store.set_window_open(true, cx);
    });

    let window_options = WindowOptions {
        titlebar: crate::platform::titlebar_options("Rclash", 12.0),
        window_decorations: crate::platform::window_decorations(),
        window_min_size: Some(size(px(crate::tokens::WINDOW_MIN_W), px(0.))),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1100.), px(800.)),
            cx,
        ))),
        ..Default::default()
    };

    let opening = cx.open_window(window_options, move |window, cx| {
        let view =
            cx.new(|cx| crate::views::shell::ShellView::new(store_entity.clone(), window, cx));
        let focus = view.read(cx).focus_handle.clone();
        window.focus(&focus, cx);

        window.on_window_should_close(cx, move |_window, cx| {
            handle_main_window_closed(cx);
            true
        });

        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    });

    cx.spawn(async move |cx| {
        let res = opening.await;
        MAIN_WINDOW_OPENING.store(false, std::sync::atomic::Ordering::SeqCst);
        match res {
            Ok(handle) => {
                let _ = cx.update(|cx| {
                    if !store_for_open.read(cx).window_open {
                        let _ = handle.update(cx, |_, window, _| {
                            window.remove_window();
                        });
                        return;
                    }
                    if let Some(win_slot) = cx.try_global::<GlobalMainWindow>() {
                        if let Ok(mut guard) = win_slot.0.lock() {
                            *guard = Some(handle);
                        }
                    }
                    let _ = handle.update(cx, |_, window, cx| {
                        window.activate_window();
                        cx.activate(true);
                    });
                });
            }
            Err(_) => {
                let _ = cx.update(|cx| {
                    store_for_open.update(cx, |store, cx| {
                        store.set_window_open(false, cx);
                    });
                });
            }
        }
    })
    .detach();
}

async fn run_pipeline_with_best_validator(
    store: ProfileStore,
    index: &ProfileIndex,
    profile: &rclash_core::models::Profile,
    injection: &RuntimeInjection,
    core_binary: Option<&std::path::Path>,
) -> PipelineOutcome {
    let pipeline = OverridePipeline::new(store);
    let has_js = index
        .global_overrides
        .iter()
        .chain(profile.overrides.iter())
        .any(|o| o.enabled && o.kind == OverrideKind::JsScript);

    let (engine, engine_err) = match SubprocessScriptEngine::from_discovered() {
        Ok(e) => (Some(e), None),
        Err(err) => {
            if has_js {
                (None, Some(err.to_string()))
            } else {
                (
                    Some(SubprocessScriptEngine::new(std::path::PathBuf::new())),
                    None,
                )
            }
        }
    };

    if let Some(err) = engine_err {
        return PipelineOutcome {
            success: false,
            rolled_back_to_last_good: false,
            error: Some(err),
            console_logs: Vec::new(),
            base_yaml: String::new(),
            runtime_yaml: None,
        };
    }
    let engine = engine.unwrap();

    if let Some(bin) = core_binary.filter(|p| p.is_file()) {
        if injection.engine == CoreEngine::Concord {
            let validator = ConcordCliValidator {
                binary_path: bin.to_path_buf(),
            };
            pipeline
                .apply_and_commit(index, profile, injection, &engine, &validator)
                .await
        } else {
            let validator = MihomoCliValidator {
                mihomo_bin: bin.to_path_buf(),
            };
            pipeline
                .apply_and_commit(index, profile, injection, &engine, &validator)
                .await
        }
    } else {
        let validator = YamlSyntaxValidator;
        pipeline
            .apply_and_commit(index, profile, injection, &engine, &validator)
            .await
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

async fn sync_trusted_core(
    engine: CoreEngine,
    binary: &std::path::Path,
    running: Option<&std::path::Path>,
) -> Result<std::path::PathBuf, CoreError> {
    resolve_trusted_core(engine, binary, running, true).await
}

async fn resolve_trusted_core(
    engine: CoreEngine,
    binary: &std::path::Path,
    running: Option<&std::path::Path>,
    allow_prompt: bool,
) -> Result<std::path::PathBuf, CoreError> {
    use rclash_backend::tun_service::{service_sync_core_slot_command, trusted_core_slot};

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
    let sync_res =
        tokio::task::spawn_blocking(move || crate::platform::run_elevated_command(&command))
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

async fn restore_selector_selections(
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
                    if &next.now != target_node && next.all.contains(target_node) {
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

#[cfg(test)]
mod tests {
    use super::{AppPaths, AppStore, CoreEndpoint, Duration, Preferences};

    #[test]
    fn exit_ip_accepts_both_providers_and_rejects_bad_responses() {
        use super::ExitIpInfo;
        let primary = ExitIpInfo::parse(br#"{"status":"success","query":"192.0.2.1","countryCode":"US","org":"","isp":"Example","hosting":false}"#).unwrap();
        assert_eq!(primary.org, "Example");
        assert_eq!(primary.is_datacenter, Some(false));
        let fallback = ExitIpInfo::parse(
            br#"{"ip":"2001:db8::1","country_code":"JP","organization":"Example"}"#,
        )
        .unwrap();
        assert_eq!(fallback.country_code, "JP");
        assert_eq!(fallback.is_datacenter, None);
        assert!(ExitIpInfo::parse(br#"{"status":"fail","query":"192.0.2.1"}"#).is_none());
        assert!(ExitIpInfo::parse(br#"{"ip":"invalid"}"#).is_none());
    }

    #[test]
    fn delayed_toggle_save_cannot_overwrite_newer_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            config_dir: dir.path().join("cfg"),
            data_dir: dir.path().join("data"),
        };
        let mut store = AppStore::new(Preferences::default(), paths);
        store.preferences.sysproxy_enabled = true;
        let delayed = store.preference_write();
        store.preferences.tun_enabled = true;
        store.save_preferences();
        delayed();
        let saved = Preferences::load_or_default(&store.paths.preferences_file());
        assert!(saved.sysproxy_enabled && saved.tun_enabled);
    }

    #[cfg(unix)]
    #[gpui::test]
    fn failed_core_switch_restores_running_core_and_config(cx: &mut gpui::TestAppContext) {
        use super::{CoreChannel, CoreEngine, ProfileIndex, ProfileStore, TokioBridge};
        use gpui::AppContext;
        use std::fs;
        use std::net::{TcpListener, TcpStream};
        use std::os::unix::fs::PermissionsExt;
        use std::sync::Arc;

        // The fixture uses real process I/O and wakes GPUI from the Tokio runtime.
        cx.executor().allow_parking();
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let paths = AppPaths {
            config_dir: dir.path().join("cfg"),
            data_dir: dir.path().join("data"),
        };
        ProfileStore::new(paths.clone())
            .create_local_profile(
                &mut ProfileIndex::default(),
                "fixture",
                "mode: rule\nrules:\n  - MATCH,DIRECT\n",
            )
            .unwrap();
        let old_path = dir.path().join("listening-core");
        let new_path = dir.path().join("broken-core");
        fs::write(&old_path, include_str!("../tests/ui_seams/fake_mihomo.py")).unwrap();
        fs::write(
            &new_path,
            "#!/usr/bin/env python3\nimport sys\nif '-t' not in sys.argv:\n    sys.exit('fixture launch failure')\n",
        )
        .unwrap();
        for path in [&old_path, &new_path] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let free_port = || {
            TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port()
        };
        let old_port = free_port();
        let preferences = Preferences {
            core_engine: CoreEngine::Mihomo,
            core_channel: CoreChannel::Custom,
            custom_core_path: Some(old_path.clone()),
            managed_mixed_port: old_port,
            ..Preferences::default()
        };
        let store = cx.update(|cx| {
            cx.set_global(TokioBridge::new().unwrap());
            cx.new(|_| AppStore::new(preferences, paths.clone()))
        });
        let wait_for_start = |cx: &mut gpui::TestAppContext| {
            for _ in 0..600 {
                cx.run_until_parked();
                if cx.update(|cx| {
                    store.read(cx).managed_core_status.as_deref() != Some("Starting...")
                }) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!("managed core start timed out");
        };
        cx.update(|cx| store.update(cx, |store, cx| store.start_managed_core_force(cx)));
        wait_for_start(cx);
        let previous = cx.update(|cx| store.read(cx).managed_backend.clone().unwrap());
        TcpStream::connect(("127.0.0.1", old_port)).unwrap();
        let yaml = fs::read(paths.runtime_config_file()).unwrap();
        cx.update(|cx| {
            store.update(cx, |store, cx| {
                store.save_managed_core_settings(new_path.display().to_string(), free_port(), cx);
                assert_eq!(store.preferences.custom_core_path.as_ref(), Some(&old_path));
                assert_eq!(store.preferences.managed_mixed_port, old_port);
            });
        });
        wait_for_start(cx);
        cx.update(|cx| {
            store.update(cx, |store, cx| {
                assert!(store
                    .last_error
                    .as_deref()
                    .unwrap()
                    .contains("fixture launch failure"));
                assert!(!Arc::ptr_eq(
                    store.managed_backend.as_ref().unwrap(),
                    &previous
                ));
                assert_eq!(store.preferences.custom_core_path.as_ref(), Some(&old_path));
                assert_eq!(store.preferences.managed_mixed_port, old_port);
                assert_eq!(store.proxy_port(), old_port);
                assert_eq!(store.selected_core_settings().1, Some(old_path.as_path()));
                TcpStream::connect(("127.0.0.1", old_port)).unwrap();
                assert_eq!(fs::read(paths.runtime_config_file()).unwrap(), yaml);
                assert_eq!(fs::read(paths.last_good_config_file()).unwrap(), yaml);
                store.shutdown_for_quit(cx);
            });
        });
    }

    #[gpui::test]
    async fn startup_publishes_pending_before_collision_probe(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext;
        use rclash_core::models::{EndpointTransport, Profile, ProfileKind, TlsMode};

        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            config_dir: dir.path().join("cfg"),
            data_dir: dir.path().join("data"),
        };
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let store = cx.update(|cx| {
            cx.new(|_| {
                let mut s = AppStore::new(Preferences::default(), paths);
                s.preferences.managed_mixed_port = port;
                s.preferences.tun_enabled = false;
                s.profile_index.profiles.push(Profile {
                    id: "fixture".into(),
                    name: "fixture".into(),
                    kind: ProfileKind::Local {
                        file_name: "fixture.yaml".into(),
                    },
                    updated_at: None,
                    overrides: Vec::new(),
                });
                s
            })
        });
        cx.update(|cx| {
            store.update(cx, |s, cx| {
                s.toggle_proxy_power(cx);
                assert_eq!(s.managed_core_status.as_deref(), Some("Starting..."));
                s.toggle_proxy_power(cx);
                assert!(s.managed_core_status.is_none());
                s.toggle_proxy_power(cx);
                assert_eq!(s.managed_core_status.as_deref(), Some("Starting..."));
                assert!(s.collision_report.is_none());
            })
        });
        cx.condition(&store, |s, _| s.managed_core_status.is_none())
            .await;
        cx.update(|cx| {
            assert!(store.read(cx).collision_report.is_some());
            assert!(store.read(cx).managed_backend.is_none());
        });
        drop(listener);
        let endpoint = CoreEndpoint {
            id: "external".into(),
            name: "External".into(),
            transport: EndpointTransport::Http {
                base_url: "http://127.0.0.1:1".into(),
                tls_mode: TlsMode::SystemRoots,
            },
            secret: None,
            is_auto_discovered: false,
            is_verge_managed: false,
            allow_runtime_config_patch: None,
        };
        cx.update(|cx| store.update(cx, |store, cx| store.connect_endpoint(endpoint, cx)));
        cx.executor().advance_clock(Duration::from_secs(3));
        cx.run_until_parked();
        cx.update(|cx| {
            let store = store.read(cx);
            assert_eq!(
                store
                    .session
                    .active_endpoint
                    .as_ref()
                    .map(|ep| ep.id.as_str()),
                Some("external")
            );
            assert!(store.collision_report.is_none());
            assert!(store.managed_backend.is_none());
        });
    }

    #[gpui::test]
    fn quit_waits_for_in_flight_restore(cx: &mut gpui::TestAppContext) {
        use futures::FutureExt;
        use gpui::AppContext;

        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            config_dir: dir.path().join("cfg"),
            data_dir: dir.path().join("data"),
        };
        cx.update(|cx| {
            let store = cx.new(|_| AppStore::new(Preferences::default(), paths));
            let task = cx.background_executor().spawn(async { Ok(()) }).shared();
            store.update(cx, |s, cx| {
                s.pending_proxy_operation = Some(task.clone());
                s.shutdown_for_quit(cx);
                assert!(task.peek().is_some());
                assert!(s.pending_proxy_operation.is_none());
            });
        });
    }
}
