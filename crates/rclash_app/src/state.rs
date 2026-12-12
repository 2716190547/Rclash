use futures::StreamExt;
use gpui::*;
use rclash_backend::{
    batch_logs_stream, compute_yaml_diff_async, detect_active_tun_collision,
    detect_active_verge_controller, detect_collisions, detect_proxy_env_conflicts,
    discover_local_endpoints, fetch_url, filter_rules_indices, format_proxy_env_conflict_summary,
    managed_controller_endpoint, probe_url_via_proxy, resolve_core_binary_for_engine,
    service_install_command_for_engine, service_sync_core_command, service_uninstall_command,
    sha256_file, shell_proxy_export_snippet, throttle_connections_stream,
    trusted_service_core_path, ClashVergeImporter, CollisionKind, CollisionReport,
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
    ConnectionRow, ConnectionSnapshot, ConnectionSortColumn, ConnectionStatusFilter,
    ConnectionSummary, CoreConfig, CoreConfigPatch, CoreEndpoint, CoreVersion, DiscoveredEndpoint,
    EndpointDiscoveryState, EndpointHealth, EndpointTransport, LogEntry, LogLevel, MemorySample,
    OverrideKind, ProxiesSnapshot, ProxyGroup, ProxyProvider, RoutingMode, RuleEntry, RuleProvider,
    SortDirection, TrafficSample,
};
use rclash_core::traits::{CoreBackend, PlatformAdapter};
use rclash_core::{BackendCapabilities, CoreError};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::tokio_bridge::{AbortOnDropHandle, TokioBridge};
use crate::tray::{TrayController, TraySnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HomeActivityTab {
    #[default]
    Live,
    Recent,
    Dns,
}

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
                id: "chatgpt",
                name: "ChatGPT",
                badge: "AI",
                url: "https://chatgpt.com",
                status: ServiceProbeStatus::Idle,
                generation: 0,
            },
            Self {
                id: "apple",
                name: "Apple",
                badge: "AP",
                url: "https://captive.apple.com/hotspot-detect.html",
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

pub struct AppStore {
    pub backend: Option<Arc<dyn CoreBackend>>,
    pub discovered_endpoints: Vec<DiscoveredEndpoint>,
    pub active_endpoint: Option<CoreEndpoint>,
    pub capabilities: BackendCapabilities,
    pub health: EndpointHealth,
    pub version: Option<CoreVersion>,
    pub core_config: CoreConfig,
    pub traffic_history: TrafficHistory,
    pub latest_traffic: TrafficSample,
    pub latest_memory: MemorySample,
    pub connection_summary: ConnectionSummary,
    pub proxies: ProxiesSnapshot,
    pub proxy_providers: Vec<ProxyProvider>,
    pub selected_proxy_group: Option<String>,
    pub testing_groups: HashSet<String>,
    pub streaming_testing_groups: HashSet<String>,
    pub testing_nodes: HashSet<String>,
    pub refreshing_snapshot: bool,
    pub refreshing_proxy_providers: HashSet<String>,
    pub group_delay_gen: HashMap<String, u64>,
    pub node_delay_gen: HashMap<String, u64>,
    pub preferences: Preferences,
    preference_revision: std::cell::Cell<u64>,
    saved_revision: Arc<Mutex<u64>>,
    pub paths: AppPaths,
    pub nav_page: NavPage,
    pub sidebar_collapsed: bool,
    pub command_palette_open: bool,
    pub window_open: bool,
    pub tray_available: bool,
    pub last_error: Option<String>,
    pub active_streams: Vec<AbortOnDropHandle>,
    pub current_stream_plan: StreamPlan,
    // Stage 3: Connections, Rules, Logs
    pub connections_tracker: ConnectionsTracker,
    pub connections_rows: Vec<ConnectionRow>,
    pub connections_status_filter: ConnectionStatusFilter,
    pub connections_search: String,
    pub connections_sort: Vec<(ConnectionSortColumn, SortDirection)>,
    pub selected_connection_id: Option<String>,
    pub connections_total_up: u64,
    pub connections_total_down: u64,
    pub connections_active_count: usize,
    pub connections_closed_count: usize,
    pub connections_debounce_handle: Option<AbortOnDropHandle>,
    pub rules: Arc<Vec<RuleEntry>>,
    pub filtered_rule_indices: Arc<Vec<usize>>,
    pub rules_search: String,
    pub rule_providers: Vec<RuleProvider>,
    pub refreshing_rule_providers: HashSet<String>,
    pub refreshing_rules: bool,
    pub rules_providers_expanded: bool,
    pub rules_debounce_handle: Option<AbortOnDropHandle>,
    pub log_buffer: LogBuffer,
    pub log_level: LogLevel,
    pub log_search: String,
    pub log_paused: bool,
    pub log_paused_entries: Vec<LogEntry>,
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
    pub geodb_statuses: Vec<GeoDbFileStatus>,
    pub subscription_busy: bool,
    pub geodb_busy: bool,
    pub managed_core_status: Option<String>,
    pub managed_backend: Option<Arc<ManagedCoreBackend>>,
    pub managed_exit_watcher: Option<AbortOnDropHandle>,
    pub core_download_busy: bool,
    pub core_download_status: Option<String>,
    pub sysproxy_busy: bool,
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
    pub service_probes: Vec<ServiceProbeEntry>,
    pub home_activity_tab: HomeActivityTab,
    pub telemetry_epoch: u64,
}

impl AppStore {
    pub fn new(preferences: Preferences, paths: AppPaths) -> Self {
        let sidebar_collapsed = preferences.sidebar_collapsed;
        let log_level = preferences.managed_log_level;
        let initial_routing_mode = preferences.routing_mode;
        let selected_proxy_group = preferences.selected_proxy_group.clone();
        let profile_index = ProfileIndex::load_or_default(&paths.profiles_file());
        let selected_profile_id = profile_index
            .active_profile_id
            .clone()
            .or_else(|| profile_index.profiles.first().map(|p| p.id.clone()));
        let profiles_tab = if profile_index.profiles.is_empty() {
            ProfilesTab::Endpoints
        } else {
            ProfilesTab::Managed
        };
        let geodb_statuses = GeoDbManager::new(paths.clone()).statuses();
        let mut core_config = CoreConfig::default();
        core_config.mode = initial_routing_mode;
        Self {
            backend: None,
            discovered_endpoints: Vec::new(),
            active_endpoint: None,
            capabilities: BackendCapabilities::default(),
            health: EndpointHealth::Disconnected,
            version: None,
            core_config,
            traffic_history: TrafficHistory::default(),
            latest_traffic: TrafficSample::default(),
            latest_memory: MemorySample::default(),
            connection_summary: ConnectionSummary::default(),
            proxies: ProxiesSnapshot::default(),
            proxy_providers: Vec::new(),
            selected_proxy_group,
            testing_groups: HashSet::new(),
            streaming_testing_groups: HashSet::new(),
            testing_nodes: HashSet::new(),
            refreshing_snapshot: false,
            refreshing_proxy_providers: HashSet::new(),
            group_delay_gen: HashMap::new(),
            node_delay_gen: HashMap::new(),
            preferences,
            preference_revision: Default::default(),
            saved_revision: Default::default(),
            paths,
            nav_page: NavPage::Home,
            sidebar_collapsed,
            command_palette_open: false,
            window_open: false,
            tray_available: true,
            last_error: None,
            active_streams: Vec::new(),
            current_stream_plan: StreamPlan::default(),
            connections_tracker: ConnectionsTracker::new(),
            connections_rows: Vec::new(),
            connections_status_filter: ConnectionStatusFilter::Active,
            connections_search: String::new(),
            connections_sort: Vec::new(),
            selected_connection_id: None,
            connections_total_up: 0,
            connections_total_down: 0,
            connections_active_count: 0,
            connections_closed_count: 0,
            connections_debounce_handle: None,
            rules: Arc::new(Vec::new()),
            filtered_rule_indices: Arc::new(Vec::new()),
            rules_search: String::new(),
            rule_providers: Vec::new(),
            refreshing_rule_providers: HashSet::new(),
            refreshing_rules: false,
            rules_providers_expanded: true,
            rules_debounce_handle: None,
            log_buffer: LogBuffer::default(),
            log_level,
            log_search: String::new(),
            log_paused: false,
            log_paused_entries: Vec::new(),
            logs_copied_feedback: false,
            profile_index,
            selected_profile_id,
            editing_target: None,
            editing_language: "yaml",
            editing_content: String::new(),
            editing_revision: 0,
            profiles_tab,
            show_diff_preview: false,
            last_pipeline_outcome: None,
            last_diff_preview: None,
            diff_revision: 0,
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
            geodb_statuses,
            subscription_busy: false,
            geodb_busy: false,
            managed_core_status: None,
            managed_backend: None,
            managed_exit_watcher: None,
            core_download_busy: false,
            core_download_status: None,
            sysproxy_busy: false,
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
            service_probes: ServiceProbeEntry::default_probes(),
            home_activity_tab: HomeActivityTab::Live,
            telemetry_epoch: 0,
        }
    }

    pub fn new_with_backend(
        preferences: Preferences,
        paths: AppPaths,
        backend: Arc<dyn CoreBackend>,
    ) -> Self {
        let mut store = Self::new(preferences, paths);
        store.capabilities = backend.capabilities();
        store.active_endpoint = backend.endpoint().cloned();
        store.health = EndpointHealth::Connected;
        store.connected_since = Some(Instant::now());
        store.backend = Some(backend);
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
        // The previous core's snapshot can outlive a managed backend switch.
        self.tun_enabled
            || (!self.capabilities.can_control_tun
                && self.core_config.tun.as_ref().is_some_and(|t| t.enable))
    }

    pub fn tray_snapshot(&self) -> TraySnapshot {
        let selector_groups = self
            .proxies
            .groups
            .iter()
            .filter(|g| !g.hidden && g.is_selector() && g.name != "GLOBAL")
            .take(8)
            .map(|g| (g.name.clone(), g.now.clone(), g.all.iter().take(40).cloned().collect()))
            .collect();
        let connected = matches!(self.health, EndpointHealth::Connected);
        let active_outbound = if connected {
            let (_, chain, _) = self.active_outbound_chain();
            match chain.as_slice() {
                [] => None,
                [single] => Some(single.clone()),
                [first, .., last] => Some(format!("{first} → {last}")),
            }
        } else {
            None
        };
        let mixed_port = if self.core_config.mixed_port > 0 {
            self.core_config.mixed_port
        } else if self.capabilities.is_managed {
            self.preferences.managed_mixed_port
        } else {
            0
        };
        TraySnapshot {
            routing_mode: self.core_config.mode,
            capabilities: self.capabilities,
            connected,
            is_reconnecting: matches!(self.health, EndpointHealth::Reconnecting),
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
            connected: matches!(self.health, EndpointHealth::Connected),
            is_managed: self.capabilities.is_managed,
            routing_mode: self.core_config.mode,
            can_control_sysproxy: self.capabilities.can_control_sysproxy,
            sysproxy_enabled: self.sysproxy_enabled,
            can_control_tun: self.capabilities.can_control_tun,
            tun_enabled: self.effective_tun_enabled(),
        }
    }

    pub fn notify_tray(&self, cx: &App) {
        crate::app_menu::sync_app_menus_if_changed(self.app_menu_snapshot(), cx);
        if let Some(tray) = cx.try_global::<GlobalTray>() {
            if let Ok(mut guard) = tray.0.lock() {
                guard.update_menu_if_changed(self.tray_snapshot());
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
        self.connections_debounce_handle = None;
        self.rules_debounce_handle = None;
        self.last_diff_preview = None;
        self.last_pipeline_outcome = None;

        self.connections_tracker.clear_and_shrink();
        self.connections_rows.clear();
        self.connections_rows.shrink_to_fit();
        self.connections_active_count = 0;
        self.connections_closed_count = 0;
        self.selected_connection_id = None;

        self.rules = Arc::new(Vec::new());
        self.filtered_rule_indices = Arc::new(Vec::new());

        self.log_buffer.clear_and_shrink();
        self.log_paused_entries.clear();
        self.log_paused_entries.shrink_to_fit();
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
        if !open {
            self.command_palette_open = false;
            self.sync_streams(cx);
            self.trim_caches_for_lightweight_mode();
        } else {
            self.sync_streams(cx);
            self.app_memory_bytes = crate::platform::current_process_rss_bytes();
            if self.backend.is_some() && matches!(self.health, EndpointHealth::Connected) {
                self.refresh_all_snapshot(cx);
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
        self.sync_streams(cx);
        if page == NavPage::Rules && self.rules.is_empty() {
            self.refresh_rules_and_providers(cx);
        }
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.set_sidebar_collapsed(!self.sidebar_collapsed, cx);
    }

    pub fn set_sidebar_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        if self.sidebar_collapsed == collapsed {
            return;
        }
        self.sidebar_collapsed = collapsed;
        self.preferences.sidebar_collapsed = collapsed;
        self.save_preferences();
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

    pub fn set_home_activity_tab(&mut self, tab: HomeActivityTab, cx: &mut Context<Self>) {
        if self.home_activity_tab != tab {
            self.home_activity_tab = tab;
            cx.notify();
        }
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

    pub fn set_proxy_view_mode(&mut self, mode: ProxyViewMode, cx: &mut Context<Self>) {
        self.preferences.proxy_view_mode = mode;
        self.save_preferences();
        cx.notify();
    }

    pub fn set_proxy_sort_mode(&mut self, mode: ProxySortMode, cx: &mut Context<Self>) {
        self.preferences.proxy_sort_mode = mode;
        self.save_preferences();
        cx.notify();
    }

    pub fn toggle_hide_unavailable(&mut self, cx: &mut Context<Self>) {
        self.preferences.hide_unavailable_proxies = !self.preferences.hide_unavailable_proxies;
        self.save_preferences();
        cx.notify();
    }

    pub fn toggle_pin_group(&mut self, group: String, cx: &mut Context<Self>) {
        if let Some(pos) = self
            .preferences
            .pinned_proxy_groups
            .iter()
            .position(|g| g == &group)
        {
            self.preferences.pinned_proxy_groups.remove(pos);
        } else {
            if self.preferences.pinned_proxy_groups.len() >= 2 {
                self.preferences.pinned_proxy_groups.remove(0);
            }
            self.preferences.pinned_proxy_groups.push(group);
        }
        self.save_preferences();
        cx.notify();
    }

    pub fn ordered_proxy_groups(&self) -> Vec<&ProxyGroup> {
        let mut groups: Vec<_> = self.proxies.groups.iter().filter(|g| !g.hidden).collect();
        let positions: HashMap<_, _> = self
            .preferences
            .proxy_group_order
            .iter()
            .enumerate()
            .map(|(index, name)| (name.as_str(), index))
            .collect();
        groups.sort_by_key(|group| {
            (
                group.name == "GLOBAL",
                positions
                    .get(group.name.as_str())
                    .copied()
                    .unwrap_or(usize::MAX),
            )
        });
        groups
    }

    pub fn reorder_proxy_group(
        &mut self,
        source: &str,
        target: &str,
        selectors_only: bool,
        cx: &mut Context<Self>,
    ) {
        let mut order: Vec<_> = self
            .ordered_proxy_groups()
            .into_iter()
            .filter(|group| group.name != "GLOBAL")
            .collect();
        let (Some(from), Some(to)) = (
            order.iter().position(|group| group.name == source),
            order.iter().position(|group| group.name == target),
        ) else {
            return;
        };
        if from == to {
            return;
        }

        let group = order.remove(from);
        order.insert(to, group);
        if selectors_only {
            // The dashboard's first selector is also the default on the Proxies page.
            if let Some(first_selector) = order.iter().position(|group| group.is_selector()) {
                order[..=first_selector].rotate_right(1);
            }
        }
        let mut order: Vec<_> = order.into_iter().map(|group| group.name.clone()).collect();
        self.selected_proxy_group = order.first().cloned();
        // Retain choices for groups absent from the current snapshot.
        self.preferences
            .proxy_group_order
            .retain(|name| !order.contains(name));
        order.append(&mut self.preferences.proxy_group_order);
        self.preferences.proxy_group_order = order;
        self.save_preferences();
        cx.notify();
    }

    pub fn discover_and_connect(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let saved_endpoints = self.preferences.endpoints.clone();
        let preferred_id = self.preferences.active_endpoint_id.clone();
        let (tx, rx) = async_channel::bounded(1);

        bridge.spawn(async move {
            let discovered = discover_local_endpoints(&saved_endpoints).await;
            let _ = tx.send(discovered).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(discovered) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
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
                        store.active_endpoint = Some(auth_ep);
                        store.health = EndpointHealth::RequiresSecret;
                        cx.notify();
                    } else {
                        store.health = EndpointHealth::Disconnected;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn reset_runtime_telemetry(&mut self) {
        self.telemetry_epoch = self.telemetry_epoch.wrapping_add(1);
        self.version = None;
        self.core_config = CoreConfig {
            mode: self.preferences.routing_mode,
            ..Default::default()
        };
        self.tun_enabled = false;
        self.traffic_history.clear();
        self.latest_traffic = TrafficSample::default();
        self.latest_memory = MemorySample::default();
        self.peak_up_bps = 0;
        self.peak_down_bps = 0;
        self.connected_since = None;
        self.exit_ip = None;
        self.exit_ip_loading = false;
        self.exit_ip_failed = false;
        self.connection_summary = ConnectionSummary::default();
        self.connections_tracker.clear();
        self.connections_rows.clear();
        self.connections_active_count = 0;
        self.connections_closed_count = 0;
        self.connections_total_up = 0;
        self.connections_total_down = 0;
        self.selected_connection_id = None;
        self.proxies = ProxiesSnapshot::default();
        self.proxy_providers.clear();
        self.selected_proxy_group = self.preferences.selected_proxy_group.clone();
        self.testing_groups.clear();
        self.streaming_testing_groups.clear();
        self.testing_nodes.clear();
        self.refreshing_snapshot = false;
        self.refreshing_proxy_providers.clear();
        self.group_delay_gen.clear();
        self.node_delay_gen.clear();
        self.rules = Arc::new(Vec::new());
        self.filtered_rule_indices = Arc::new(Vec::new());
        self.rule_providers.clear();
        self.refreshing_rule_providers.clear();
        self.refreshing_rules = false;
        for probe in &mut self.service_probes {
            probe.status = ServiceProbeStatus::Idle;
        }
    }

    pub fn connect_endpoint(&mut self, endpoint: CoreEndpoint, cx: &mut Context<Self>) {
        match ExternalCoreBackend::new(endpoint.clone()) {
            Ok(backend) => {
                self.reset_runtime_telemetry();
                let backend: Arc<dyn CoreBackend> = Arc::new(backend);
                self.capabilities = backend.capabilities();
                self.active_endpoint = Some(endpoint.clone());
                self.backend = Some(backend);
                self.health = EndpointHealth::Reconnecting;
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
                self.health = EndpointHealth::Error(err.to_string());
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

    pub fn refresh_all_snapshot(&mut self, cx: &mut Context<Self>) {
        if self.collision_recheck_running
            && self.collision_report.is_some()
            && self.managed_backend.is_none()
        {
            self.check_managed_collisions(cx);
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };

        self.refreshing_snapshot = true;
        cx.notify();

        let epoch = self.telemetry_epoch;
        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let ver = backend.get_version().await;
            let cfg = backend.get_configs().await;
            let proxies = backend.get_proxies().await;
            let providers = backend.get_proxy_providers().await;
            let conns = backend.get_connections().await;
            let _ = tx.send((ver, cfg, proxies, providers, conns)).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok((ver, cfg, proxies, providers, conns)) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    store.refreshing_snapshot = false;
                    match ver {
                        Ok(v) => {
                            store.version = Some(v);
                            if !matches!(store.health, EndpointHealth::Connected) {
                                store.last_error = None;
                            }
                            store.health = EndpointHealth::Connected;
                        }
                        Err(CoreError::Unauthorized) => {
                            store.health = EndpointHealth::RequiresSecret;
                            store.last_error = Some("401 Unauthorized".into());
                        }
                        Err(err) => {
                            store.health = EndpointHealth::Error(err.to_string());
                            store.last_error = Some(err.to_string());
                        }
                    }
                    if let Ok(c) = cfg {
                        store.core_config = c;
                        store.check_and_log_proxy_env_conflicts(false, cx);
                    }
                    if let Ok(p) = proxies {
                        store.proxies = p;
                        if store
                            .selected_proxy_group
                            .as_ref()
                            .is_none_or(|sel| {
                                !store.proxies.groups.iter().any(|g| !g.hidden && &g.name == sel)
                            })
                        {
                            store.selected_proxy_group = store
                                .ordered_proxy_groups()
                                .first()
                                .map(|g| g.name.clone());
                        }
                    }
                    if let Ok(prov) = providers {
                        store.proxy_providers = prov;
                    }
                    if let Ok(c) = conns {
                        store.ingest_connections_snapshot(c);
                    }
                    let should_probe = store.proxies.groups.iter().any(|g| !g.hidden)
                        && store
                            .service_probes
                            .iter()
                            .all(|p| p.status == ServiceProbeStatus::Idle);
                    if should_probe {
                        store.probe_service_statuses(cx);
                    }
                    if store.exit_ip.is_none() && !store.exit_ip_loading {
                        store.refresh_exit_ip(cx);
                    }
                    store.notify_tray(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn sync_streams(&mut self, cx: &mut Context<Self>) {
        let plan = StreamPlan::for_mode(self.stream_view_mode());
        self.current_stream_plan = plan;
        self.active_streams.clear();

        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };

        let epoch = self.telemetry_epoch;
        if plan.traffic_ws {
            let b = backend.clone();
            let (tx, rx) = async_channel::bounded::<TrafficSample>(16);
            let handle = bridge.spawn_cancellable(async move {
                let mut stream = b.subscribe_traffic();
                while let Some(item) = stream.next().await {
                    if let Ok(sample) = item {
                        if tx.send(sample).await.is_err() {
                            break;
                        }
                    }
                }
            });
            self.active_streams.push(handle);

            cx.spawn(async move |this, cx| {
                while let Ok(sample) = rx.recv().await {
                    let mut stale = false;
                    let ok = this.update(cx, |store, cx| {
                        if store.telemetry_epoch != epoch {
                            stale = true;
                            return;
                        }
                        store.latest_traffic = sample;
                        store.peak_up_bps = store.peak_up_bps.max(sample.up);
                        store.peak_down_bps = store.peak_down_bps.max(sample.down);
                        store.connected_since.get_or_insert_with(Instant::now);
                        store.traffic_history.push(sample);
                        store.health = EndpointHealth::Connected;
                        store.notify_tray(cx);
                        cx.notify();
                    });
                    if ok.is_err() || stale {
                        break;
                    }
                }
            })
            .detach();
        }

        if plan.memory_ws {
            let b = backend.clone();
            let (tx, rx) = async_channel::bounded::<MemorySample>(8);
            let handle = bridge.spawn_cancellable(async move {
                let mut stream = b.subscribe_memory();
                while let Some(item) = stream.next().await {
                    if let Ok(sample) = item {
                        if tx.send(sample).await.is_err() {
                            break;
                        }
                    }
                }
            });
            self.active_streams.push(handle);

            cx.spawn(async move |this, cx| {
                while let Ok(sample) = rx.recv().await {
                    let mut stale = false;
                    if this
                        .update(cx, |store, cx| {
                            if store.telemetry_epoch != epoch {
                                stale = true;
                                return;
                            }
                            store.latest_memory = sample;
                            store.app_memory_bytes = crate::platform::current_process_rss_bytes();
                            cx.notify();
                        })
                        .is_err()
                        || stale
                    {
                        break;
                    }
                }
            })
            .detach();
        }

        if plan.home_connections_poll_3s {
            let b = backend.clone();
            let (tx, rx) = async_channel::bounded::<ConnectionSnapshot>(4);
            let handle = bridge.spawn_cancellable(async move {
                loop {
                    if let Ok(snap) = b.get_connections().await {
                        if tx.send(snap).await.is_err() {
                            break;
                        }
                    }
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
            });
            self.active_streams.push(handle);

            cx.spawn(async move |this, cx| {
                while let Ok(snap) = rx.recv().await {
                    let mut stale = false;
                    if this
                        .update(cx, |store, cx| {
                            if store.telemetry_epoch != epoch {
                                stale = true;
                                return;
                            }
                            store.ingest_connections_snapshot(snap);
                            cx.notify();
                        })
                        .is_err()
                        || stale
                    {
                        break;
                    }
                }
            })
            .detach();
        }

        if plan.connections_ws {
            let b = backend.clone();
            let (tx, rx) = async_channel::bounded::<ConnectionSnapshot>(4);
            let handle = bridge.spawn_cancellable(async move {
                if let Ok(initial) = b.get_connections().await {
                    let _ = tx.send(initial).await;
                }
                let mut stream = throttle_connections_stream(b.subscribe_connections());
                while let Some(item) = stream.next().await {
                    if let Ok(snap) = item {
                        if tx.send(snap).await.is_err() {
                            break;
                        }
                    }
                }
            });
            self.active_streams.push(handle);

            cx.spawn(async move |this, cx| {
                while let Ok(snap) = rx.recv().await {
                    let mut stale = false;
                    if this
                        .update(cx, |store, cx| {
                            if store.telemetry_epoch != epoch {
                                stale = true;
                                return;
                            }
                            store.ingest_connections_snapshot(snap);
                            cx.notify();
                        })
                        .is_err()
                        || stale
                    {
                        break;
                    }
                }
            })
            .detach();
        }

        if plan.logs_ws {
            let b = backend;
            let level = self.log_level;
            let (tx, rx) = async_channel::bounded::<Vec<LogEntry>>(8);
            let handle = bridge.spawn_cancellable(async move {
                let mut stream = batch_logs_stream(b.subscribe_logs(level));
                while let Some(item) = stream.next().await {
                    if let Ok(batch) = item {
                        if tx.send(batch).await.is_err() {
                            break;
                        }
                    }
                }
            });
            self.active_streams.push(handle);

            cx.spawn(async move |this, cx| {
                while let Ok(batch) = rx.recv().await {
                    let mut stale = false;
                    if this
                        .update(cx, |store, cx| {
                            if store.telemetry_epoch != epoch {
                                stale = true;
                                return;
                            }
                            store.ingest_log_batch(batch);
                            cx.notify();
                        })
                        .is_err()
                        || stale
                    {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    pub fn set_routing_mode(&mut self, mode: RoutingMode, cx: &mut Context<Self>) {
        self.core_config.mode = mode;
        self.preferences.routing_mode = mode;
        self.save_preferences();
        self.notify_tray(cx);
        cx.notify();

        let Some(backend) = self.backend.clone() else {
            return;
        };

        let fut_spawn = move || async move {
            backend
                .patch_configs(CoreConfigPatch {
                    mode: Some(mode),
                    ..Default::default()
                })
                .await
        };

        if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
            let (tx, rx) = async_channel::bounded(1);
            bridge.spawn(async move {
                let _ = tx.send(fut_spawn().await).await;
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Err(err)) = rx.recv().await {
                    let _ = this.update(cx, |store, cx| {
                        store.last_error = Some(err.to_string());
                        cx.notify();
                    });
                }
            })
            .detach();
        } else {
            cx.spawn(async move |this, cx| {
                if let Err(err) = fut_spawn().await {
                    let _ = this.update(cx, |store, cx| {
                        store.last_error = Some(err.to_string());
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    pub fn select_proxy(&mut self, group: String, node: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if let Some(g) = self.proxies.groups.iter_mut().find(|g| g.name == group) {
            g.now = node.clone();
            g.delay = self.proxies.nodes.get(&node).and_then(|n| n.delay);
        }
        self.preferences
            .selected_proxies
            .insert(group.clone(), node.clone());
        self.save_preferences();
        self.proxies.recompute_group_delays();
        self.notify_tray(cx);
        cx.notify();

        let g_c = group.clone();
        let n_c = node.clone();
        if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
            let (tx, rx) = async_channel::bounded(1);
            bridge.spawn(async move {
                let _ = tx.send(backend.select_proxy(g_c, n_c).await).await;
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Err(err)) = rx.recv().await {
                    let _ = this.update(cx, |store, cx| {
                        store.last_error = Some(err.to_string());
                        cx.notify();
                    });
                }
            })
            .detach();
        } else {
            cx.spawn(async move |this, cx| {
                if let Err(err) = backend.select_proxy(g_c, n_c).await {
                    let _ = this.update(cx, |store, cx| {
                        store.last_error = Some(err.to_string());
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    pub fn is_proxy_delay_testable(name: &str) -> bool {
        let trimmed = name.trim();
        !trimmed.is_empty()
            && !trimmed.eq_ignore_ascii_case("REJECT")
            && !trimmed.eq_ignore_ascii_case("REJECT-DROP")
            && !rclash_core::formatting::is_info_pseudo_node(trimmed)
    }

    pub fn is_node_testing(&self, group_name: &str, node_name: &str) -> bool {
        self.testing_nodes.contains(node_name)
            || (self.testing_groups.contains(group_name)
                && !self.streaming_testing_groups.contains(group_name))
    }

    pub fn is_group_delay_testing(&self, group_name: &str) -> bool {
        self.proxies
            .resolve_group_chain(group_name)
            .iter()
            .any(|n| self.testing_nodes.contains(n))
            || (self.testing_groups.contains(group_name)
                && !self.streaming_testing_groups.contains(group_name))
    }

    pub fn group_delay_generation(&self, group_name: &str) -> u64 {
        let mut gen = self.group_delay_gen.get(group_name).copied().unwrap_or(0);
        for name in self.proxies.resolve_group_chain(group_name) {
            if let Some(&n_gen) = self.node_delay_gen.get(&name) {
                gen = gen.max(n_gen);
            }
        }
        gen
    }

    fn apply_single_node_delay(
        &mut self,
        node_name: &str,
        delay: Option<u32>,
        batch_members: Option<&HashSet<String>>,
    ) {
        if let Some(node) = self.proxies.nodes.get_mut(node_name) {
            node.delay = delay;
            node.alive = delay.is_some();
        }
        let mut updated_leaf: Option<String> = None;
        if let Some(grp) = self.proxies.groups.iter_mut().find(|g| g.name == node_name) {
            grp.delay = delay;
            let chain = self.proxies.resolve_group_chain(node_name);
            if let Some(leaf) = chain.last() {
                if leaf != node_name
                    && batch_members.map_or(true, |m| !m.contains(leaf))
                    && !self.testing_nodes.contains(leaf)
                {
                    if let Some(leaf_node) = self.proxies.nodes.get_mut(leaf) {
                        leaf_node.delay = delay;
                        leaf_node.alive = delay.is_some();
                        updated_leaf = Some(leaf.clone());
                    }
                }
            }
        }
        if let Some(leaf) = updated_leaf {
            let gen = self.node_delay_gen.entry(leaf).or_insert(0);
            *gen = gen.wrapping_add(1);
        }
        let gen = self
            .node_delay_gen
            .entry(node_name.to_string())
            .or_insert(0);
        *gen = gen.wrapping_add(1);
    }

    pub fn test_group_delay(&mut self, group: String, cx: &mut Context<Self>) {
        const GROUP_DELAY_TEST_CONCURRENCY: usize = 24;

        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        if !self.testing_groups.insert(group.clone()) {
            return;
        }

        let url = self.preferences.delay_test_url.clone();
        let timeout_ms = self.preferences.delay_test_timeout_ms;
        let epoch = self.telemetry_epoch;

        let members: Option<Vec<String>> = self
            .proxies
            .groups
            .iter()
            .find(|g| g.name == group)
            .map(|g| g.all.clone())
            .filter(|all| !all.is_empty());

        if let Some(all_members) = members {
            let mut batch_members = HashSet::with_capacity(all_members.len());
            let mut nodes_to_test = Vec::with_capacity(all_members.len());
            for member in all_members {
                batch_members.insert(member.clone());
                if self.testing_nodes.insert(member.clone()) {
                    nodes_to_test.push(member);
                }
            }
            if nodes_to_test.is_empty() {
                self.testing_groups.remove(&group);
                return;
            }
            self.streaming_testing_groups.insert(group.clone());
            cx.notify();

            let (tx, rx) = async_channel::unbounded::<(String, Result<u32, CoreError>)>();
            bridge.spawn(async move {
                futures::stream::iter(nodes_to_test)
                    .for_each_concurrent(Some(GROUP_DELAY_TEST_CONCURRENCY), |node_name| {
                        let backend = backend.clone();
                        let url = url.clone();
                        let tx = tx.clone();
                        async move {
                            if tx.is_closed() {
                                return;
                            }
                            let res = backend
                                .test_proxy_delay(node_name.clone(), url, timeout_ms)
                                .await;
                            let _ = tx.send((node_name, res)).await;
                        }
                    })
                    .await;
            });

            cx.spawn(async move |this, cx| {
                let mut any_succeeded = false;
                let mut first_fatal_err: Option<String> = None;

                while let Ok(first) = rx.recv().await {
                    let mut batch = vec![first];
                    while let Ok(next) = rx.try_recv() {
                        batch.push(next);
                    }

                    let keep_going = this
                        .update(cx, |store, cx| {
                            if store.telemetry_epoch != epoch {
                                return false;
                            }
                            for (name, node_res) in batch {
                                store.testing_nodes.remove(&name);
                                match node_res {
                                    Ok(ms) => {
                                        any_succeeded = true;
                                        let delay = if ms > 0 { Some(ms) } else { None };
                                        store.apply_single_node_delay(
                                            &name,
                                            delay,
                                            Some(&batch_members),
                                        );
                                    }
                                    Err(err) => {
                                        if matches!(
                                            err,
                                            CoreError::Unauthorized | CoreError::Transport(_)
                                        ) && first_fatal_err.is_none()
                                        {
                                            first_fatal_err = Some(err.to_string());
                                        }
                                        store.apply_single_node_delay(
                                            &name,
                                            None,
                                            Some(&batch_members),
                                        );
                                    }
                                }
                            }
                            store.proxies.recompute_group_delays();
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);

                    if !keep_going {
                        return;
                    }
                }

                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    store.testing_groups.remove(&group);
                    store.streaming_testing_groups.remove(&group);
                    if !any_succeeded {
                        if let Some(err) = first_fatal_err {
                            store.last_error = Some(err);
                        }
                    }
                    let gen = store.group_delay_gen.entry(group.clone()).or_insert(0);
                    *gen = gen.wrapping_add(1);
                    cx.notify();
                });
            })
            .detach();
            return;
        }

        cx.notify();
        let clash_rs =
            self.capabilities.is_managed && self.preferences.core_engine == CoreEngine::ClashRs;
        let group_name = group.clone();
        let (tx, rx) = async_channel::bounded(1);

        bridge.spawn(async move {
            let res = backend
                .test_group_delay(group_name.clone(), url, timeout_ms)
                .await;
            // ClashRS records every member's result in /proxies, but returns only
            // the group's latency or its selected node's timeout from /group/{name}/delay.
            let read_history = match &res {
                Ok(delays) => delays.len() == 1 && delays.contains_key(&group_name),
                Err(CoreError::HttpStatus { status: 400, body }) if clash_rs => {
                    let message = body.trim();
                    matches!(
                        message,
                        "URL test timeout"
                            | "deadline has elapsed"
                            | "HTTP handshake timed out"
                            | "HTTPS handshake timed out"
                    ) || message.starts_with("timeout for ")
                }
                Err(_) => false,
            };
            let res = if read_history {
                backend
                    .get_proxies()
                    .await
                    .map(|snapshot| (Default::default(), Some(snapshot)))
            } else {
                res.map(|delays| (delays, None))
            };
            let _ = tx.send(res).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    store.testing_groups.remove(&group);
                    match res {
                        Ok((_, Some(snapshot))) => store.proxies = snapshot,
                        Ok((delays, None)) => {
                            for (name, delay) in delays {
                                if let Some(node) = store.proxies.nodes.get_mut(&name) {
                                    node.delay = if delay > 0 { Some(delay) } else { None };
                                }
                                let gen = store.node_delay_gen.entry(name).or_insert(0);
                                *gen = gen.wrapping_add(1);
                            }
                            store.proxies.recompute_group_delays();
                        }
                        Err(err) => {
                            store.last_error = Some(err.to_string());
                        }
                    }
                    let gen = store.group_delay_gen.entry(group.clone()).or_insert(0);
                    *gen = gen.wrapping_add(1);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn test_single_proxy_delay(&mut self, node_name: String, cx: &mut Context<Self>) {
        if !Self::is_proxy_delay_testable(&node_name) {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        if !self.testing_nodes.insert(node_name.clone()) {
            return;
        }
        cx.notify();

        let is_group = self.proxies.groups.iter().any(|g| g.name == node_name);
        let leaf_fallback = if is_group {
            self.proxies
                .resolve_group_chain(&node_name)
                .into_iter()
                .last()
                .filter(|l| l != &node_name && Self::is_proxy_delay_testable(l))
        } else {
            None
        };

        let url = self.preferences.delay_test_url.clone();
        let timeout_ms = self.preferences.delay_test_timeout_ms;
        let epoch = self.telemetry_epoch;
        let node_c = node_name.clone();
        let (tx, rx) = async_channel::bounded(1);

        bridge.spawn(async move {
            let mut res = backend
                .test_proxy_delay(node_c, url.clone(), timeout_ms)
                .await;
            if let (Err(CoreError::HttpStatus { status, .. }), Some(leaf)) = (&res, leaf_fallback) {
                if matches!(*status, 400 | 404 | 501) {
                    res = backend.test_proxy_delay(leaf, url, timeout_ms).await;
                }
            }
            let _ = tx.send(res).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    store.testing_nodes.remove(&node_name);
                    let delay = match res {
                        Ok(ms) if ms > 0 => Some(ms),
                        Ok(_) => None,
                        Err(err) => {
                            if matches!(err, CoreError::Unauthorized | CoreError::Transport(_)) {
                                store.last_error = Some(err.to_string());
                            }
                            None
                        }
                    };
                    store.apply_single_node_delay(&node_name, delay, None);
                    store.proxies.recompute_group_delays();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn primary_outbound_group_name(&self) -> Option<String> {
        match self.core_config.mode {
            RoutingMode::Direct => None,
            RoutingMode::Global => self
                .proxies
                .groups
                .iter()
                .find(|g| g.name == "GLOBAL")
                .or_else(|| self.proxies.groups.iter().find(|g| !g.hidden))
                .map(|g| g.name.clone()),
            RoutingMode::Rule => {
                if let Some(match_target) = self
                    .rules
                    .iter()
                    .find(|r| {
                        r.rule_type.eq_ignore_ascii_case("Match")
                            || r.rule_type.eq_ignore_ascii_case("Final")
                    })
                    .map(|r| r.proxy.as_str())
                    .filter(|proxy| self.proxies.groups.iter().any(|g| g.name == *proxy))
                {
                    return Some(match_target.to_string());
                }
                if let Some(pinned) = self
                    .preferences
                    .pinned_proxy_groups
                    .iter()
                    .find(|pin| self.proxies.groups.iter().any(|g| &g.name == *pin))
                {
                    return Some(pinned.clone());
                }
                self.proxies
                    .groups
                    .iter()
                    .find(|g| !g.hidden && g.is_selector() && g.name != "GLOBAL")
                    .or_else(|| self.proxies.groups.iter().find(|g| !g.hidden))
                    .map(|g| g.name.clone())
            }
        }
    }

    pub fn active_outbound_chain(&self) -> (Option<String>, Vec<String>, Option<u32>) {
        let Some(group) = self.primary_outbound_group_name() else {
            return (None, Vec::new(), None);
        };
        let chain = self.proxies.resolve_group_chain(&group);
        let delay = self.proxies.resolve_node_delay(&group);
        (Some(group), chain, delay)
    }

    pub fn select_proxy_group(&mut self, group_name: String, cx: &mut Context<Self>) {
        self.selected_proxy_group = Some(group_name.clone());
        self.preferences.selected_proxy_group = Some(group_name);
        self.save_preferences();
        cx.notify();
    }

    pub fn open_proxy_group(&mut self, group_name: String, cx: &mut Context<Self>) {
        self.selected_proxy_group = Some(group_name.clone());
        self.preferences.selected_proxy_group = Some(group_name);
        self.nav_page = NavPage::Proxies;
        self.save_preferences();
        cx.notify();
    }

    fn local_proxy_addr(&self) -> Option<String> {
        let is_local = self.capabilities.is_managed
            || self
                .active_endpoint
                .as_ref()
                .is_some_and(|ep| !ep.transport.is_remote());
        if !is_local {
            return None;
        }
        let port = if self.core_config.mixed_port > 0 {
            self.core_config.mixed_port
        } else if self.capabilities.is_managed {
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

    pub fn refresh_proxy_provider(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        self.refreshing_proxy_providers.insert(name.clone());
        cx.notify();
        let n_c = name.clone();
        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let res = backend.refresh_proxy_provider(n_c).await;
            let _ = tx.send(res).await;
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.refreshing_proxy_providers.remove(&name);
                    if res.is_ok() {
                        store.refresh_all_snapshot(cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn ingest_connections_snapshot(&mut self, snap: ConnectionSnapshot) {
        self.connection_summary = ConnectionSummary::from(&snap);
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.connections_tracker.ingest(snap, now_secs);
        self.connections_total_up = self.connections_tracker.upload_total;
        self.connections_total_down = self.connections_tracker.download_total;
        self.connections_active_count = self.connections_tracker.active_count();
        self.connections_closed_count = self.connections_tracker.closed_count();
        self.recompute_connection_rows();
    }

    pub fn recompute_connection_rows(&mut self) {
        self.connections_rows = self.connections_tracker.filter_and_sort(
            self.connections_status_filter,
            &self.connections_search,
            &self.connections_sort,
        );
    }

    pub fn set_connections_filter(
        &mut self,
        filter: ConnectionStatusFilter,
        cx: &mut Context<Self>,
    ) {
        if self.connections_status_filter != filter {
            self.connections_status_filter = filter;
            self.recompute_connection_rows();
            cx.notify();
        }
    }

    pub fn set_connections_sort(
        &mut self,
        sort: Vec<(ConnectionSortColumn, SortDirection)>,
        cx: &mut Context<Self>,
    ) {
        self.connections_sort = sort;
        self.recompute_connection_rows();
        cx.notify();
    }

    pub fn select_connection(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.selected_connection_id != id {
            self.selected_connection_id = id;
            cx.notify();
        }
    }

    pub fn set_connections_search(&mut self, query: String, cx: &mut Context<Self>) {
        if self.connections_search == query {
            return;
        }
        self.connections_search = query;
        if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
            let (tx, rx) = async_channel::bounded::<()>(1);
            self.connections_debounce_handle = Some(bridge.spawn_cancellable(async move {
                tokio::time::sleep(Duration::from_millis(SEARCH_DEBOUNCE_MS)).await;
                let _ = tx.send(()).await;
            }));
            cx.spawn(async move |this, cx| {
                if rx.recv().await.is_ok() {
                    let _ = this.update(cx, |store, cx| {
                        store.recompute_connection_rows();
                        cx.notify();
                    });
                }
            })
            .detach();
        } else {
            self.recompute_connection_rows();
            cx.notify();
        }
    }

    pub fn close_connection(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if self.selected_connection_id.as_deref() == Some(id.as_str()) {
            self.selected_connection_id = None;
        }
        if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
            let (tx, rx) = async_channel::bounded(1);
            bridge.spawn(async move {
                let res = backend.close_connection(id).await;
                let _ = tx.send(res).await;
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(())) = rx.recv().await {
                    let _ = this.update(cx, |store, cx| {
                        if let Some(b) = store.backend.clone() {
                            if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
                                let (tx2, rx2) = async_channel::bounded(1);
                                bridge.spawn(async move {
                                    if let Ok(snap) = b.get_connections().await {
                                        let _ = tx2.send(snap).await;
                                    }
                                });
                                cx.spawn(async move |this2, cx| {
                                    if let Ok(snap) = rx2.recv().await {
                                        let _ = this2.update(cx, |s, cx| {
                                            s.ingest_connections_snapshot(snap);
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                            }
                        }
                    });
                }
            })
            .detach();
        } else {
            cx.spawn(async move |_, _| {
                let _ = backend.close_connection(id).await;
            })
            .detach();
        }
    }

    pub fn close_all_connections(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        self.selected_connection_id = None;
        if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
            let (tx, rx) = async_channel::bounded(1);
            bridge.spawn(async move {
                let res = backend.close_all_connections().await;
                let _ = tx.send(res).await;
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(())) = rx.recv().await {
                    let _ = this.update(cx, |store, cx| {
                        store.ingest_connections_snapshot(ConnectionSnapshot::default());
                        cx.notify();
                    });
                }
            })
            .detach();
        } else {
            cx.spawn(async move |this, cx| {
                if backend.close_all_connections().await.is_ok() {
                    let _ = this.update(cx, |store, cx| {
                        store.ingest_connections_snapshot(ConnectionSnapshot::default());
                        cx.notify();
                    });
                }
            })
            .detach();
        }
    }

    pub fn set_rules(&mut self, rules: Vec<RuleEntry>, cx: &mut Context<Self>) {
        let filtered = filter_rules_indices(&rules, &self.rules_search);
        self.rules = Arc::new(rules);
        self.filtered_rule_indices = Arc::new(filtered);
        cx.notify();
    }

    pub fn refresh_rules_and_providers(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        self.refreshing_rules = true;
        cx.notify();
        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let rules = backend.get_rules().await;
            let providers = backend.get_rule_providers().await;
            let _ = tx.send((rules, providers)).await;
        });
        cx.spawn(async move |this, cx| {
            if let Ok((rules_res, prov_res)) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.refreshing_rules = false;
                    if let Ok(rules) = rules_res {
                        let filtered = filter_rules_indices(&rules, &store.rules_search);
                        store.rules = Arc::new(rules);
                        store.filtered_rule_indices = Arc::new(filtered);
                    }
                    if let Ok(provs) = prov_res {
                        store.rule_providers = provs;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn refresh_rule_provider(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        self.refreshing_rule_providers.insert(name.clone());
        cx.notify();
        let n_c = name.clone();
        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let res = backend.refresh_rule_provider(n_c).await;
            let _ = tx.send(res).await;
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.refreshing_rule_providers.remove(&name);
                    if res.is_ok() {
                        store.refresh_rules_and_providers(cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn set_rules_search(&mut self, query: String, cx: &mut Context<Self>) {
        if self.rules_search == query {
            return;
        }
        self.rules_search = query.clone();
        let rules = self.rules.clone();
        if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
            let (tx, rx) = async_channel::bounded::<Vec<usize>>(1);
            self.rules_debounce_handle = Some(bridge.spawn_cancellable(async move {
                tokio::time::sleep(Duration::from_millis(SEARCH_DEBOUNCE_MS)).await;
                let indices = tokio::task::spawn_blocking(move || filter_rules_indices(&rules, &query))
                    .await
                    .unwrap_or_default();
                let _ = tx.send(indices).await;
            }));
            cx.spawn(async move |this, cx| {
                if let Ok(indices) = rx.recv().await {
                    let _ = this.update(cx, |store, cx| {
                        store.filtered_rule_indices = Arc::new(indices);
                        cx.notify();
                    });
                }
            })
            .detach();
        } else {
            self.filtered_rule_indices = Arc::new(filter_rules_indices(&rules, &query));
            cx.notify();
        }
    }

    pub fn ingest_log_batch(&mut self, batch: Vec<LogEntry>) {
        for entry in batch {
            self.log_buffer.push(entry);
        }
    }

    pub fn push_app_log(&mut self, level: LogLevel, message: impl Into<String>) {
        let payload = message.into();
        eprintln!("[rclash][{}] {}", level.as_mihomo_str(), payload);
        let timestamp_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.log_buffer.push(LogEntry {
            level,
            payload,
            timestamp_secs,
        });
    }

    pub fn check_and_log_proxy_env_conflicts(&mut self, force: bool, cx: &mut Context<Self>) {
        let active_mixed_port = if self.core_config.mixed_port > 0 {
            self.core_config.mixed_port
        } else if self.managed_backend.is_some() {
            self.preferences.managed_mixed_port
        } else {
            0
        };
        let tun_enabled = self.effective_tun_enabled();
        if active_mixed_port == 0 && !tun_enabled {
            return;
        }
        let key = (active_mixed_port, tun_enabled);
        if !force && self.last_proxy_env_check_key == Some(key) {
            return;
        }
        self.last_proxy_env_check_key = Some(key);

        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let (tx, rx) = async_channel::bounded::<Option<String>>(1);
        bridge.spawn_blocking(move || {
            let conflicts = detect_proxy_env_conflicts(active_mixed_port, tun_enabled);
            let summary =
                format_proxy_env_conflict_summary(&conflicts, active_mixed_port, tun_enabled);
            let _ = tx.send_blocking(summary);
        });

        cx.spawn(async move |this, cx| {
            if let Ok(summary) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    match summary {
                        Some(msg) => {
                            if store.last_logged_proxy_env_warning.as_deref() != Some(msg.as_str())
                            {
                                store.last_logged_proxy_env_warning = Some(msg.clone());
                                store.push_app_log(LogLevel::Warning, msg);
                                cx.notify();
                            }
                        }
                        None => {
                            if store.last_logged_proxy_env_warning.take().is_some() {
                                store.push_app_log(
                                    LogLevel::Info,
                                    format!(
                                        "CLI proxy env conflict cleared (active port {active_mixed_port}, tun={tun_enabled})."
                                    ),
                                );
                                cx.notify();
                            }
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub fn visible_logs(&self) -> Vec<LogEntry> {
        if self.log_paused {
            let q = self.log_search.trim().to_ascii_lowercase();
            return self
                .log_paused_entries
                .iter()
                .filter(|e| q.is_empty() || e.payload.to_ascii_lowercase().contains(&q))
                .cloned()
                .collect();
        }
        self.log_buffer
            .filtered(self.log_level, &self.log_search)
            .into_iter()
            .cloned()
            .collect()
    }

    pub fn set_log_level(&mut self, level: LogLevel, cx: &mut Context<Self>) {
        if self.log_level != level {
            self.log_level = level;
            self.preferences.managed_log_level = level;
            self.save_preferences();
            if self.nav_page == NavPage::Logs && self.window_open {
                self.sync_streams(cx);
            }
            cx.notify();
        }
    }

    pub fn set_log_search(&mut self, query: String, cx: &mut Context<Self>) {
        if self.log_search != query {
            self.log_search = query;
            self.logs_copied_feedback = false;
            cx.notify();
        }
    }

    pub fn toggle_log_pause(&mut self, cx: &mut Context<Self>) {
        self.log_paused = !self.log_paused;
        if self.log_paused {
            self.log_paused_entries = self
                .log_buffer
                .filtered(self.log_level, "")
                .into_iter()
                .cloned()
                .collect();
        } else {
            self.log_paused_entries.clear();
        }
        cx.notify();
    }

    pub fn clear_logs(&mut self, cx: &mut Context<Self>) {
        self.log_buffer.clear();
        self.log_paused_entries.clear();
        self.logs_copied_feedback = false;
        self.last_proxy_env_check_key = None;
        self.last_logged_proxy_env_warning = None;
        cx.notify();
    }

    pub fn redacted_visible_logs(&self) -> String {
        self.visible_logs()
            .into_iter()
            .map(|e| format!("[{}] {}", e.level.as_mihomo_str().to_uppercase(), redact_secrets(&e.payload)))
            .collect::<Vec<_>>()
            .join("\n")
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

    pub fn set_profiles_tab(&mut self, tab: ProfilesTab, cx: &mut Context<Self>) {
        if self.profiles_tab != tab {
            self.profiles_tab = tab;
            cx.notify();
        }
    }

    pub fn toggle_diff_preview(&mut self, cx: &mut Context<Self>) {
        self.show_diff_preview = !self.show_diff_preview;
        cx.notify();
    }

    pub fn select_profile(&mut self, id: String, cx: &mut Context<Self>) {
        self.selected_profile_id = Some(id.clone());
        self.open_editor_target(EditorTarget::Profile(id), cx);
    }

    pub fn set_active_profile(&mut self, id: String, cx: &mut Context<Self>) {
        let store = ProfileStore::new(self.paths.clone());
        self.profile_index.active_profile_id = Some(id.clone());
        self.selected_profile_id = Some(id.clone());
        let _ = store.save_index(&self.profile_index);
        self.open_editor_target(EditorTarget::Profile(id), cx);
        if self.capabilities.is_managed && self.managed_backend.is_some() {
            self.reload_managed_core_config(cx);
        }
    }

    pub fn create_local_profile(&mut self, name: String, cx: &mut Context<Self>) {
        let store = ProfileStore::new(self.paths.clone());
        let default_yaml = "mixed-port: 7890\nallow-lan: false\nmode: rule\nlog-level: info\nproxies: []\nproxy-groups: []\nrules:\n  - MATCH,DIRECT\n";
        match store.create_local_profile(&mut self.profile_index, name, default_yaml) {
            Ok(prof) => {
                self.profiles_tab = ProfilesTab::Managed;
                self.selected_profile_id = Some(prof.id.clone());
                self.open_editor_target(EditorTarget::Profile(prof.id), cx);
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
                cx.notify();
            }
        }
    }

    pub fn add_override(
        &mut self,
        global: bool,
        name: String,
        kind: OverrideKind,
        cx: &mut Context<Self>,
    ) {
        let store = ProfileStore::new(self.paths.clone());
        let template = match kind {
            OverrideKind::YamlMerge => "prepend-rules:\n  - DOMAIN-SUFFIX,example.com,DIRECT\n",
            OverrideKind::JsScript => "function main(config, profileName) {\n  console.log('override', profileName);\n  return config;\n}\n",
        };
        let res = if global {
            store
                .add_global_override(&mut self.profile_index, name, kind, template)
                .map(|ov| EditorTarget::GlobalOverride(ov.id))
        } else if let Some(pid) = self.selected_profile_id.clone() {
            store
                .add_profile_override(&mut self.profile_index, &pid, name, kind, template)
                .map(|ov| EditorTarget::ProfileOverride {
                    profile_id: pid,
                    override_id: ov.id,
                })
        } else {
            return;
        };
        match res {
            Ok(target) => self.open_editor_target(target, cx),
            Err(err) => {
                self.last_error = Some(err.to_string());
                cx.notify();
            }
        }
    }

    pub fn toggle_override(
        &mut self,
        global: bool,
        override_id: &str,
        cx: &mut Context<Self>,
    ) {
        if global {
            if let Some(ov) = self
                .profile_index
                .global_overrides
                .iter_mut()
                .find(|o| o.id == override_id)
            {
                ov.enabled = !ov.enabled;
            }
        } else if let Some(pid) = self.selected_profile_id.as_deref() {
            if let Some(prof) = self.profile_index.profiles.iter_mut().find(|p| p.id == pid) {
                if let Some(ov) = prof.overrides.iter_mut().find(|o| o.id == override_id) {
                    ov.enabled = !ov.enabled;
                }
            }
        }
        let store = ProfileStore::new(self.paths.clone());
        let _ = store.save_index(&self.profile_index);
        cx.notify();
        let affects_active = global
            || self.selected_profile_id.as_deref()
                == self.profile_index.active_profile_id.as_deref();
        if affects_active && self.capabilities.is_managed && self.managed_backend.is_some() {
            self.reload_managed_core_config(cx);
        }
    }

    pub fn open_editor_target(&mut self, target: EditorTarget, cx: &mut Context<Self>) {
        let store = ProfileStore::new(self.paths.clone());
        let loaded = match &target {
            EditorTarget::Profile(pid) => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .and_then(|p| store.read_profile_yaml(p).ok())
                .map(|text| ("yaml", text)),
            EditorTarget::GlobalOverride(oid) => self
                .profile_index
                .global_overrides
                .iter()
                .find(|o| &o.id == oid)
                .and_then(|o| {
                    let lang = match o.kind {
                        OverrideKind::YamlMerge => "yaml",
                        OverrideKind::JsScript => "javascript",
                    };
                    store.read_override_source(o).ok().map(|t| (lang, t))
                }),
            EditorTarget::ProfileOverride {
                profile_id,
                override_id,
            } => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == profile_id)
                .and_then(|p| p.overrides.iter().find(|o| &o.id == override_id))
                .and_then(|o| {
                    let lang = match o.kind {
                        OverrideKind::YamlMerge => "yaml",
                        OverrideKind::JsScript => "javascript",
                    };
                    store.read_override_source(o).ok().map(|t| (lang, t))
                }),
        };

        if let Some((lang, text)) = loaded {
            self.editing_target = Some(target);
            self.editing_language = lang;
            self.editing_content = text;
            self.editing_revision = self.editing_revision.wrapping_add(1);
            cx.notify();
        }
    }

    pub fn save_editing_content(&mut self, new_content: String, cx: &mut Context<Self>) {
        let Some(target) = self.editing_target.clone() else {
            return;
        };
        let store = ProfileStore::new(self.paths.clone());
        let res = match &target {
            EditorTarget::Profile(pid) => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .ok_or_else(|| CoreError::NotFound(pid.clone()))
                .and_then(|p| store.write_profile_yaml(p, &new_content)),
            EditorTarget::GlobalOverride(oid) => self
                .profile_index
                .global_overrides
                .iter()
                .find(|o| &o.id == oid)
                .ok_or_else(|| CoreError::NotFound(oid.clone()))
                .and_then(|o| store.write_override_source(o, &new_content)),
            EditorTarget::ProfileOverride {
                profile_id,
                override_id,
            } => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == profile_id)
                .and_then(|p| p.overrides.iter().find(|o| &o.id == override_id))
                .ok_or_else(|| CoreError::NotFound(override_id.clone()))
                .and_then(|o| store.write_override_source(o, &new_content)),
        };
        if let Err(err) = res {
            self.last_error = Some(err.to_string());
        } else {
            self.editing_content = new_content;
            let affects_active = match &target {
                EditorTarget::GlobalOverride(_) => true,
                EditorTarget::Profile(pid) | EditorTarget::ProfileOverride { profile_id: pid, .. } => {
                    self.profile_index.active_profile_id.as_deref() == Some(pid.as_str())
                }
            };
            if affects_active && self.capabilities.is_managed && self.managed_backend.is_some() {
                self.reload_managed_core_config(cx);
            }
        }
        cx.notify();
    }

    pub fn run_override_pipeline(&mut self, cx: &mut Context<Self>) {
        if self.managed_core_status.as_deref() == Some("Starting...") {
            return;
        }
        let Some(prof) = self
            .selected_profile_id
            .as_deref()
            .and_then(|id| self.profile_index.profiles.iter().find(|p| p.id == id))
            .or_else(|| {
                self.profile_index
                    .active_profile_id
                    .as_deref()
                    .and_then(|id| self.profile_index.profiles.iter().find(|p| p.id == id))
            })
            .cloned()
        else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };

        let store = ProfileStore::new(self.paths.clone());
        let index = self.profile_index.clone();
        let resolved_bin = self.resolved_core_binary().map(|r| r.path);
        let paths = self.paths.clone();
        let injection = RuntimeInjection {
            engine: self.preferences.core_engine,
            mixed_port: if self.core_config.mixed_port > 0 {
                self.core_config.mixed_port
            } else {
                self.preferences.managed_mixed_port.max(7890)
            },
            allow_lan: self.core_config.allow_lan,
            ipv6: self.core_config.ipv6,
            log_level: self.core_config.log_level,
            tun_enable: self.capabilities.is_managed.then_some(self.tun_enabled),
            ..Default::default()
        }
        .with_controller(
            self.managed_backend
                .as_ref()
                .filter(|m| !m.is_service_elevated())
                .and_then(|m| m.endpoint()),
        );

        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let geodb = GeoDbManager::new(paths);
            let _ = geodb.initialize_from_bundled(None);
            let outcome = run_pipeline_with_best_validator(
                store,
                &index,
                &prof,
                &injection,
                resolved_bin.as_deref(),
            )
            .await;
            let diff = if let Some(ref rt) = outcome.runtime_yaml {
                compute_yaml_diff_async(outcome.base_yaml.clone(), rt.clone())
                    .await
                    .ok()
            } else {
                None
            };
            let _ = tx.send((outcome, diff)).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok((outcome, diff)) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.last_pipeline_outcome = Some(outcome);
                    store.last_diff_preview = diff;
                    store.diff_revision = store.diff_revision.wrapping_add(1);
                    store.show_diff_preview = true;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn clear_error(&mut self, cx: &mut Context<Self>) {
        if self.last_error.is_some() {
            self.last_error = None;
            cx.notify();
        }
    }

    pub fn open_managed_profiles(&mut self, cx: &mut Context<Self>) {
        self.profiles_tab = ProfilesTab::Managed;
        self.set_nav_page(NavPage::Profiles, cx);
    }

    pub fn import_clash_verge(&mut self, custom_dir: Option<String>, cx: &mut Context<Self>) {
        let dir = custom_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(ClashVergeImporter::detect_source_dir);

        let Some(source_dir) = dir else {
            self.last_error = Some("Clash Verge directory not found".into());
            cx.notify();
            return;
        };

        match ClashVergeImporter::import_from_dir(&source_dir, &self.paths) {
            Ok(report) => {
                if let Some(port) = report.imported_settings.mixed_port.filter(|&p| p > 0) {
                    self.preferences.managed_mixed_port = port;
                }
                if let Some(lan) = report.imported_settings.allow_lan {
                    self.preferences.managed_allow_lan = lan;
                }
                if let Some(v6) = report.imported_settings.ipv6 {
                    self.preferences.managed_ipv6 = v6;
                }
                if let Some(lvl) = report.imported_settings.log_level {
                    self.preferences.managed_log_level = lvl;
                }
                self.save_preferences();
                self.last_error = None;

                let store = ProfileStore::new(self.paths.clone());
                self.profile_index = store.load_index();
                self.selected_profile_id = self
                    .profile_index
                    .active_profile_id
                    .clone()
                    .or_else(|| self.profile_index.profiles.first().map(|p| p.id.clone()));
                self.profiles_tab = ProfilesTab::Managed;
                self.last_import_report = Some(report);
                if let Some(pid) = self.selected_profile_id.clone() {
                    self.open_editor_target(EditorTarget::Profile(pid), cx);
                } else {
                    cx.notify();
                }
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
                cx.notify();
            }
        }
    }

    pub fn open_editing_in_external_editor(&self) {
        let store = ProfileStore::new(self.paths.clone());
        let path = match &self.editing_target {
            Some(EditorTarget::Profile(pid)) => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .map(|p| store.profile_file_path(p)),
            Some(EditorTarget::GlobalOverride(oid)) => self
                .profile_index
                .global_overrides
                .iter()
                .find(|o| &o.id == oid)
                .map(|o| store.override_file_path(o)),
            Some(EditorTarget::ProfileOverride {
                profile_id,
                override_id,
            }) => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == profile_id)
                .and_then(|p| p.overrides.iter().find(|o| &o.id == override_id))
                .map(|o| store.override_file_path(o)),
            None => None,
        };
        let Some(path) = path else {
            return;
        };
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&path).spawn();
        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(&path)
            .spawn();
        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
    }

    pub fn dismiss_sysproxy_recovery_notice(&mut self, cx: &mut Context<Self>) {
        if self.sysproxy_recovery_notice.take().is_some() {
            cx.notify();
        }
    }

    pub fn run_startup_crash_recovery(&mut self, cx: &mut Context<Self>) {
        let proxy = CrashSafeSystemProxy::new(self.paths.clone(), Arc::new(OsSystemProxyDriver));
        if proxy.driver().needs_shell_export_fallback() {
            let port = self.preferences.managed_mixed_port.max(1);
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

    pub fn check_managed_collisions(&mut self, cx: &mut Context<Self>) -> bool {
        let report = detect_collisions(
            self.preferences.managed_mixed_port,
            self.preferences.managed_allow_lan,
            self.preferences.tun_enabled,
            None,
        );
        let has_blocking = report.collisions.iter().any(|c| {
            matches!(
                c,
                CollisionKind::PortInUse { .. } | CollisionKind::TunInterfaceInUse { .. }
            )
        });
        let report = has_blocking.then_some(report);
        if self.collision_report != report {
            self.collision_report = report;
            cx.notify();
        }
        if has_blocking && self.managed_backend.is_none() && !self.collision_recheck_running {
            self.collision_recheck_running = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let keep_checking = this.update(cx, |store, cx| {
                        let has_collision = store.collision_report.is_some()
                            && store.managed_backend.is_none()
                            && store.check_managed_collisions(cx);
                        store.collision_recheck_running = has_collision;
                        has_collision
                    });
                    if !matches!(keep_checking, Ok(true)) {
                        break;
                    }
                }
            })
            .detach();
        }
        has_blocking
    }

    pub fn dismiss_collision(&mut self, cx: &mut Context<Self>) {
        self.collision_report = None;
        cx.notify();
    }

    pub fn resolve_collision_switch_port(&mut self, port: u16, cx: &mut Context<Self>) {
        self.preferences.managed_mixed_port = port;
        self.collision_report = None;
        self.save_preferences();
        self.sync_system_proxy_if_enabled(cx);
        self.start_managed_core(cx);
    }

    pub fn set_core_engine(&mut self, engine: CoreEngine, cx: &mut Context<Self>) {
        if self.preferences.core_engine == engine {
            return;
        }
        self.core_download_status = None;
        if self.managed_backend.is_some() || self.preferences.managed_mode_enabled {
            self.start_managed_core_inner(false, engine, cx);
        } else {
            self.preferences.core_engine = engine;
            self.save_preferences();
            cx.notify();
        }
    }

    pub fn set_core_channel(
        &mut self,
        channel: CoreChannel,
        custom_path: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.preferences.core_channel = channel;
        self.preferences.custom_core_path = custom_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        self.save_preferences();
        cx.notify();
    }

    pub fn set_managed_mixed_port(&mut self, port: u16, cx: &mut Context<Self>) {
        if port > 0 {
            self.preferences.managed_mixed_port = port;
            self.save_preferences();
            self.sync_system_proxy_if_enabled(cx);
            if self.capabilities.is_managed && self.managed_backend.is_some() {
                self.reload_managed_core_config(cx);
            }
            cx.notify();
        }
    }

    pub fn resolved_core_binary(&self) -> Option<ResolvedCoreBinary> {
        resolve_core_binary_for_engine(
            &self.paths,
            self.preferences.core_engine,
            self.preferences.core_channel,
            self.preferences.custom_core_path.as_deref(),
        )
    }

    pub fn download_core_binary(&mut self, cx: &mut Context<Self>) {
        if self.core_download_busy {
            return;
        }
        let engine = self.preferences.core_engine;
        let channel = self.preferences.core_channel;
        if channel == CoreChannel::Custom || !engine.supports_release_download() {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let paths = self.paths.clone();
        let proxy_mode = self.preferences.subscription_proxy_mode;
        let proxy_addr = (self.preferences.managed_mixed_port > 0)
            .then(|| format!("127.0.0.1:{}", self.preferences.managed_mixed_port));

        self.core_download_busy = true;
        self.core_download_status = None;
        cx.notify();

        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let mgr = CoreReleaseManager::for_engine(engine);
            let res = mgr
                .download_and_install_for_engine(&paths, engine, channel, proxy_addr.as_deref(), proxy_mode)
                .await;
            let _ = tx.send(res).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.core_download_busy = false;
                    match res {
                        Ok((_path, version)) => {
                            store.core_download_status = Some(version);
                            store.last_error = None;
                        }
                        Err(err) => {
                            store.last_error = Some(err.to_string());
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn reload_managed_core_config(&mut self, cx: &mut Context<Self>) {
        if self.managed_core_status.as_deref() == Some("Starting...") {
            return;
        }
        let Some(managed) = self.managed_backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let paths = self.paths.clone();
        let store = ProfileStore::new(paths.clone());
        let index = self.profile_index.clone();
        let active_prof = index
            .active_profile_id
            .as_deref()
            .and_then(|id| index.profiles.iter().find(|p| p.id == id))
            .or_else(|| index.profiles.first())
            .cloned();
        let Some(profile) = active_prof else {
            return;
        };

        let injection = RuntimeInjection {
            engine: self.preferences.core_engine,
            mixed_port: self.preferences.managed_mixed_port,
            allow_lan: self.preferences.managed_allow_lan,
            ipv6: self.preferences.managed_ipv6,
            log_level: self.preferences.managed_log_level,
            routing_mode: Some(self.preferences.routing_mode),
            tun_enable: Some(self.tun_enabled),
            ..Default::default()
        }
        .with_controller(
            managed
                .endpoint()
                .filter(|_| !managed.is_service_elevated()),
        );
        let saved_selections = self.preferences.selected_proxies.clone();
        let resolved_bin = self.resolved_core_binary().map(|r| r.path);

        let (tx, rx) = async_channel::bounded::<Result<PipelineOutcome, CoreError>>(1);
        bridge.spawn(async move {
            let geodb = GeoDbManager::new(paths.clone());
            let _ = geodb.initialize_from_bundled(None);
            let outcome = run_pipeline_with_best_validator(
                store,
                &index,
                &profile,
                &injection,
                resolved_bin.as_deref(),
            )
            .await;
            if !outcome.success {
                let _ = tx.send(Ok(outcome)).await;
                return;
            }
            if let Err(err) = managed
                .reload_runtime_config(&paths.runtime_config_file())
                .await
            {
                let _ = tx.send(Err(err)).await;
                return;
            }
            restore_selector_selections(managed.as_ref(), &saved_selections, None).await;
            let _ = tx.send(Ok(outcome)).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| match res {
                    Ok(outcome) if outcome.success => {
                        store.last_pipeline_outcome = Some(outcome);
                        store.last_error = None;
                        store.refresh_all_snapshot(cx);
                    }
                    Ok(outcome) => {
                        let msg = outcome
                            .error
                            .clone()
                            .unwrap_or_else(|| "override pipeline failed".into());
                        store.last_pipeline_outcome = Some(outcome);
                        store.last_error = Some(msg);
                        cx.notify();
                    }
                    Err(err) => {
                        store.last_error = Some(err.to_string());
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn attach_managed_exit_watcher(
        &mut self,
        managed: &Arc<ManagedCoreBackend>,
        cx: &mut Context<Self>,
    ) {
        self.managed_exit_watcher = None;
        if self.disable_exit_watcher {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let managed_clone = managed.clone();
        let epoch = self.telemetry_epoch;
        let (tx, rx) = async_channel::bounded::<String>(1);

        let handle = bridge.spawn_cancellable(async move {
            let Some(mut exit_rx) = managed_clone.subscribe_exit().await else {
                return;
            };
            while exit_rx.changed().await.is_ok() {
                let maybe_msg = { exit_rx.borrow().clone() };
                if let Some(msg) = maybe_msg {
                    if !msg.is_empty() {
                        let _ = tx.send(msg).await;
                    }
                    break;
                }
            }
        });
        self.managed_exit_watcher = Some(handle);

        cx.spawn(async move |this, cx| {
            if let Ok(msg) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    store.active_streams.clear();
                    store.managed_exit_watcher = None;
                    store.managed_backend = None;
                    store.backend = None;
                    store.active_endpoint = None;
                    store.managed_core_status = None;
                    store.health = EndpointHealth::Error(msg.clone());
                    store.last_error = Some(msg);
                    store.notify_tray(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn start_managed_core(&mut self, cx: &mut Context<Self>) {
        self.start_managed_core_inner(true, self.preferences.core_engine, cx);
    }

    pub fn start_managed_core_force(&mut self, cx: &mut Context<Self>) {
        self.start_managed_core_inner(false, self.preferences.core_engine, cx);
    }

    fn start_managed_core_inner(
        &mut self,
        check_collisions: bool,
        engine: CoreEngine,
        cx: &mut Context<Self>,
    ) {
        if self.tun_busy || self.managed_core_status.as_deref() == Some("Starting...") {
            return;
        }
        let paths = self.paths.clone();
        let store = ProfileStore::new(paths.clone());
        let index = self.profile_index.clone();
        let active_prof = index
            .active_profile_id
            .as_deref()
            .and_then(|id| index.profiles.iter().find(|p| p.id == id))
            .or_else(|| index.profiles.first())
            .cloned();

        let Some(profile) = active_prof else {
            self.last_error = Some(
                "No active profile available for Managed Core. Import from Clash Verge or add a subscription in Profiles."
                    .into(),
            );
            cx.notify();
            return;
        };

        let Some(resolved) = resolve_core_binary_for_engine(
            &paths,
            engine,
            self.preferences.core_channel,
            self.preferences.custom_core_path.as_deref(),
        ) else {
            self.last_error = Some(format!(
                "No {} sidecar or custom core binary found. Configure a path in Settings.",
                engine.display_name()
            ));
            cx.notify();
            return;
        };
        let binary_path = resolved.path;

        if check_collisions {
            if self.check_managed_collisions(cx) {
                eprintln!(
                    "[rclash] start_managed_core blocked by collisions: {:?}",
                    self.collision_report
                );
                return;
            }
        } else {
            self.collision_report = None;
        }

        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            eprintln!("[rclash] TokioBridge missing");
            return;
        };

        let ctrl_ep = match managed_controller_endpoint(&paths, engine) {
            Ok(endpoint) => endpoint,
            Err(err) => {
                self.last_error = Some(err.to_string());
                cx.notify();
                return;
            }
        };
        let want_tun = self.preferences.tun_enabled;
        let update_guidance =
            I18nStrings::for_locale(self.preferences.effective_locale()).home_tun_update_guidance;
        let tun_sock_override = self.tun_service_socket_override.clone();
        let sysproxy_backup_json =
            CrashSafeSystemProxy::new(paths.clone(), Arc::new(OsSystemProxyDriver))
                .current_backup_json();

        let mixed_port = self.preferences.managed_mixed_port;
        let allow_lan = self.preferences.managed_allow_lan;
        let ipv6 = self.preferences.managed_ipv6;
        let log_level = self.preferences.managed_log_level;
        let routing_mode = self.preferences.routing_mode;
        let saved_selections = self.preferences.selected_proxies.clone();
        let prev_managed = self.managed_backend.clone();
        let switching_engine = engine != self.preferences.core_engine;
        let previous_config = prev_managed.as_ref().and_then(|managed| {
            Some(ManagedCoreConfig {
                engine: self.preferences.core_engine,
                paths: paths.clone(),
                binary_path: self.resolved_core_binary()?.path,
                runtime_config_path: paths.runtime_config_file(),
                controller_endpoint: managed.endpoint()?.clone(),
            })
        });

        self.managed_core_status = Some("Starting...".into());
        self.health = EndpointHealth::Reconnecting;
        cx.notify();

        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let runtime_path = paths.runtime_config_file();
            let previous_yaml = prev_managed
                .as_ref()
                .and_then(|_| std::fs::read(&runtime_path).ok());
            let mut stopped = false;
            let mut tun_guidance = None;
            let result = async {
                GeoDbManager::new(paths.clone()).initialize_from_bundled(None)?;
                let use_elevated = if want_tun {
                    let mgr = match tun_sock_override.as_ref() {
                        Some(s) => DualTrackTunManager::new(s.clone()),
                        None => DualTrackTunManager::default(),
                    };
                    let status = mgr.detect_available_track().await;
                    if status.supports_engine(engine) {
                        if tun_sock_override.is_none() {
                            sync_trusted_core(engine, &binary_path).await?;
                        }
                        true
                    } else {
                        if status.service_reachable && prev_managed.is_some() {
                            return Err(CoreError::Privilege(update_guidance.into()));
                        }
                        tun_guidance = Some(if status.service_reachable {
                            update_guidance.into()
                        } else {
                            status.guidance
                        });
                        false
                    }
                } else {
                    false
                };
                let injection = RuntimeInjection {
                    engine,
                    mixed_port,
                    allow_lan,
                    ipv6,
                    log_level,
                    routing_mode: Some(routing_mode),
                    tun_enable: Some(use_elevated),
                    ..Default::default()
                }
                .with_controller((!use_elevated).then_some(&ctrl_ep));
                let outcome = run_pipeline_with_best_validator(
                    store,
                    &index,
                    &profile,
                    &injection,
                    Some(&binary_path),
                )
                .await;
                let runtime_yaml = outcome
                    .runtime_yaml
                    .filter(|_| outcome.success)
                    .ok_or_else(|| {
                        CoreError::Validation(
                            outcome
                                .error
                                .unwrap_or_else(|| "override pipeline failed".into()),
                        )
                    })?;

                let previous_proxies =
                    if let Some(prev) = prev_managed.as_ref().filter(|_| switching_engine) {
                        tokio::time::timeout(Duration::from_secs(1), prev.get_proxies())
                            .await
                            .ok()
                            .and_then(Result::ok)
                    } else {
                        None
                    };
                if let Some(prev) = &prev_managed {
                    stopped = true;
                    prev.stop_managed().await?;
                }
                let managed = launch_managed_backend(
                    ManagedCoreConfig {
                        engine,
                        paths: paths.clone(),
                        binary_path,
                        runtime_config_path: runtime_path.clone(),
                        controller_endpoint: ctrl_ep,
                    },
                    use_elevated,
                    tun_sock_override.as_deref(),
                    &runtime_yaml,
                    sysproxy_backup_json.clone(),
                )
                .await?;
                restore_selector_selections(managed.as_ref(), &saved_selections, previous_proxies)
                    .await;
                Ok::<_, CoreError>(managed)
            }
            .await;
            let fallback = if result.is_ok() {
                None
            } else if !stopped {
                prev_managed
            } else if let (Some(prev), Some(config), Some(yaml)) =
                (prev_managed, previous_config, previous_yaml)
            {
                let restore = async {
                    write_atomic_secure(&runtime_path, &yaml)?;
                    write_atomic_secure(&paths.last_good_config_file(), &yaml)?;
                    launch_managed_backend(
                        config,
                        prev.is_service_elevated(),
                        tun_sock_override.as_deref(),
                        &String::from_utf8_lossy(&yaml),
                        sysproxy_backup_json,
                    )
                    .await
                }
                .await;
                if let Err(err) = &restore {
                    eprintln!("[rclash] previous managed core could not be restored: {err}");
                }
                restore.ok()
            } else {
                None
            };
            let _ = tx.send((result, fallback, tun_guidance)).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok((res, fallback, tun_guidance)) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    match res {
                        Ok(managed) => {
                            store.preferences.core_engine = engine;
                            store.attach_running_managed_backend(managed, cx);
                            store.tun_guidance = tun_guidance;
                            store.collision_report = None;
                            store.last_error = None;
                            store.save_preferences();
                            store.push_app_log(
                                LogLevel::Info,
                                format!(
                                    "Managed core started (engine={}, port={}, tun={}).",
                                    engine.display_name(),
                                    store.preferences.managed_mixed_port,
                                    store.tun_enabled
                                ),
                            );
                            if store.preferences.sysproxy_enabled {
                                if !store.sysproxy_enabled {
                                    store.toggle_system_proxy(cx);
                                } else {
                                    store.sync_system_proxy_if_enabled(cx);
                                }
                            }
                            store.check_and_log_proxy_env_conflicts(true, cx);
                        }
                        Err(err) => {
                            eprintln!("[rclash] start_managed_core failed: {err}");
                            if let Some(previous) = fallback {
                                if store
                                    .managed_backend
                                    .as_ref()
                                    .is_some_and(|m| Arc::ptr_eq(m, &previous))
                                {
                                    store.health = EndpointHealth::Connected;
                                    store.managed_core_status = Some("Running".into());
                                } else {
                                    store.attach_running_managed_backend(previous, cx);
                                }
                            } else {
                                store.managed_exit_watcher = None;
                                if store.managed_backend.take().is_some() {
                                    store.active_streams.clear();
                                    store.backend = None;
                                    store.active_endpoint = None;
                                    store.capabilities = BackendCapabilities::default();
                                }
                                store.health = EndpointHealth::Error(err.to_string());
                                store.managed_core_status = None;
                            }
                            store.last_error = Some(err.to_string());
                        }
                    }
                    store.notify_tray(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn attach_running_managed_backend(
        &mut self,
        managed: Arc<ManagedCoreBackend>,
        cx: &mut Context<Self>,
    ) {
        self.active_streams.clear();
        self.managed_exit_watcher = None;
        self.reset_runtime_telemetry();
        self.capabilities = managed.capabilities();
        self.active_endpoint = managed.endpoint().cloned();
        self.managed_backend = Some(managed.clone());
        self.backend = Some(managed.clone());
        self.health = EndpointHealth::Connected;
        self.connected_since = Some(Instant::now());
        self.tun_enabled = managed.is_service_elevated();
        self.preferences.tun_enabled = self.tun_enabled;
        self.preferences.managed_mode_enabled = true;
        self.managed_core_status = Some("Running".into());
        if !self.tun_enabled {
            self.attach_managed_exit_watcher(&managed, cx);
        }
        self.refresh_all_snapshot(cx);
        self.sync_streams(cx);
    }

    pub fn stop_managed_core(&mut self, cx: &mut Context<Self>) {
        if self.managed_core_status.as_deref() == Some("Starting...") {
            return;
        }
        self.managed_exit_watcher = None;
        self.active_streams.clear();
        if let Some(managed) = self.managed_backend.take() {
            if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
                bridge.spawn(async move {
                    let _ = managed.stop_managed().await;
                });
            }
        }
        self.backend = None;
        self.active_endpoint = None;
        self.capabilities = BackendCapabilities::default();
        self.health = EndpointHealth::Disconnected;
        self.preferences.managed_mode_enabled = false;
        self.managed_core_status = None;
        self.reset_runtime_telemetry();
        if self.sysproxy_enabled {
            let proxy =
                CrashSafeSystemProxy::new(self.paths.clone(), Arc::new(OsSystemProxyDriver));
            let _ = proxy.clear_system_proxy();
            self.sysproxy_enabled = false;
            self.preferences.sysproxy_enabled = false;
        }
        self.save_preferences();
        self.notify_tray(cx);
        cx.notify();
    }

    pub fn shutdown_for_quit(&mut self, cx: &mut Context<Self>) {
        self.managed_exit_watcher = None;
        self.active_streams.clear();
        let proxy = CrashSafeSystemProxy::new(self.paths.clone(), Arc::new(OsSystemProxyDriver));
        if self.sysproxy_enabled || proxy.is_dirty() {
            let _ = proxy.clear_system_proxy();
            self.sysproxy_enabled = false;
        }
        if let Some(managed) = self.managed_backend.take() {
            if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
                let _ = bridge.block_on(async move {
                    tokio::time::timeout(Duration::from_secs(3), managed.stop_managed()).await
                });
            }
        }
        self.backend = None;
        self.save_preferences();
    }

    pub fn disconnect_external_endpoint(&mut self, cx: &mut Context<Self>) {
        self.active_streams.clear();
        self.backend = None;
        self.active_endpoint = None;
        self.capabilities = BackendCapabilities::default();
        self.health = EndpointHealth::Disconnected;
        self.reset_runtime_telemetry();
        self.notify_tray(cx);
        cx.notify();
    }

    pub fn toggle_proxy_power(&mut self, cx: &mut Context<Self>) {
        if matches!(self.health, EndpointHealth::Connected) {
            if self.capabilities.is_managed {
                self.stop_managed_core(cx);
            } else {
                self.disconnect_external_endpoint(cx);
            }
        } else if self.preferences.managed_mode_enabled || !self.profile_index.profiles.is_empty() {
            self.start_managed_core(cx);
        } else {
            self.discover_and_connect(cx);
        }
    }

    pub fn toggle_allow_lan(&mut self, cx: &mut Context<Self>) {
        if !self.capabilities.allow_runtime_config_patch {
            return;
        }
        let next = !self.core_config.allow_lan;
        self.core_config.allow_lan = next;
        if self.capabilities.is_managed {
            self.preferences.managed_allow_lan = next;
            self.save_preferences();
        }
        cx.notify();

        let Some(backend) = self.backend.clone() else {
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
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let _ = this.update(cx, |store, cx| {
                store.lan_ip_copied = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_exit_ip(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.health, EndpointHealth::Connected) {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        if self.exit_ip_loading {
            return;
        }
        self.exit_ip_loading = true;
        let epoch = self.telemetry_epoch;
        cx.notify();

        let proxy_addr = self.local_proxy_addr();
        let proxy_mode = if proxy_addr.is_some() {
            SubscriptionProxyMode::ViaProxy
        } else {
            SubscriptionProxyMode::Direct
        };

        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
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

        cx.spawn(async move |this, cx| {
            if let Ok(info) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    store.exit_ip_loading = false;
                    store.exit_ip_failed = info.is_none();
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
        let Some(backend) = self.backend.clone() else {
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
            .active_outbound_chain()
            .1
            .last()
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());
        let timeout_ms = self.preferences.delay_test_timeout_ms.clamp(1000, 8000);
        let epoch = self.telemetry_epoch;

        let (tx, rx) = async_channel::unbounded::<(&'static str, ServiceProbeStatus)>();
        for (id, url) in targets {
            let tx_c = tx.clone();
            let backend_c = backend.clone();
            let local_proxy_c = local_proxy.clone();
            let target_node_c = target_node.clone();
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
                    if store.telemetry_epoch != epoch {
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
        if !self.capabilities.can_control_sysproxy || self.sysproxy_busy {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let next = !self.sysproxy_enabled;
        let paths = self.paths.clone();
        let bypass = self.preferences.sysproxy_bypass.clone();
        let port = if self.core_config.mixed_port > 0 {
            self.core_config.mixed_port
        } else {
            self.preferences.managed_mixed_port.max(7890)
        };

        self.sysproxy_busy = true;
        cx.notify();

        let operation = bridge.spawn_blocking(move || {
            let proxy = CrashSafeSystemProxy::new(paths, Arc::new(OsSystemProxyDriver));
            let needs_shell = proxy.driver().needs_shell_export_fallback();
            let res = if next {
                proxy.set_system_proxy("127.0.0.1", port, &bypass)
            } else {
                proxy.clear_system_proxy()
            };
            (res, needs_shell)
        });

        cx.spawn(async move |this, cx| {
            let (res, needs_shell) = operation.await.unwrap_or_else(|err| {
                (Err(CoreError::Transport(err.to_string())), false)
            });
            let _ = this.update(cx, |store, cx| {
                store.sysproxy_busy = false;
                match res {
                    Ok(()) => {
                        store.sysproxy_enabled = next;
                        store.preferences.sysproxy_enabled = next;
                        if needs_shell && next {
                            store.sysproxy_shell_export_hint = Some(shell_proxy_export_snippet(
                                "127.0.0.1",
                                port,
                                &store.preferences.sysproxy_bypass,
                            ));
                        }
                        store.last_error = None;
                        bridge.spawn_blocking(store.preference_write());
                        store.push_app_log(
                            LogLevel::Info,
                            if next {
                                format!("System proxy enabled -> 127.0.0.1:{port}.")
                            } else {
                                "System proxy cleared.".to_string()
                            },
                        );
                        if next {
                            store.check_and_log_proxy_env_conflicts(true, cx);
                        }
                        store.notify_tray(cx);
                    }
                    Err(err) => {
                        store.last_error = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn sync_system_proxy_if_enabled(&mut self, cx: &mut Context<Self>) {
        if !self.sysproxy_enabled {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let paths = self.paths.clone();
        let bypass = self.preferences.sysproxy_bypass.clone();
        let port = self.preferences.managed_mixed_port.max(7890);

        let (tx, rx) = async_channel::bounded::<Result<(), CoreError>>(1);
        bridge.spawn_blocking(move || {
            let proxy = CrashSafeSystemProxy::new(paths, Arc::new(OsSystemProxyDriver));
            let res = proxy.set_system_proxy("127.0.0.1", port, &bypass);
            let _ = tx.send_blocking(res);
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    match res {
                        Ok(()) => {
                            store.push_app_log(
                                LogLevel::Info,
                                format!("System proxy synced -> 127.0.0.1:{port}."),
                            );
                            store.check_and_log_proxy_env_conflicts(true, cx);
                        }
                        Err(err) => {
                            store.last_error = Some(err.to_string());
                        }
                    }
                    cx.notify();
                });
            }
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
        if self.managed_core_status.as_deref() == Some("Starting...") {
            return;
        }
        if !self.capabilities.can_control_tun || self.tun_busy || self.service_busy {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let next = !self.tun_enabled;
        let paths = self.paths.clone();
        let store_fs = ProfileStore::new(paths.clone());
        let index = self.profile_index.clone();
        let active_prof = index
            .active_profile_id
            .as_deref()
            .and_then(|id| index.profiles.iter().find(|p| p.id == id))
            .or_else(|| index.profiles.first())
            .cloned();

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
                &prep_paths, engine, channel, custom_path.as_deref(),
            )
            .ok_or_else(|| format!("No {} binary found for TUN mode.", engine.display_name()))?;
            let endpoint = managed_controller_endpoint(&prep_paths, engine)
                .map_err(|err| err.to_string())?;
            let backup = if next {
                CrashSafeSystemProxy::new(prep_paths, Arc::new(OsSystemProxyDriver))
                    .current_backup_json()
            } else {
                None
            };
            Ok::<_, String>((bin.path, endpoint, backup))
        });
        bridge.spawn(async move {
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

                if sock_override.is_none() {
                    if let Err(err) = sync_trusted_core(engine, &unpriv_bin).await {
                        let _ = tx
                            .send(TunTransitionOutcome::RolledBack {
                                managed: current_managed,
                                error: err.to_string(),
                            })
                            .await;
                        return;
                    }
                }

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
                    &unpriv_bin,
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
            let outcome = rx.recv().await.unwrap_or_else(|err| {
                TunTransitionOutcome::PreparationFailed(err.to_string())
            });
            let _ = this.update(cx, |store, cx| {
                store.tun_busy = false;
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
                        let ep = managed.endpoint().cloned();
                        let backend: Arc<dyn CoreBackend> = managed.clone();
                        store.capabilities = backend.capabilities();
                        store.active_endpoint = ep;
                        store.managed_backend = Some(managed.clone());
                        store.backend = Some(backend);
                        store.health = EndpointHealth::Connected;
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
                        store.tun_enabled = managed.as_ref().is_some_and(|m| m.is_service_elevated());
                        store.preferences.tun_enabled = store.tun_enabled;
                        store.last_error = Some(error);
                        if let Some(m) = managed {
                            let ep = m.endpoint().cloned();
                            let backend: Arc<dyn CoreBackend> = m.clone();
                            store.active_endpoint = ep;
                            store.managed_backend = Some(m.clone());
                            store.backend = Some(backend);
                            store.health = EndpointHealth::Connected;
                            if !m.is_service_elevated() {
                                store.attach_managed_exit_watcher(&m, cx);
                            }
                            store.refresh_all_snapshot(cx);
                            store.sync_streams(cx);
                        } else {
                            store.managed_backend = None;
                            store.backend = None;
                            store.health = EndpointHealth::Disconnected;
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

    pub fn add_subscription(
        &mut self,
        name: String,
        url: String,
        proxy_mode: SubscriptionProxyMode,
        cx: &mut Context<Self>,
    ) {
        let trimmed_url = url.trim().to_string();
        if trimmed_url.is_empty() {
            return;
        }
        self.preferences.subscription_proxy_mode = proxy_mode;
        self.save_preferences();
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };

        let store = ProfileStore::new(self.paths.clone());
        let mut index = self.profile_index.clone();
        let ua = self.preferences.subscription_user_agent.clone();
        let proxy_addr = (self.preferences.managed_mixed_port > 0)
            .then(|| format!("127.0.0.1:{}", self.preferences.managed_mixed_port));

        self.subscription_busy = true;
        cx.notify();

        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let fetcher = SubscriptionFetcher::new();
            let res = fetcher
                .fetch_and_create(
                    &store,
                    &mut index,
                    Some(name.as_str()),
                    &trimmed_url,
                    &ua,
                    proxy_mode,
                    proxy_addr.as_deref(),
                )
                .await
                .map(|(prof, _)| (index, prof.id));
            let _ = tx.send(res).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.subscription_busy = false;
                    match res {
                        Ok((next_index, pid)) => {
                            store.profile_index = next_index;
                            store.selected_profile_id = Some(pid.clone());
                            store.profiles_tab = ProfilesTab::Managed;
                            store.open_editor_target(EditorTarget::Profile(pid), cx);
                        }
                        Err(err) => {
                            store.last_error = Some(err.to_string());
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub fn refresh_subscription(&mut self, profile_id: String, cx: &mut Context<Self>) {
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let store = ProfileStore::new(self.paths.clone());
        let mut index = self.profile_index.clone();
        let ua = self.preferences.subscription_user_agent.clone();
        let proxy_mode = self.preferences.subscription_proxy_mode;
        let proxy_addr = (self.preferences.managed_mixed_port > 0)
            .then(|| format!("127.0.0.1:{}", self.preferences.managed_mixed_port));

        self.subscription_busy = true;
        cx.notify();

        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let fetcher = SubscriptionFetcher::new();
            let res = fetcher
                .refresh_existing(
                    &store,
                    &mut index,
                    &profile_id,
                    &ua,
                    proxy_mode,
                    proxy_addr.as_deref(),
                )
                .await
                .map(|_| (index, profile_id));
            let _ = tx.send(res).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.subscription_busy = false;
                    match res {
                        Ok((next_index, pid)) => {
                            store.profile_index = next_index;
                            let is_active = store.profile_index.active_profile_id.as_deref()
                                == Some(pid.as_str());
                            if store.selected_profile_id.as_deref() == Some(pid.as_str()) {
                                store.open_editor_target(EditorTarget::Profile(pid), cx);
                            } else {
                                cx.notify();
                            }
                            if is_active
                                && store.capabilities.is_managed
                                && store.managed_backend.is_some()
                            {
                                store.reload_managed_core_config(cx);
                            }
                        }
                        Err(err) => {
                            store.last_error = Some(err.to_string());
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub fn refresh_geodb_statuses(&mut self) {
        self.geodb_statuses = GeoDbManager::new(self.paths.clone()).statuses();
    }

    pub fn update_geodb(&mut self, cx: &mut Context<Self>) {
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let mgr = GeoDbManager::new(self.paths.clone());
        let proxy_mode = self.preferences.subscription_proxy_mode;
        let proxy_addr = (self.preferences.managed_mixed_port > 0)
            .then(|| format!("127.0.0.1:{}", self.preferences.managed_mixed_port));

        self.geodb_busy = true;
        cx.notify();

        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let res = mgr.update_all_default(proxy_addr.as_deref(), proxy_mode).await;
            let _ = tx.send((res, mgr.statuses())).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok((res, statuses)) = rx.recv().await {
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
        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let mgr = match sock_override {
                Some(s) => DualTrackTunManager::new(s),
                None => DualTrackTunManager::default(),
            };
            let status = mgr.detect_available_track().await;
            let _ = tx.send(status).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(status) = rx.recv().await {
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
        let core_bin = self.resolved_core_binary().map(|r| r.path);
        let engine = self.preferences.core_engine;
        let cmd_args = service_install_command_for_engine(
            &service_bin,
            engine,
            core_bin.as_deref(),
        );
        let sock_override = self.tun_service_socket_override.clone();

        self.service_busy = true;
        cx.notify();

        let (tx, rx) = async_channel::bounded::<Result<rclash_backend::TunTrackStatus, String>>(1);
        bridge.spawn(async move {
            let install_res = if let Some((prog, args)) = cmd_args.split_first() {
                let prog = prog.clone();
                let args = args.to_vec();
                tokio::task::spawn_blocking(move || {
                    match std::process::Command::new(&prog).args(&args).output() {
                        Ok(out) if out.status.success() => Ok(()),
                        Ok(out) => {
                            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                            if stderr.is_empty() {
                                Err(format!("service install exited with {}", out.status))
                            } else {
                                Err(format!("service install failed ({}): {stderr}", out.status))
                            }
                        }
                        Err(err) => Err(err.to_string()),
                    }
                })
                .await
                .unwrap_or_else(|e| Err(format!("service install task failed: {e}")))
            } else {
                Err("empty service install command".into())
            };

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
                                    && store.capabilities.can_control_tun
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
                                store.last_error = Some(
                                    "Service installation finished, but rclash_service socket is not reachable yet. Check /var/log/rclash-service.err.log."
                                        .into(),
                                );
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
            let res = if let Some((prog, args)) = cmd_args.split_first() {
                match std::process::Command::new(prog).args(args).output() {
                    Ok(out) if out.status.success() => Ok(()),
                    Ok(out) => {
                        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        if stderr.is_empty() {
                            Err(format!("service uninstall exited with {}", out.status))
                        } else {
                            Err(format!("service uninstall failed ({}): {stderr}", out.status))
                        }
                    }
                    Err(err) => Err(err.to_string()),
                }
            } else {
                Err("empty service uninstall command".into())
            };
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
        let port = if self.core_config.mixed_port > 0 {
            self.core_config.mixed_port
        } else {
            self.preferences.managed_mixed_port.max(7890)
        };
        let snippet = shell_proxy_export_snippet("127.0.0.1", port, &self.preferences.sysproxy_bypass);
        cx.write_to_clipboard(ClipboardItem::new_string(snippet));
    }
}

/// Enters lightweight background mode (or quits when no tray is available) after main window close.
pub fn handle_main_window_closed(cx: &mut App) {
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
    if let Some(existing) = cx
        .try_global::<GlobalMainWindow>()
        .and_then(|g| g.0.lock().ok().and_then(|l| *l))
    {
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
    }

    let Some(store_entity) = cx.try_global::<GlobalAppStore>().map(|g| g.0.clone()) else {
        return;
    };

    crate::platform::set_dock_policy(false);
    cx.activate(true);
    store_entity.update(cx, |store, cx| {
        store.set_window_open(true, cx);
    });

    let window_options = WindowOptions {
        titlebar: crate::platform::titlebar_options("Rclash", 12.0),
        window_decorations: crate::platform::window_decorations(),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1120.), px(760.)),
            cx,
        ))),
        ..Default::default()
    };

    let opening = cx.open_window(window_options, move |window, cx| {
        let view = cx.new(|cx| crate::views::shell::ShellView::new(store_entity.clone(), window, cx));
        let focus = view.read(cx).focus_handle.clone();
        window.focus(&focus, cx);

        window.on_window_should_close(cx, move |_window, cx| {
            handle_main_window_closed(cx);
            true
        });

        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    });

    cx.spawn(async move |cx| {
        if let Ok(handle) = opening.await {
            let _ = cx.update(|cx| {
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
    use_elevated: bool,
    service_socket: Option<&std::path::Path>,
    runtime_yaml: &str,
    sysproxy_backup_json: Option<String>,
) -> Result<Arc<ManagedCoreBackend>, CoreError> {
    if use_elevated {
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
    }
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

async fn sync_trusted_core(engine: CoreEngine, binary: &std::path::Path) -> Result<(), CoreError> {
    let trusted = trusted_service_core_path(engine);
    let expected = sha256_file(binary)?;
    if sha256_file(&trusted).is_ok_and(|sha| sha == expected) {
        return Ok(());
    }
    let command = service_sync_core_command(engine, binary);
    let status = tokio::task::spawn_blocking(move || {
        let (program, args) = command
            .split_first()
            .expect("service sync command is nonempty");
        std::process::Command::new(program).args(args).status()
    })
    .await
    .map_err(|err| CoreError::Privilege(err.to_string()))??;
    if !status.success() || !sha256_file(&trusted).is_ok_and(|sha| sha == expected) {
        return Err(CoreError::Privilege(format!(
            "Administrator authorization cancelled or failed while syncing {} to trusted service directory.",
            engine.display_name()
        )));
    }
    Ok(())
}

async fn start_elevated_backend(
    paths: &AppPaths,
    engine: CoreEngine,
    socket_override: Option<&std::path::Path>,
    fallback_test_bin: &std::path::Path,
    runtime_yaml: &str,
    sysproxy_backup_json: Option<String>,
) -> Result<Arc<ManagedCoreBackend>, CoreError> {
    let mut ipc = connect_tun_service(socket_override).await?;

    let binary_path = if socket_override.is_some() {
        fallback_test_bin.to_path_buf()
    } else {
        trusted_service_core_path(engine)
    };
    let expected_sha = sha256_file(&binary_path).ok();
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
            binary_path,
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
    use super::{AppPaths, AppStore, Preferences};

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
}
