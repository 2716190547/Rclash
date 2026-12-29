use futures::StreamExt;
#[cfg(rclash_desktop)]
use rclash_backend::autostart::{
    is_launch_at_login_enabled, set_launch_at_login, sync_launch_at_login_if_enabled,
};
use rclash_backend::{ExitIpInfo, ServiceProbeEntry, ServiceProbeStatus};
use rclash_core::config::Preferences;
use rclash_core::{
    models::{CoreConfig, EndpointHealth, ProxiesSnapshot, RoutingMode},
    traits::CoreBackend,
};
use rclash_state::{
    managed::{HostCommand, LocalStatus},
    EndpointSession, HostCapabilities, ModeRequest, Selection,
};
use rune::{App, AppHandle, AppSpec, Key, KeyEvent, Tx};
#[cfg(rclash_desktop)]
use rune::{CloseResponse, QuitCleanup, TrayEvent};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{runtime::Handle, task::JoinSet};

#[cfg(rclash_desktop)]
mod concord_updates;
mod connection;
#[cfg(rclash_desktop)]
pub mod desktop;
mod diagnostics;
pub mod endpoints;
mod lists;
mod local;
mod logs;
mod profiles;
mod proxies;
mod settings;
mod shell;
mod traffic;
#[cfg(rclash_desktop)]
mod tray;
#[cfg(windows)]
mod windows_memory;
use rclash_core::navigation::NavPage;

#[cfg(rclash_desktop)]
const GPU_RELEASE_DELAY: Duration = Duration::from_secs(if cfg!(windows) { 10 } else { 30 });

#[derive(Clone, Copy)]
enum Sidebar {
    BottomNav,
    Compact { collapsed: bool },
    Desktop,
}

#[derive(Default)]
struct PreferenceWriter {
    path: PathBuf,
    pending: std::sync::Mutex<Option<Preferences>>,
    writing: std::sync::Mutex<()>,
}

impl PreferenceWriter {
    fn flush(&self) -> Result<(), rclash_core::CoreError> {
        let _guard = self.writing.lock().unwrap();
        let pending = self.pending.lock().unwrap().take();
        if let Some(prefs) = pending {
            prefs.save_atomic(&self.path)?;
        }
        Ok(())
    }

    fn save_now(&self, prefs: &Preferences) -> Result<(), rclash_core::CoreError> {
        let _guard = self.writing.lock().unwrap();
        prefs.save_atomic(&self.path)?;
        self.pending.lock().unwrap().take();
        Ok(())
    }
}

#[cfg(all(test, rclash_desktop))]
#[test]
fn late_preferences_flush_cannot_overwrite_direct_save() {
    let dir = tempfile::tempdir().unwrap();
    let writer = PreferenceWriter {
        path: dir.path().join("prefs.toml"),
        ..Default::default()
    };
    let mut prefs = Preferences::default();
    writer.pending.lock().unwrap().replace(prefs.clone());
    prefs.managed_mixed_port = 12345;
    writer.save_now(&prefs).unwrap();
    writer.flush().unwrap();
    assert_eq!(
        Preferences::load_or_default(&writer.path).managed_mixed_port,
        12345
    );
}

struct Client {
    #[cfg(rclash_desktop)]
    window_requests: WindowRequests,
    #[cfg(all(debug_assertions, rclash_desktop))]
    mobile_preview: bool,
    #[cfg(all(debug_assertions, rclash_desktop))]
    size_preview: tk::SizePreview,
    app: AppHandle<Self>,
    runtime: Handle,
    tasks: JoinSet<()>,
    app_tasks: JoinSet<()>,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    updates: mobile::Updates,
    endpoints: Vec<Arc<dyn CoreBackend>>,
    active: usize,
    page: NavPage,
    settings_section: Option<settings::Section>,
    page_revision: u64,
    page_tasks: JoinSet<()>,
    data: diagnostics::Diagnostics,
    chart_hover: traffic::ChartHover,
    visible: bool,
    foreground: bool,
    refreshing: bool,
    followup: bool,
    search: rune::TextEdit,
    connection_query: rune::TextEdit,
    rules_query: rune::TextEdit,
    logs_query: rune::TextEdit,
    delay_url: rune::TextEdit,
    delay_timeout: rune::TextEdit,
    settings_error: Option<String>,
    bootstrap_error: Option<String>,
    theme_drafts: settings::ThemeDrafts,
    endpoint_name: rune::TextEdit,
    endpoint_url: rune::TextEdit,
    endpoint_secret: rune::TextEdit,
    secrets: Arc<dyn rclash_backend::profile_sync::SubscriptionSecrets>,
    profile_rollback: Option<rclash_core::config::ProfileIndex>,
    profiles: profiles::Library,
    local: local::Local,
    session: EndpointSession,
    config: CoreConfig,
    snapshot: Option<ProxiesSnapshot>,
    error: Option<String>,
    exit_ip: Option<ExitIpInfo>,
    exit_ip_loading: bool,
    exit_ip_error: Option<String>,
    service_probes: Vec<ServiceProbeEntry>,
    app_memory: rclash_backend::ProcessMemory,
    connected_at: Option<Instant>,
    route_revision: u64,
    preferences: Preferences,
    prefs_writer: Arc<PreferenceWriter>,
    lan_ip: Option<String>,
    lan_ip_copied_until: Option<f64>,
    shell_export_copied_until: Option<f64>,
    service_busy: bool,
    service_running: bool,
    service_notice: Option<String>,
    hotkey_recording: Option<rclash_core::hotkeys::HotkeyAction>,
    hotkey_conflict: Option<(
        rclash_core::hotkeys::HotkeyAction,
        String,
        rclash_core::hotkeys::HotkeyAction,
    )>,
    #[cfg(rclash_desktop)]
    geodb_statuses: Vec<rclash_backend::GeoDbFileStatus>,
    #[cfg(rclash_desktop)]
    geodb_busy: bool,
    #[cfg(rclash_desktop)]
    geodb_error: Option<String>,
    diff_preview: Option<profiles::DiffView>,
    diff_busy: bool,
    #[cfg(rclash_desktop)]
    core_settings: settings::CoreSettings,
    #[cfg(rclash_desktop)]
    core_download_busy: bool,
    #[cfg(rclash_desktop)]
    concord: concord_updates::Updates,
    #[cfg(rclash_desktop)]
    core_download_status: Option<String>,
    #[cfg(rclash_desktop)]
    app_update_busy: bool,
    #[cfg(rclash_desktop)]
    next_app_update_check: Instant,
    #[cfg(rclash_desktop)]
    app_update_status: Option<String>,
    #[cfg(rclash_desktop)]
    app_update_release: Option<rclash_backend::app_update::Release>,
    #[cfg(rclash_desktop)]
    app_update_package: Option<(String, rclash_backend::app_update::Package)>,
    #[cfg(rclash_desktop)]
    launch_at_login: bool,
    #[cfg(rclash_desktop)]
    tray: Option<tray::DesktopTray>,
    tray_available: bool,
    #[cfg(rclash_desktop)]
    menu_snapshot: Option<tray::AppMenuSnapshot>,
    #[cfg(rclash_desktop)]
    tray_traffic_revision: u64,
    #[cfg(rclash_desktop)]
    tray_traffic_task: JoinSet<()>,
    #[cfg(rclash_desktop)]
    tray_traffic_active: bool,
    #[cfg(rclash_desktop)]
    last_speed_rows: Option<[String; 2]>,
    sidebar: std::cell::Cell<Sidebar>,
    command_palette_open: bool,
    command_query: rune::TextEdit,
    system_reduce_motion: std::cell::Cell<bool>,
    #[cfg(any(windows, target_os = "linux"))]
    system_dark: std::cell::Cell<bool>,
    profiles_tab: profiles::ProfilesTab,
    profile_create_open: bool,
    profile_section: profiles::ProfileSection,
    chain_manager_open: bool,
    chain_manager_candidates: Vec<String>,
    dns_draft: settings::DnsDraft,
    dns_report: Option<String>,
    runtime_report: Option<String>,
    #[cfg(windows)]
    memory_trace: windows_memory::Trace,
}

impl Client {
    pub(crate) fn set_window_visible(&mut self, visible: bool) {
        // Rune can report a change in occlusion while the HWND is parked.
        #[cfg(windows)]
        if self.window_requests.parked {
            if !visible || self.window_requests.native_visible() != Some(true) {
                return;
            }
            self.window_requests.parked = false;
        }
        #[cfg(rclash_desktop)]
        if visible {
            self.window_requests.opening = false;
            #[cfg(windows)]
            self.window_requests.cleanup.abort_all();
        }
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        #[cfg(windows)]
        self.memory_trace.record_window(
            if visible { "visible" } else { "hidden" },
            self.window_requests.native.as_ref(),
        );
        if visible {
            #[cfg(not(any(target_os = "linux", target_os = "android")))]
            {
                self.app_memory = rclash_backend::current_process_memory();
            }
            self.sync_local();
            #[cfg(any(target_os = "android", target_os = "ios"))]
            self.resume_updates();
            if self.session.backend.is_some() && (!cfg!(windows) || !self.refreshing) {
                self.refresh_snapshot();
            }
            self.sync_page();
        } else {
            #[cfg(target_os = "android")]
            let idle = self.session.capabilities.shares_app_process
                && self.data.traffic_idle(Instant::now());
            self.stop_page();
            self.trim_inactive_content();
            #[cfg(windows)]
            self.schedule_heap_trim(GPU_RELEASE_DELAY);
            #[cfg(target_os = "android")]
            self.trim_android_memory(idle);
        }
        #[cfg(rclash_desktop)]
        self.sync_tray_traffic();
    }

    fn trim_inactive_content(&mut self) {
        if !self.visible || self.page != NavPage::Profiles {
            self.diff_preview = None;
            self.profiles.trim_editor_if_clean();
        }
        if !self.visible || self.page != NavPage::Connections {
            self.data.connections.release_active();
        }
        if !self.visible {
            self.data.release_rules();
            #[cfg(target_os = "android")]
            if self.session.capabilities.shares_app_process
                && self.session.can_release_proxy_snapshot()
            {
                self.snapshot = None;
            }
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        self.data.trim_history(self.visible.then_some(self.page));
        self.data.trim_caches();
        if let Some(backend) = &self.session.backend {
            backend.clear_idle_connections();
        }
        #[cfg(target_os = "ios")]
        self.runtime
            .spawn_blocking(rclash_core::trim_process_working_set);
    }

    fn trim_for_lightweight_mode(&mut self) {
        self.command_palette_open = false;
        self.command_query = Default::default();
        self.search = Default::default();
        self.connection_query = Default::default();
        self.rules_query = Default::default();
        self.logs_query = Default::default();
        self.diff_preview = None;
        self.close_chain_manager();
        self.data.trim_for_lightweight_mode();
        self.profiles.trim_for_lightweight_mode();
        if let Some(backend) = &self.session.backend {
            backend.clear_idle_connections();
        }
    }

    fn disconnect(&mut self) {
        self.clear_endpoint();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if self.visible && self.page == NavPage::Proxies {
            self.load_offline_proxies();
        }
    }

    fn clear_endpoint(&mut self) {
        self.tasks.abort_all();
        while self.tasks.try_join_next().is_some() {}
        self.stop_page();
        self.data = Default::default();
        self.session.disconnect();
        self.refreshing = false;
        self.followup = false;
        self.snapshot = None;
        self.profiles.chain = None;
        self.close_chain_manager();
        self.dns_report = None;
        self.runtime_report = None;
        self.config = CoreConfig {
            mode: self.preferences.routing_mode,
            ..Default::default()
        };
        self.error = None;
        self.exit_ip = None;
        self.exit_ip_loading = false;
        self.exit_ip_error = None;
        for probe in &mut self.service_probes {
            probe.status = ServiceProbeStatus::Idle;
            probe.generation = 0;
        }
        self.connected_at = None;
        #[cfg(any(windows, target_os = "linux", target_os = "android"))]
        self.start_home_timer();
        self.sync_desktop_chrome();
    }

    fn connect(&mut self, index: usize) {
        if index >= self.endpoints.len() {
            return;
        }
        self.clear_endpoint();
        self.active = index;
        if let Some(endpoint) = self.endpoints[index].endpoint() {
            self.preferences.active_endpoint_id = Some(endpoint.id.clone());
            self.save_preferences();
        }
        self.session.connect(
            self.endpoints[index].clone(),
            if self.local.host.is_some() && self.endpoints[index].capabilities().is_managed {
                HostCapabilities::DESKTOP
            } else {
                HostCapabilities::default()
            },
        );
        self.refresh_snapshot();
    }

    fn refresh_snapshot(&mut self) {
        // The local controller is queried again on show. Don't repopulate
        // a hidden Android window after a background profile update.
        #[cfg(target_os = "android")]
        if !self.visible && self.session.capabilities.shares_app_process {
            return;
        }
        if self.refreshing {
            self.followup = true;
            return;
        }
        let Some(request) = self.session.snapshot() else {
            return;
        };
        self.refreshing = true;
        let page_revision = self.page_revision;
        while self.tasks.try_join_next().is_some() {}
        let app = self.app.clone();
        self.tasks.spawn_on(
            async move {
                let snapshot = request.await;
                app.update_if(move |state, tx| {
                    let prev_health = state.session.health.clone();
                    let Some(update) = state.session.restore(snapshot) else {
                        return false;
                    };
                    state.refreshing = false;
                    #[cfg(target_os = "android")]
                    if !state.visible && state.session.capabilities.shares_app_process {
                        state.followup = false;
                        return false;
                    }
                    state.error = update.error;
                    let initial = state.snapshot.is_none();
                    if state.session.health != prev_health || initial {
                        tx.animated();
                    }
                    if let Some(proxies) = update.proxies {
                        if let Some(before) = &state.snapshot {
                            state.session.chain_delays.observe_groups(before, &proxies);
                        }
                        state.snapshot = Some(proxies);
                    }
                    if let Some(config) = update.config {
                        state.config = config;
                    }
                    let refresh_providers = state.visible
                        && state.page == NavPage::Proxies
                        && state.page_revision == page_revision;
                    if state.snapshot.is_some() && (initial || refresh_providers) {
                        state.sync_page();
                    } else if state.stream_plan().home {
                        state.ensure_home_probes();
                    }
                    if matches!(state.session.health, EndpointHealth::Connected) {
                        state.connected_at.get_or_insert_with(Instant::now);
                    }
                    if std::mem::take(&mut state.followup) || update.retry {
                        state.refresh_snapshot();
                    }
                    state.sync_desktop_chrome();
                    true
                });
            },
            &self.runtime,
        );
    }

    fn ensure_home_probes(&mut self) {
        if !matches!(self.session.health, EndpointHealth::Connected) {
            return;
        }
        if self.exit_ip.is_none() && self.exit_ip_error.is_none() {
            self.refresh_exit_ip();
        }
        self.probe_services(|probe| probe.status == ServiceProbeStatus::Idle);
    }

    fn refresh_exit_ip(&mut self) {
        #[cfg(all(debug_assertions, rclash_desktop))]
        if self.simulating_connection() {
            self.preview_exit();
            return;
        }
        if !matches!(self.session.health, EndpointHealth::Connected) || self.exit_ip_loading {
            return;
        }
        let proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        let epoch = self.session.epoch;
        let route = self.route_revision;
        let app = self.app.clone();
        self.exit_ip_loading = true;
        self.exit_ip_error = None;
        while self.page_tasks.try_join_next().is_some() {}
        self.page_tasks.spawn_on(
            async move {
                let info = rclash_backend::telemetry::fetch_exit_ip_detail(
                    proxy.as_deref(),
                    Duration::from_secs(4),
                )
                .await;
                app.update_if(move |state, tx| {
                    if state.session.epoch != epoch || state.route_revision != route {
                        return false;
                    }
                    tx.animated();
                    state.exit_ip_loading = false;
                    match info {
                        Ok(info) => state.exit_ip = Some(info),
                        Err(reason) => {
                            state.exit_ip = None;
                            state.exit_ip_error = Some(reason);
                        }
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    fn home_selector_group(&self) -> Option<&rclash_core::models::ProxyGroup> {
        rclash_state::proxies::home_selector_group(
            self.snapshot.as_ref()?,
            self.config.mode,
            &self.preferences,
            self.preferences.selected_proxy_group.as_deref(),
        )
    }

    fn probe_services(&mut self, include: impl Fn(&ServiceProbeEntry) -> bool) {
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let mut targets = Vec::new();
        for probe in &mut self.service_probes {
            if include(probe) && probe.status != ServiceProbeStatus::Probing {
                probe.status = ServiceProbeStatus::Probing;
                targets.push((probe.id, probe.url));
            }
        }
        if targets.is_empty() {
            return;
        }
        let local_proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        let target_node = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| {
                // Probe the actual outbound, independent of the group being browsed.
                let group = rclash_state::proxies::primary_group(
                    snapshot,
                    self.config.mode,
                    self.data.rules.catch_all_target(),
                    &self.preferences,
                )?;
                Some(snapshot.resolve_proxy(group).leaf().to_owned())
            })
            .unwrap_or_else(|| "DIRECT".to_owned());
        let timeout = self.preferences.delay_test_timeout_ms.clamp(1000, 8000);
        let epoch = self.session.epoch;
        let route = self.route_revision;
        while self.page_tasks.try_join_next().is_some() {}
        for (id, url) in targets {
            let backend = backend.clone();
            let proxy = local_proxy.clone();
            let target_node = target_node.clone();
            let app = self.app.clone();
            self.page_tasks.spawn_on(
                async move {
                    let status = rclash_backend::probe_service_url(
                        backend.as_ref(),
                        proxy.as_deref(),
                        &target_node,
                        url,
                        timeout,
                    )
                    .await;
                    app.update_if(move |state, tx| {
                        if state.session.epoch != epoch || state.route_revision != route {
                            return false;
                        }
                        let Some(probe) = state.service_probes.iter_mut().find(|p| p.id == id)
                        else {
                            return false;
                        };
                        tx.animated();
                        probe.status = status;
                        probe.generation = probe.generation.wrapping_add(1);
                        if let Some(token) = state.data.probe_region.mount_token() {
                            tx.retained_only(token);
                        }
                        true
                    });
                },
                &self.runtime,
            );
        }
    }

    fn route_changed(&mut self) {
        // Requests for the previous route can finish after the new ones, even
        // when the controller session and its epoch have not changed.
        self.route_revision = self.route_revision.wrapping_add(1);
        // Keep the previous mark dimmed during refresh so a country change
        // can crossfade directly instead of collapsing and reopening.
        self.exit_ip_loading = false;
        self.exit_ip_error = None;
        for probe in &mut self.service_probes {
            probe.status = ServiceProbeStatus::Idle;
        }
        if !self.stream_plan().home || !matches!(self.session.health, EndpointHealth::Connected) {
            self.exit_ip = None;
            return;
        }
        self.refresh_exit_ip();
        self.probe_services(|_| true);
    }

    fn save_preferences(&mut self) {
        let writer = self.prefs_writer.clone();
        if writer
            .pending
            .lock()
            .unwrap()
            .replace(self.preferences.clone())
            .is_some()
        {
            return;
        }
        let app = self.app.clone();
        self.runtime.spawn_blocking(move || {
            if let Err(error) = writer.flush() {
                app.update(move |state, _| state.settings_error = Some(error.to_string()));
            }
        });
    }

    fn toggle_sidebar(&mut self) {
        match self.sidebar.get() {
            Sidebar::BottomNav => {}
            Sidebar::Compact { collapsed } => {
                self.sidebar.set(Sidebar::Compact {
                    collapsed: !collapsed,
                });
            }
            Sidebar::Desktop => {
                self.preferences.sidebar_collapsed = !self.preferences.sidebar_collapsed;
                self.save_preferences();
            }
        }
    }

    fn close_command_palette(&mut self) {
        self.command_palette_open = false;
        self.command_query = Default::default();
    }

    fn reduce_motion(&self) -> bool {
        self.preferences.reduce_motion || self.system_reduce_motion.get()
    }

    fn power_active(&self) -> bool {
        if matches!(
            self.local.session.pending_command(),
            Some(HostCommand::Stop)
        ) {
            return false;
        }
        matches!(
            &self.session.health,
            rclash_core::models::EndpointHealth::Connected
        ) || matches!(self.local.session.status(), LocalStatus::Running(_))
    }

    fn simulating_connection(&self) -> bool {
        #[cfg(all(debug_assertions, rclash_desktop))]
        {
            self.mobile_preview && self.session.backend.is_none() && self.endpoints.is_empty()
        }
        #[cfg(not(all(debug_assertions, rclash_desktop)))]
        false
    }

    pub(crate) fn toggle_power(&mut self) {
        #[cfg(all(debug_assertions, rclash_desktop))]
        if self.simulating_connection() {
            self.toggle_preview();
            return;
        }
        if !cfg!(rclash_desktop)
            && self.session.backend.is_some()
            && !self.session.capabilities.is_managed
        {
            self.disconnect();
            // Return to the local dashboard if the user was inspecting another controller.
            if let Some(index) = self
                .endpoints
                .iter()
                .position(|b| b.capabilities().is_managed)
            {
                self.connect(index);
            }
            return;
        }
        if self.local.host.is_some()
            && matches!(self.local.session.status(), LocalStatus::Running(_))
        {
            // LocalSession serializes writes, but a focus query must not swallow Stop.
            self.local_command(HostCommand::Stop);
            return;
        }
        if self.local.host.is_some() {
            if let Some(profile) = self.profiles.active_for_host() {
                self.local_command(HostCommand::Start(profile));
                return;
            }
        }
        if self.local.session.busy() {
            return;
        }
        if self.endpoints.is_empty()
            || (cfg!(any(target_os = "android", rclash_ios_device)) && self.local.host.is_some())
        {
            self.profiles_tab = if self.local.host.is_some() {
                profiles::ProfilesTab::Managed
            } else {
                profiles::ProfilesTab::Endpoints
            };
            self.navigate(NavPage::Profiles);
        } else if self.session.backend.is_some() {
            self.disconnect();
        } else {
            self.connect(self.active);
        }
    }

    #[cfg(rclash_desktop)]
    fn update_geodb(&mut self) {
        if self.geodb_busy {
            return;
        }
        let manager = rclash_backend::GeoDbManager::new(self.profiles.paths());
        let proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        let mode = self.preferences.subscription_proxy_mode;
        self.geodb_busy = true;
        self.geodb_error = None;
        let app = self.app.clone();
        while self.app_tasks.try_join_next().is_some() {}
        self.app_tasks.spawn_on(
            async move {
                let result = manager.update_all_default(proxy.as_deref(), mode).await;
                let statuses = manager.statuses();
                app.update_if(move |state, _| {
                    state.geodb_busy = false;
                    state.geodb_statuses = statuses;
                    if let Err(error) = result {
                        state.geodb_error = Some(error.to_string());
                        state.error = Some(format!("GeoDB: {error}"));
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    fn preview_diff(&mut self) {
        if self.diff_busy || !self.visible || self.page != NavPage::Profiles {
            return;
        }
        let Some(profile) = self.profiles.index.active_profile_or_first() else {
            self.error = Some("Active profile is required for Diff".into());
            return;
        };
        let store = rclash_backend::ProfileStore::new(self.profiles.paths());
        let revision = self.page_revision;
        let profile_id = profile.id.clone();
        let base = store.profile_file_path(profile);
        let runtime = store.paths().runtime_config_file();
        self.diff_busy = true;
        self.diff_preview = None;
        let app = self.app.clone();
        while self.page_tasks.try_join_next().is_some() {}
        self.page_tasks.spawn_on(
            async move {
                let diff = tokio::task::spawn_blocking(move || {
                    rclash_backend::diff::preview_yaml_files(&base, &runtime)
                })
                .await;
                app.update_if(move |state, _| {
                    if state.page_revision != revision {
                        return false;
                    }
                    state.diff_busy = false;
                    if !state.profiles.show_diff
                        || !state
                            .profiles
                            .index
                            .active_profile_or_first()
                            .is_some_and(|active| active.id == profile_id)
                    {
                        return false;
                    }
                    match diff {
                        Ok(Ok(preview)) => state.diff_preview = Some(preview.into()),
                        Ok(Err(error)) => state.error = Some(error),
                        Err(error) => state.error = Some(error.to_string()),
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    #[cfg(rclash_desktop)]
    fn start_app_updates(&mut self) {
        if self.local.host.is_none() || !rclash_backend::app_update::configured() {
            return;
        }
        self.restore_app_update();
        let app = self.app.clone();
        self.app_tasks.spawn_on(
            async move {
                tokio::time::sleep(Duration::from_secs(30)).await;
                loop {
                    let (delay_tx, delay_rx) = tokio::sync::oneshot::channel();
                    app.update_if(move |state, _| {
                        const RETRY: Duration = Duration::from_secs(5 * 60);
                        let now = Instant::now();
                        let (delay, changed) = if state.app_update_busy {
                            (RETRY, false)
                        } else if state.app_update_package.is_some() {
                            state.install_app_update();
                            (RETRY, true)
                        } else if now < state.next_app_update_check {
                            (state.next_app_update_check - now, false)
                        } else {
                            (RETRY, state.request_app_update(true))
                        };
                        let _ = delay_tx.send(delay);
                        changed
                    });
                    let Ok(delay) = delay_rx.await else {
                        break;
                    };
                    tokio::time::sleep(delay).await;
                }
            },
            &self.runtime,
        );
    }

    #[cfg(rclash_desktop)]
    fn restore_app_update(&mut self) {
        if self.app_update_busy || !rclash_backend::app_updater::can_install() {
            return;
        }
        self.app_update_busy = true;
        let paths = self.profiles.paths();
        let beta = self.preferences.beta_updates;
        let app = self.app.clone();
        while self.app_tasks.try_join_next().is_some() {}
        self.app_tasks.spawn_on(
            async move {
                let result = tokio::task::spawn_blocking(move || {
                    rclash_backend::app_update::restore(&paths, beta)
                })
                .await;
                app.update(move |state, _| {
                    state.app_update_busy = false;
                    if let Ok(Ok(Some((version, package)))) = result {
                        state.app_update_status = Some(format!("Rclash {version} 更新包已验证"));
                        state.app_update_package = Some((version, package));
                    }
                });
            },
            &self.runtime,
        );
    }

    #[cfg(rclash_desktop)]
    fn check_app_update(&mut self) {
        self.request_app_update(false);
    }

    #[cfg(rclash_desktop)]
    fn request_app_update(&mut self, automatic: bool) -> bool {
        if self.app_update_busy
            || self.app_update_package.is_some()
            || !rclash_backend::app_update::configured()
        {
            return false;
        }
        let proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        self.app_update_busy = true;
        // Manual checks also start a new interval. Keep the result visible independently.
        self.next_app_update_check = Instant::now() + Duration::from_secs(6 * 3600);
        self.app_update_status = None;
        let include_beta = self.preferences.beta_updates;
        let app = self.app.clone();
        while self.app_tasks.try_join_next().is_some() {}
        self.app_tasks.spawn_on(
            async move {
                let result =
                    rclash_backend::app_update::check(proxy.as_deref(), include_beta).await;
                app.update_if(move |state, _| {
                    state.app_update_busy = false;
                    let found = matches!(&result, Ok(Some(_)));
                    state.app_update_status = Some(match result {
                        Ok(Some(release)) => {
                            let version = release.version.clone();
                            state.app_update_release = Some(release);
                            format!("发现版本 {version}")
                        }
                        Ok(None) => {
                            state.app_update_release = None;
                            format!("已是最新版本（{}）", env!("CARGO_PKG_VERSION"))
                        }
                        Err(error) => format!("更新检查失败：{error}"),
                    });
                    if automatic && found && rclash_backend::app_updater::can_install() {
                        state.download_app_update_inner(true);
                    }
                    true
                });
            },
            &self.runtime,
        );
        true
    }

    #[cfg(rclash_desktop)]
    fn toggle_launch_at_login(&mut self) -> bool {
        if self.local.host.is_none() {
            return false;
        }
        let enabled = !self.launch_at_login;
        match set_launch_at_login(enabled) {
            Ok(()) => {
                self.launch_at_login = enabled;
                self.settings_error = None;
                true
            }
            Err(error) => {
                self.settings_error = Some(error);
                false
            }
        }
    }

    #[cfg(rclash_desktop)]
    fn download_app_update(&mut self) {
        self.download_app_update_inner(false);
    }

    #[cfg(rclash_desktop)]
    fn download_app_update_inner(&mut self, install_after_download: bool) {
        if self.app_update_busy {
            return;
        }
        let Some(release) = self.app_update_release.take() else {
            self.check_app_update();
            return;
        };
        let version = release.version.clone();
        let paths = self.profiles.paths();
        let proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        self.app_update_busy = true;
        self.app_update_status = Some(format!("正在下载 Rclash {}", version));
        let app = self.app.clone();
        self.app_tasks.spawn_on(
            async move {
                let result = release.download(&paths, proxy.as_deref()).await;
                app.update_if(move |state, _| {
                    state.app_update_busy = false;
                    state.app_update_status = Some(match result {
                        Ok(package) => {
                            state.app_update_package = Some((version.clone(), package));
                            format!("Rclash {version} 更新包已下载")
                        }
                        Err(error) => {
                            state.app_update_release = Some(release);
                            format!("更新下载失败：{error}")
                        }
                    });
                    if install_after_download && state.app_update_package.is_some() {
                        state.install_app_update();
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    #[cfg(rclash_desktop)]
    fn install_app_update(&mut self) {
        if self.app_update_busy {
            return;
        }
        if self.profiles.is_busy()
            || self.service_busy
            || self.core_download_busy
            || self.local.session.busy()
        {
            self.app_update_status = Some(
                rclash_core::i18n::I18nStrings::for_locale(self.preferences.effective_locale())
                    .update_busy
                    .into(),
            );
            return;
        }
        if !rclash_backend::app_updater::can_install() {
            self.app_update_status =
                Some("当前 Rune 安装位置不支持应用内安装，请使用对应平台安装包".into());
            return;
        }
        let (Some((version, package)), Some(host)) =
            (self.app_update_package.clone(), self.local.host.clone())
        else {
            self.app_update_status = Some("更新安装需要正在运行的本机托管内核".into());
            return;
        };
        let preferences = self.preferences.clone();
        let paths = self.profiles.paths();
        let app = self.app.clone();
        self.app_update_busy = true;
        self.app_update_status = Some("正在确认本机代理状态".into());
        self.app_tasks.spawn_on(
            async move {
                let result = async {
                    verify_update_proxy(host.as_ref(), &preferences).await?;
                    let stage = tokio::task::spawn_blocking(move || {
                        rclash_backend::app_updater::prepare(package)
                    })
                    .await
                    .map_err(|error| rclash_core::CoreError::Validation(error.to_string()))??;
                    let core = rclash_backend::resolve_core_binary_for_engine(
                        &paths,
                        preferences.core_engine,
                        preferences.core_channel,
                        preferences.custom_core_path.as_deref(),
                    )
                    .ok_or_else(|| rclash_core::CoreError::NotFound("Managed core".into()))?;
                    let running = host.running_binary_path().await;
                    stage
                        .prepare_core(&preferences, &paths, &core.path, running.as_deref())
                        .await?;
                    // Staging can take time, so confirm takeover and the local port again.
                    verify_update_proxy(host.as_ref(), &preferences).await?;
                    let target_version = version;
                    let prefs = preferences.clone();
                    let handoff =
                        tokio::task::spawn_blocking(move || stage.arm(&target_version, &prefs))
                            .await
                            .map_err(|error| {
                                rclash_core::CoreError::Validation(error.to_string())
                            })??;
                    Ok::<_, rclash_core::CoreError>(handoff)
                }
                .await;
                app.update(move |state, _| {
                    state.app_update_busy = false;
                    match result {
                        Ok(handoff) => {
                            if state.preferences != preferences
                                || state.profiles.is_busy()
                                || state.service_busy
                                || state.core_download_busy
                                || state.local.session.busy()
                            {
                                state.app_update_status =
                                    Some("设置在更新准备期间发生变化，已取消交接".into());
                                drop(handoff);
                            } else if let Err(error) = state.prefs_writer.save_now(&preferences) {
                                state.app_update_status = Some(format!("保存设置失败：{error}"));
                                drop(handoff);
                            } else if let Err(error) = handoff.commit() {
                                state.app_update_status = Some(format!("更新交接失败：{error}"));
                            } else {
                                state.app_update_status =
                                    Some("更新已准备，正在退出以完成安装".into());
                                state.app.request_quit();
                            }
                        }
                        Err(rclash_core::CoreError::InvalidUpdatePackage) => {
                            state.app_update_package = None;
                            state.app_update_status =
                                Some("更新包校验失败，请重新检查更新并下载".into());
                        }
                        Err(error) => {
                            state.app_update_status = Some(format!("更新安装准备失败：{error}"))
                        }
                    }
                });
            },
            &self.runtime,
        );
    }

    #[cfg(rclash_desktop)]
    fn download_core(&mut self) {
        if self.core_download_busy || !self.preferences.core_engine.uses_manifest_downloader() {
            return;
        }
        let engine = self.preferences.core_engine;
        let channel = self.preferences.core_channel;
        if channel == rclash_core::config::CoreChannel::Custom {
            self.error = Some("Custom core channel has no release download".into());
            return;
        }
        let paths = self.profiles.paths();
        let proxy = self
            .session
            .local_proxy_addr(&self.config, self.preferences.managed_mixed_port);
        let mode = self.preferences.subscription_proxy_mode;
        self.core_settings.error = None;
        self.core_download_busy = true;
        self.core_download_status = None;
        let app = self.app.clone();
        while self.app_tasks.try_join_next().is_some() {}
        self.app_tasks.spawn_on(
            async move {
                let result = rclash_backend::CoreReleaseManager::for_engine(engine)
                    .download_and_install_for_engine(
                        &paths,
                        engine,
                        channel,
                        proxy.as_deref(),
                        mode,
                    )
                    .await;
                app.update_if(move |state, _| {
                    state.core_download_busy = false;
                    match result {
                        Ok((_, version)) => {
                            state.refresh_core_source_async();
                            state.core_download_status = Some(version);
                        }
                        Err(error) => state.core_settings.error = Some(error.to_string()),
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    fn change_mode(&mut self, mode: RoutingMode) {
        #[cfg(all(debug_assertions, rclash_desktop))]
        if self.simulating_connection() {
            self.config.mode = mode;
            return;
        }
        self.error = None;
        if let Some(request) = self.session.begin_mode(mode) {
            self.send_mode(request);
        }
    }

    fn send_mode(&mut self, request: ModeRequest) {
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        while self.tasks.try_join_next().is_some() {}
        let app = self.app.clone();
        self.tasks.spawn_on(
            async move {
                let result = request.execute(backend.as_ref()).await;
                app.update_if(move |state, _| {
                    let Some(update) = state.session.finish_mode(
                        request,
                        result,
                        &mut state.config,
                        &mut state.preferences,
                    ) else {
                        return false;
                    };
                    if update.save {
                        state.save_preferences();
                    }
                    let failed = update.error.is_some();
                    if let Some(error) = update.error {
                        state.error = Some(error);
                    }
                    if let Some(next) = update.next {
                        state.send_mode(next);
                    } else if !failed {
                        state.route_changed();
                    }
                    state.sync_desktop_chrome();
                    true
                });
            },
            &self.runtime,
        );
    }

    fn measure(&mut self, names: &[impl AsRef<str>]) {
        #[cfg(all(debug_assertions, rclash_desktop))]
        if self.simulating_connection() {
            self.measure_preview(names);
            return;
        }
        let (Some(backend), Some(snapshot)) =
            (self.session.backend.clone(), self.snapshot.as_ref())
        else {
            return;
        };
        let requests = self.session.begin_delays(
            snapshot,
            names.iter().map(AsRef::as_ref).filter(|name| {
                names.len() == 1 || !name.starts_with(rclash_core::models::AUTO_NODE_PREFIX)
            }),
        );
        if requests.is_empty() {
            return;
        }
        self.error = None;
        let mut results = rclash_state::delay::measure_delays(
            backend,
            requests,
            self.preferences.delay_test_url.clone(),
            self.preferences.delay_test_timeout_ms,
        )
        .ready_chunks(rclash_state::delay::GROUP_DELAY_TEST_CONCURRENCY);
        let app = self.app.clone();
        let epoch = self.session.epoch;
        while self.tasks.try_join_next().is_some() {}
        self.tasks.spawn_on(
            async move {
                while let Some(batch) = results.next().await {
                    app.update_if(move |state, tx| {
                        if state.session.epoch != epoch {
                            return false;
                        }
                        let Some(snapshot) = state.snapshot.as_mut() else {
                            return false;
                        };
                        for (request, result) in batch {
                            if let Err(
                                err @ (rclash_core::CoreError::Unauthorized
                                | rclash_core::CoreError::Transport(_)),
                            ) = &result
                            {
                                state.error =
                                    Some(rclash_core::buffers::redact_secrets(&err.to_string()));
                            }
                            state.session.finish_delay_result(request, result, snapshot);
                        }
                        tx.animated();
                        snapshot.recompute_group_delays();
                        true
                    });
                }
            },
            &self.runtime,
        );
    }

    fn select(&mut self, group: String, node: String) {
        self.error = None;
        self.session.chain_delays.invalidate();
        #[cfg(all(debug_assertions, rclash_desktop))]
        if self.simulating_connection() {
            if let Some(target) = self
                .snapshot
                .as_mut()
                .and_then(|s| s.groups.iter_mut().find(|g| g.name == group))
            {
                if target.all.iter().any(|n| n == &node) {
                    target.now = node;
                    self.preview_exit();
                }
            }
            return;
        }
        if let Some(request) = self.session.selections.begin(group, node) {
            self.send(request);
        }
    }

    fn test_chain_delay(&mut self, name: String) {
        if self.profiles.is_busy()
            || self.preferences.core_engine != rclash_core::config::CoreEngine::Concord
            || !self.local.can_activate()
            || self.local.can_edit()
            || !self
                .chain_profile()
                .is_some_and(|profile| profile.proxy_chains.contains_key(&name))
        {
            return;
        }
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let Some(probe) = self.session.begin_chain_delay(name) else {
            return;
        };
        let url = self.preferences.delay_test_url.clone();
        let timeout = self.preferences.delay_test_timeout_ms;
        let app = self.app.clone();
        while self.tasks.try_join_next().is_some() {}
        self.tasks.spawn_on(
            async move {
                let delay = probe.execute(backend.as_ref(), url, timeout).await;
                app.update_if(move |s, _| s.session.finish_chain_delay(probe, delay));
            },
            &self.runtime,
        );
    }

    fn send(&mut self, request: Selection) {
        while self.tasks.try_join_next().is_some() {}
        let app = self.app.clone();
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        self.tasks.spawn_on(
            async move {
                let result = request.execute(backend.as_ref()).await;
                app.update_if(move |state, _| {
                    let Some(snapshot) = state.snapshot.as_mut() else {
                        return false;
                    };
                    let Some(update) = state.session.selections.finish(
                        request,
                        result,
                        snapshot,
                        &mut state.preferences,
                    ) else {
                        return false;
                    };
                    if update.save {
                        state.save_preferences();
                    }
                    let failed = update.error.is_some();
                    if let Some(error) = update.error {
                        state.error = Some(error);
                    }
                    if let Some(next) = update.next {
                        state.send(next);
                    } else if !failed {
                        state.route_changed();
                    }
                    state.sync_desktop_chrome();
                    true
                });
            },
            &self.runtime,
        );
    }

    fn effective_tun_enabled(&self) -> bool {
        match self.local.session.status() {
            LocalStatus::Running(takeover) if self.session.capabilities.is_managed => takeover.tun,
            _ => self.config.tun.as_ref().is_some_and(|tun| tun.enable),
        }
    }

    fn effective_sysproxy_enabled(&self) -> bool {
        match self.local.session.status() {
            LocalStatus::Running(takeover) if self.session.capabilities.is_managed => {
                takeover.system_proxy
            }
            _ => self.session.backend.is_some() && self.preferences.sysproxy_enabled,
        }
    }

    fn sync_desktop_chrome(&mut self) {
        #[cfg(rclash_desktop)]
        {
            self.sync_tray();
            self.sync_app_menus();
            self.sync_tray_traffic();
        }
    }
}

#[cfg(rclash_desktop)]
impl Client {
    fn tray_snapshot(&self) -> tray::TraySnapshot {
        let selector_groups = self
            .snapshot
            .as_ref()
            .map(|snap| {
                rclash_state::proxies::tray_groups(snap, self.config.mode, &self.preferences)
            })
            .unwrap_or_default();
        let connected = matches!(self.session.health, EndpointHealth::Connected);
        let active_outbound = if connected {
            self.snapshot.as_ref().and_then(|snap| {
                let group = rclash_state::proxies::primary_group(
                    snap,
                    self.config.mode,
                    self.data.rules.catch_all_target(),
                    &self.preferences,
                )?;
                let resolved = snap.resolve_proxy(group);
                let first = resolved.chain()[0];
                Some(if resolved.chain().len() == 1 {
                    first.to_owned()
                } else {
                    format!("{first} → {}", resolved.leaf())
                })
            })
        } else {
            None
        };
        let mixed_port = if self.config.mixed_port > 0 {
            self.config.mixed_port
        } else if self.session.capabilities.is_managed {
            self.preferences.managed_mixed_port
        } else {
            0
        };
        tray::TraySnapshot {
            #[cfg(any(windows, target_os = "linux"))]
            accent: {
                let c = shell::palette_spec(&self.preferences, self.system_dark.get()).accent;
                [c.r, c.g, c.b]
            },
            #[cfg(target_os = "macos")]
            accent: [0; 3],
            routing_mode: self.config.mode,
            capabilities: self.session.capabilities,
            connected,
            is_reconnecting: matches!(self.session.health, EndpointHealth::Reconnecting),
            sysproxy_enabled: self.effective_sysproxy_enabled(),
            tun_enabled: self.effective_tun_enabled(),
            mixed_port,
            active_outbound,
            selector_groups,
            auto_exits: self
                .snapshot
                .iter()
                .flat_map(|snap| &snap.groups)
                .filter(|g| g.name.starts_with(rclash_core::models::AUTO_NODE_PREFIX))
                .map(|g| (g.name.clone(), g.now.clone()))
                .collect(),
            locale: self.preferences.effective_locale(),
        }
    }

    fn app_menu_snapshot(&self) -> tray::AppMenuSnapshot {
        let connected = self.power_active();
        tray::AppMenuSnapshot {
            locale: self.preferences.effective_locale(),
            connected,
            is_managed: self.local.host.is_some(),
            routing_mode: self.config.mode,
            can_change_mode: !connected || self.session.capabilities.allow_runtime_config_patch,
            can_control_sysproxy: self.session.capabilities.can_control_sysproxy,
            sysproxy_enabled: self.effective_sysproxy_enabled(),
            can_control_tun: self.session.capabilities.can_control_tun,
            tun_enabled: self.effective_tun_enabled(),
        }
    }

    fn sync_tray(&mut self) {
        if !self.tray_available {
            return;
        }
        let next = self.tray_snapshot();
        if let Some(tray) = &mut self.tray {
            tray.sync(next, self.last_speed_rows.as_ref());
        }
    }

    fn sync_app_menus(&mut self) {
        let next = self.app_menu_snapshot();
        if self.menu_snapshot.as_ref() == Some(&next) {
            return;
        }
        let _ = self.app.set_menu(tray::build_app_menu_items(&next));
        self.menu_snapshot = Some(next);
    }

    fn tray_speed_enabled(&self) -> bool {
        cfg!(target_os = "macos")
            && self.preferences.macos_menubar_speed
            && self.tray_available
            && self.session.backend.is_some()
    }

    fn update_tray_speed(&mut self, sample: Option<rclash_core::models::TrafficSample>) {
        let rows = sample
            .filter(|_| self.tray_speed_enabled())
            .map(|sample| rclash_core::formatting::format_speed_rows(sample.up, sample.down));
        if self.last_speed_rows == rows {
            return;
        }
        let Some(tray) = self.tray.as_ref() else {
            return;
        };
        let icon = tray.snapshot.icon(rows.as_ref());
        let tray = &tray.handle;
        if tray.set_icon(icon).is_ok() {
            match &rows {
                Some([up, down]) => tray.set_accessibility_label(format!("Rclash {up} {down}")),
                None => tray.set_accessibility_label("Rclash"),
            }
            self.last_speed_rows = rows;
        }
    }

    fn sync_tray_traffic(&mut self) {
        if !self.stream_plan().tray_traffic {
            if self.tray_traffic_active {
                self.tray_traffic_revision = self.tray_traffic_revision.wrapping_add(1);
                self.tray_traffic_task.abort_all();
                while self.tray_traffic_task.try_join_next().is_some() {}
                self.tray_traffic_active = false;
            }
            if !self.tray_speed_enabled() {
                self.update_tray_speed(None);
            }
            return;
        }
        if self.tray_traffic_active {
            return;
        }
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let mut stream = backend.subscribe_traffic();
        let revision = self.tray_traffic_revision;
        let epoch = self.session.epoch;
        let app = self.app.clone();
        self.tray_traffic_active = true;
        self.tray_traffic_task.spawn_on(
            async move {
                while let Some(item) = stream.next().await {
                    let sample = item.ok();
                    let (sent, received) = tokio::sync::oneshot::channel();
                    app.update_if(move |s, _| {
                        if s.tray_traffic_revision != revision || s.session.epoch != epoch {
                            return false;
                        }
                        s.update_tray_speed(sample);
                        let _ = sent.send(());
                        false
                    });
                    if received.await.is_err() {
                        break;
                    }
                }
                app.update_if(move |s, _| {
                    if s.tray_traffic_revision == revision && s.session.epoch == epoch {
                        s.tray_traffic_active = false;
                        s.update_tray_speed(None);
                    }
                    false
                });
            },
            &self.runtime,
        );
    }

    fn handle_tray_menu(&mut self, id: &str) -> bool {
        match id {
            "mode:rule" => self.change_mode(RoutingMode::Rule),
            "mode:global" => self.change_mode(RoutingMode::Global),
            "mode:direct" => self.change_mode(RoutingMode::Direct),
            "toggle:sysproxy" => self.toggle_takeover(false),
            "toggle:tun" => self.toggle_takeover(true),
            other => {
                let Some(rest) = other.strip_prefix("select:") else {
                    return false;
                };
                let Some((g_idx, n_idx)) = rest.split_once(':') else {
                    return false;
                };
                let (Ok(g_idx), Ok(n_idx)) = (g_idx.parse::<usize>(), n_idx.parse::<usize>())
                else {
                    return false;
                };
                let target = self
                    .tray
                    .as_ref()
                    .and_then(|tray| tray.snapshot.selector_groups.get(g_idx))
                    .and_then(|(group, _, nodes)| {
                        nodes
                            .get(n_idx)
                            .map(|node| (group.clone(), node.to_string()))
                    });
                let Some((group, node)) = target else {
                    return false;
                };
                self.select(group, node);
            }
        }
        true
    }
}

impl Client {
    fn set_zoom(&mut self, zoom: f32) {
        let next = ((zoom.clamp(0.75, 1.5)) * 100.0).round() / 100.0;
        if (self.preferences.ui_zoom - next).abs() > f32::EPSILON {
            self.preferences.ui_zoom = next;
            self.save_preferences();
        }
    }

    fn adjust_zoom(&mut self, delta: f32) {
        self.set_zoom(self.preferences.ui_zoom + delta);
    }
}

#[cfg(rclash_desktop)]
async fn verify_update_proxy(
    host: &dyn rclash_state::managed::ManagedHost,
    preferences: &Preferences,
) -> Result<(), rclash_core::CoreError> {
    use rclash_core::CoreError;
    match host.status().await? {
        LocalStatus::Running(takeover)
            if takeover.system_proxy == preferences.sysproxy_enabled
                && takeover.tun == preferences.tun_enabled => {}
        _ => {
            return Err(CoreError::Validation(
                "无法确认本机代理仍在线，已取消应用更新".into(),
            ))
        }
    }
    tokio::time::timeout(
        Duration::from_secs(2),
        tokio::net::TcpStream::connect(("127.0.0.1", preferences.managed_mixed_port)),
    )
    .await
    .map_err(|_| CoreError::Validation("本机代理端口无响应，已取消应用更新".into()))??;
    Ok(())
}

#[cfg(rclash_desktop)]
fn start_in_tray(preferences: &Preferences, tray_shown: Option<bool>) -> bool {
    // Login registration only controls whether the OS launches us. On Linux
    // a pending tray probe can still fall back to a window via HostChanged.
    preferences.silent_start && tray_shown != Some(false)
}

#[cfg(all(test, rclash_desktop))]
#[test]
fn silent_start_is_independent_of_login_registration_and_requires_a_tray() {
    let mut prefs = Preferences::default();
    assert!(!prefs.silent_start);
    for login in [false, true] {
        prefs.launch_at_login = login;
        for silent in [false, true] {
            prefs.silent_start = silent;
            assert_eq!(start_in_tray(&prefs, Some(true)), silent);
            assert_eq!(start_in_tray(&prefs, None), silent);
            assert!(!start_in_tray(&prefs, Some(false)));
        }
    }
}

pub fn run(
    endpoints: Vec<Arc<dyn CoreBackend>>,
    runtime: Handle,
    paths: rclash_core::config::AppPaths,
    secrets: Arc<dyn rclash_backend::profile_sync::SubscriptionSecrets>,
    host: Option<Arc<dyn rclash_state::managed::ManagedHost>>,
    bootstrap_error: Option<String>,
) {
    #[cfg(windows)]
    let trace = windows_memory::Trace::start(&runtime, paths.config_dir.join("window-memory.txt"));
    #[cfg(windows)]
    trace.record("ui_start");
    let preferences_path = paths.preferences_file();
    let fresh_preferences = !preferences_path.exists();
    let mut preferences = Preferences::load_or_default(&preferences_path);
    if fresh_preferences {
        // Rune 的桌面首屏沿用 GPUI 的紧凑图标栏。
        preferences.sidebar_collapsed = true;
    }
    let mut endpoints = endpoints;
    let startup_error = endpoints::restore_saved_endpoints(
        &mut endpoints,
        &preferences.endpoints,
        secrets.as_ref(),
    );
    let active = preferences
        .active_endpoint_id
        .as_deref()
        .and_then(|id| {
            endpoints
                .iter()
                .position(|backend| backend.endpoint().is_some_and(|endpoint| endpoint.id == id))
        })
        .unwrap_or(0);
    let page = NavPage::Home;
    // Only --mobile-preview starts a desktop fixture without any endpoints.
    let mobile_preview =
        cfg!(all(debug_assertions, rclash_desktop)) && host.is_none() && endpoints.is_empty();
    let mut spec = AppSpec::without_init(
        if mobile_preview {
            "Rclash · Mobile Preview"
        } else if host.is_some() {
            "Rclash"
        } else {
            "Rclash Rune"
        },
        if mobile_preview {
            tk::PREVIEW_WINDOW_SIZE
        } else {
            tk::WINDOW_DEFAULT_SIZE
        },
        shell::view,
    );
    #[cfg(rclash_desktop)]
    {
        #[cfg(debug_assertions)]
        let min_width = tk::PREVIEW_MIN_W;
        #[cfg(not(debug_assertions))]
        let min_width = tk::WINDOW_MIN_W;
        spec.min_size = Some((min_width, tk::WINDOW_MIN_H));
    }
    spec.on_key = Some(on_key);
    spec.poll = Some(Client::poll_log_feedback);
    // Rune's CJK coverage preloader asks CoreText for system CJK fonts before
    // consulting `script_fallback` families. CoreText resolves Chinese to the
    // `hvgl`-only `.PingFang UI` (`PrivateFrameworks/.../PingFangUI.ttc`), which is
    // outside Rune's mmap allowlist and gets copied whole into a 61 MB heap blob
    // retained by the shared font collection. Listing `PingFang SC` (a CFF
    // MobileAsset inside the mmap allowlist) at the end of both slots satisfies
    // coverage checks locally while keeping Inter/mono ahead for Latin text.
    #[cfg(target_vendor = "apple")]
    {
        spec.families = ("Inter, PingFang SC", "ui-monospace, PingFang SC");
    }
    // The dashboard already uses mono for traffic totals. Rune's ui-monospace
    // loads the faces of Cascadia Mono, Consolas and Courier New together.
    // Keep that fallback on Windows installations without the standard face.
    #[cfg(windows)]
    if std::env::var_os("SystemRoot")
        .is_some_and(|root| PathBuf::from(root).join(r"Fonts\consola.ttf").is_file())
    {
        spec.families.1 = "Consolas";
    }
    #[cfg(all(debug_assertions, rclash_desktop))]
    if host.is_none() {
        // Rune preview scenes only change the isolated fixture state.
        spec.scenes = &[
            ("settings", |s: &mut Client| s.navigate(NavPage::Settings)),
            ("logs", |s: &mut Client| s.navigate(NavPage::Logs)),
            ("logs-paused", |s: &mut Client| {
                use rclash_core::models::{LogEntry, LogLevel};
                s.navigate(NavPage::Logs);
                s.preferences.managed_log_level = LogLevel::Info;
                for (level, message) in [
                    (LogLevel::Info, "[Config] Loaded 16 rules"),
                    (LogLevel::Debug, "[DNS] Cached response"),
                    (LogLevel::Warning, "[Provider] Local cache is out of date"),
                    (
                        LogLevel::Info,
                        "[TCP] example.invalid:443 matched rule MATCH via 常用代理",
                    ),
                    (LogLevel::Error, "[DNS] example.invalid: request timed out"),
                ] {
                    s.data.push_log(LogEntry {
                        level,
                        payload: message.into(),
                        ..Default::default()
                    });
                }
                s.data.toggle_log_pause();
                s.data.selected_log = s.data.logs.filtered(LogLevel::Info, "TCP").pop_front();
            }),
            ("settings-zoom", |s: &mut Client| {
                s.preferences.theme_mode = rclash_core::config::ThemeMode::Light;
                s.preferences.palette = rclash_core::config::CUSTOM_PALETTE_ID.into();
                s.preferences.ui_zoom = 1.5;
                s.preferences.locale = Some(rclash_core::config::SupportedLocale::De);
                s.delay_timeout = rune::TextEdit::new("499");
                s.core_settings.preview_custom();
                s.open_settings(settings::Section::Appearance);
            }),
            ("settings-light", |s: &mut Client| {
                s.preferences.theme_mode = rclash_core::config::ThemeMode::Light;
                s.open_settings(settings::Section::Appearance);
            }),
            ("settings-core", |s: &mut Client| {
                s.preferences.theme_mode = rclash_core::config::ThemeMode::Light;
                s.core_settings.preview_custom();
                s.open_settings(settings::Section::Core);
            }),
            ("settings-custom", |s: &mut Client| {
                s.preferences.theme_mode = rclash_core::config::ThemeMode::Dark;
                s.preferences.palette = rclash_core::config::CUSTOM_PALETTE_ID.into();
                s.preferences.sidebar_collapsed = false;
                s.open_settings(settings::Section::Appearance);
            }),
            ("settings-color", |s: &mut Client| {
                s.preferences.theme_mode = rclash_core::config::ThemeMode::Light;
                s.preferences.palette = rclash_core::config::CUSTOM_PALETTE_ID.into();
                s.open_settings(settings::Section::Appearance);
                s.theme_drafts.selected.set(Some((false, 5)));
            }),
            ("settings-color-dark", |s: &mut Client| {
                s.preferences.theme_mode = rclash_core::config::ThemeMode::Dark;
                s.preferences.palette = rclash_core::config::CUSTOM_PALETTE_ID.into();
                s.open_settings(settings::Section::Appearance);
                s.theme_drafts.selected.set(Some((true, 5)));
            }),
        ];
    }
    #[cfg(rclash_desktop)]
    if host.is_some() {
        sync_launch_at_login_if_enabled(preferences.launch_at_login);
    }
    #[cfg(rclash_desktop)]
    if host.is_some() {
        record_desktop_panics(paths.config_dir.join("panic-diagnostic.txt"));
    }
    let app = client_app(spec)
        .on_rest(on_rest)
        .on_memory_warning(on_memory_warning)
        .on_active_trim(on_active_trim);
    // Request two swapchain images on DX12/Vulkan (subject to surface limits).
    // Metal keeps three to avoid blocking continuous scrolling on scanout.
    #[cfg(any(windows, target_os = "linux"))]
    let app = app.frame_latency(1);
    #[cfg(any(target_os = "ios", target_os = "android"))]
    let app = app.on_back_gesture(|s, event, _| {
        if s.settings_section.is_none() || s.command_palette_open {
            return false;
        }
        if event == rune::BackGestureEvent::Committed {
            s.navigate(NavPage::Settings);
        }
        true
    });
    let app = app.on_visibility(|s, visible, _| {
        s.set_window_visible(visible);
    });
    #[cfg(target_os = "windows")]
    rune::set_app_icon_resource(1);
    #[cfg(rclash_desktop)]
    let app = app
        .titlebar(rune::Titlebar::new(tk::NATIVE_SIZES.header_h).own_frame(true))
        .on_panic(recover_desktop_ui);
    #[cfg(rclash_desktop)]
    let mut app = if mobile_preview {
        app
    } else {
        app.keep_running()
            .release_gpu_when_closed()
            .release_gpu_when_minimized(GPU_RELEASE_DELAY)
            .on_power(on_power)
            .on_close_request(on_close_request)
            .on_reopen(|s, _, tx| {
                show_window(s, tx);
                true
            })
            .on_quit_cleanup(std::time::Duration::from_secs(10), on_quit_cleanup)
    };
    let handle = app.handle();
    let init = handle.clone();
    #[cfg(rclash_desktop)]
    let (client_tray, tray_available, start_foreground, launch_at_login) = {
        let initial_tray_snapshot = tray::TraySnapshot {
            routing_mode: preferences.routing_mode,
            sysproxy_enabled: preferences.sysproxy_enabled,
            tun_enabled: preferences.tun_enabled,
            mixed_port: preferences.managed_mixed_port,
            locale: preferences.effective_locale(),
            ..Default::default()
        };
        let tray_handle = handle.clone();
        let tray_runtime = runtime.clone();
        let config_dir = paths.config_dir.clone();
        let open_from_tray = move || {
            // Observe the native result even when the UI inbox itself is stalled.
            observe_window(&tray_runtime, &tray_handle, config_dir.clone(), "tray");
            tray_handle.update_if(|s, tx| {
                show_window(s, tx);
                // Visibility/focus callbacks invalidate the view once it is shown.
                false
            });
        };
        let tray_handle = handle.clone();
        let tray = if mobile_preview {
            None
        } else {
            tray::DesktopTray::new(initial_tray_snapshot, move |event| match event {
                #[cfg(target_os = "linux")]
                TrayEvent::HostChanged(_) => {
                    tray_handle.update_if(|s, tx| {
                        // Read the current result in case a shell restart queued both edges.
                        let Some(tray) = &mut s.tray else {
                            return false;
                        };
                        let Some(shown) = tray.handle.host_shown() else {
                            return false;
                        };
                        s.tray_available = shown;
                        if shown {
                            s.sync_tray();
                        } else {
                            // Drop candidate lists and Rune's D-Bus menu tree together.
                            tray.sync(tray::TraySnapshot::default(), None);
                            if !s.visible && !s.app.is_visible() {
                                show_window(s, tx);
                            }
                        }
                        true
                    });
                }
                TrayEvent::Activate { .. } => {
                    open_from_tray();
                }
                TrayEvent::MenuOpened => {
                    tray_handle.update_if(|s, _| {
                        s.sync_tray();
                        false
                    });
                }
                TrayEvent::Menu(id) if id == "open" => {
                    open_from_tray();
                }
                TrayEvent::Menu(id) if id == "quit" => tray_handle.request_quit(),
                TrayEvent::Menu(id) => {
                    tray_handle.update_if(move |s, _| s.handle_tray_menu(&id));
                }
                _ => {}
            })
        };
        // Linux probes the host asynchronously. A pending probe can start
        // windowless, but must not advertise the tray or build node menus yet.
        #[cfg(target_os = "linux")]
        let host_shown = tray.as_ref().map_or(Some(false), |t| t.handle.host_shown());
        #[cfg(not(target_os = "linux"))]
        let host_shown = Some(tray.is_some());
        let tray_available = host_shown == Some(true);
        let start_foreground = host.is_none() || !start_in_tray(&preferences, host_shown);
        if !start_foreground {
            app = app.windowless();
            #[cfg(target_os = "macos")]
            if preferences.macos_hide_dock_when_closed {
                app = app.accessory();
            }
            #[cfg(not(target_os = "macos"))]
            if preferences.macos_hide_dock_when_closed {
                handle.set_dock_icon(false);
            }
        }
        let client_tray = tray;
        let launch_at_login = host.is_some() && is_launch_at_login_enabled();
        (
            client_tray,
            tray_available,
            start_foreground,
            launch_at_login,
        )
    };
    #[cfg(rclash_desktop)]
    let app = if host.is_some() && preferences.hotkeys.enabled {
        register_hotkeys(app, &preferences)
    } else {
        app
    };
    #[cfg(not(rclash_desktop))]
    let (tray_available, start_foreground) = (false, true);
    #[cfg(rclash_desktop)]
    if start_foreground {
        observe_window(&runtime, &handle, paths.config_dir.clone(), "startup");
    }
    #[cfg(windows)]
    let memory_trace = trace.clone();
    let app = app.init(move || Client {
        #[cfg(rclash_desktop)]
        window_requests: WindowRequests::default(),
        #[cfg(all(debug_assertions, rclash_desktop))]
        mobile_preview,
        #[cfg(all(debug_assertions, rclash_desktop))]
        size_preview: tk::SizePreview::default(),
        app: init,
        runtime,
        endpoints,
        delay_url: rune::TextEdit::new(&preferences.delay_test_url),
        delay_timeout: rune::TextEdit::new(preferences.delay_test_timeout_ms.to_string()),
        settings_error: None,
        bootstrap_error,
        #[cfg(rclash_desktop)]
        core_settings: settings::CoreSettings::new(&preferences),
        theme_drafts: settings::ThemeDrafts::new(&preferences.custom_theme),
        endpoint_name: Default::default(),
        endpoint_url: Default::default(),
        endpoint_secret: rune::TextEdit::default().secure(),
        secrets: secrets.clone(),
        profile_rollback: None,
        dns_draft: settings::DnsDraft::from(&preferences.dns),
        dns_report: None,
        runtime_report: None,
        preferences,
        page,
        settings_section: None,
        page_revision: 0,
        page_tasks: JoinSet::new(),
        data: Default::default(),
        chart_hover: Default::default(),
        visible: start_foreground,
        foreground: start_foreground,
        refreshing: false,
        followup: false,
        connection_query: Default::default(),
        rules_query: Default::default(),
        logs_query: Default::default(),
        profiles: profiles::Library::open(paths, secrets),
        local: local::Local::new(host),
        session: Default::default(),
        prefs_writer: Arc::new(PreferenceWriter {
            path: preferences_path,
            ..Default::default()
        }),
        lan_ip: None,
        lan_ip_copied_until: None,
        shell_export_copied_until: None,
        service_busy: false,
        service_running: false,
        service_notice: None,
        hotkey_recording: None,
        hotkey_conflict: None,
        active,
        search: Default::default(),
        config: Default::default(),
        #[cfg(all(debug_assertions, rclash_desktop))]
        snapshot: mobile_preview.then(preview_data::snapshot),
        #[cfg(not(all(debug_assertions, rclash_desktop)))]
        snapshot: None,
        error: None,
        exit_ip: None,
        exit_ip_loading: false,
        exit_ip_error: None,
        service_probes: ServiceProbeEntry::default_probes(),
        #[cfg(any(target_os = "linux", target_os = "android"))]
        app_memory: rclash_backend::ProcessMemory::Resident(0),
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        app_memory: rclash_backend::current_process_memory(),
        connected_at: None,
        route_revision: 0,
        tasks: JoinSet::new(),
        app_tasks: JoinSet::new(),
        #[cfg(any(target_os = "android", target_os = "ios"))]
        updates: Default::default(),
        #[cfg(rclash_desktop)]
        geodb_statuses: Vec::new(),
        #[cfg(rclash_desktop)]
        geodb_busy: false,
        #[cfg(rclash_desktop)]
        geodb_error: None,
        diff_preview: None,
        diff_busy: false,
        #[cfg(rclash_desktop)]
        core_download_busy: false,
        #[cfg(rclash_desktop)]
        concord: Default::default(),
        #[cfg(rclash_desktop)]
        app_update_busy: false,
        #[cfg(rclash_desktop)]
        next_app_update_check: Instant::now(),
        #[cfg(rclash_desktop)]
        app_update_status: None,
        #[cfg(rclash_desktop)]
        app_update_release: None,
        #[cfg(rclash_desktop)]
        app_update_package: None,
        #[cfg(rclash_desktop)]
        launch_at_login,
        #[cfg(rclash_desktop)]
        core_download_status: None,
        #[cfg(rclash_desktop)]
        tray: client_tray,
        tray_available,
        #[cfg(rclash_desktop)]
        menu_snapshot: None,
        #[cfg(rclash_desktop)]
        tray_traffic_revision: 0,
        #[cfg(rclash_desktop)]
        tray_traffic_task: JoinSet::new(),
        #[cfg(rclash_desktop)]
        tray_traffic_active: false,
        #[cfg(rclash_desktop)]
        last_speed_rows: None,
        sidebar: std::cell::Cell::new(Sidebar::BottomNav),
        command_palette_open: false,
        command_query: Default::default(),
        system_reduce_motion: Default::default(),
        #[cfg(any(windows, target_os = "linux"))]
        system_dark: Default::default(),
        profiles_tab: profiles::ProfilesTab::Managed,
        profile_create_open: false,
        profile_section: profiles::ProfileSection::File,
        chain_manager_open: false,
        chain_manager_candidates: Vec::new(),
        #[cfg(windows)]
        memory_trace,
    });
    #[cfg(rclash_desktop)]
    let mut first_tray_open = (!start_foreground).then(|| handle.clone());
    #[cfg(windows)]
    let ready = handle.clone();
    #[cfg(windows)]
    let app = {
        let trace = trace.clone();
        app.on_window_released(move |_| trace.teardown())
    };
    let start = move || {
        handle.update(move |s, _| {
            #[cfg(windows)]
            if !s.visible {
                s.schedule_heap_trim(Duration::ZERO);
            }
            s.sync_local();
            s.refresh_lan_ip_async();
            #[cfg(rclash_desktop)]
            s.refresh_service_status_async();
            s.start_subscription_updates();
            #[cfg(target_os = "android")]
            s.restore_apk();
            #[cfg(rclash_desktop)]
            {
                s.start_app_updates();
                s.start_concord_updates();
            }
            if !s.endpoints.is_empty()
                && (cfg!(rclash_desktop)
                    || s.preferences.active_endpoint_id.as_deref()
                        == s.endpoints[s.active].endpoint().map(|e| e.id.as_str()))
            {
                s.connect(s.active);
            } else {
                #[cfg(any(windows, target_os = "linux", target_os = "android"))]
                s.start_home_timer();
            }
            s.sync_desktop_chrome();
            #[cfg(rclash_desktop)]
            if let Some(error) = s.app.take_shortcut_errors().first() {
                s.settings_error = Some(error.to_string());
            }
            if let Some(error) = startup_error.or_else(|| s.bootstrap_error.clone()) {
                s.error = Some(error);
            }
        });
    };
    // Rune calls on_ready on *each* native window creation. Keep the
    // subscription, app and core update loops scoped to the client lifetime.
    let mut start = if start_foreground {
        Some(start)
    } else {
        #[cfg(windows)]
        trace.record("silent");
        start();
        None
    };
    let app = app.on_ready(move |_window| {
        #[cfg(windows)]
        {
            trace.record_window("ready", Some(_window));
            let window = _window.clone();
            ready.update_if(move |s, tx| {
                // WindowHandle only holds a weak native reference. Never keep
                // an HWND or GPU alive after Rune releases it.
                s.window_requests.native = Some(window);
                windows_memory::read_gpu(tx);
                tx.request_cold_trim();
                false
            });
        }
        // A cold first frame can arrive after both delayed visibility probes.
        #[cfg(rclash_desktop)]
        if let Some(handle) = first_tray_open.take() {
            handle.update_if(|s, _| s.reconcile_shown_window());
        }
        if let Some(start) = start.take() {
            start();
        }
    });
    app.run();
}

#[cfg(rclash_desktop)]
fn register_hotkeys(mut app: App<Client>, prefs: &Preferences) -> App<Client> {
    use rclash_core::hotkeys::HotkeyAction;
    let strings = rclash_core::i18n::I18nStrings::for_locale(prefs.effective_locale());
    for action in HotkeyAction::ALL {
        let chord = prefs.hotkeys.binding(action);
        if chord.trim().is_empty() {
            continue;
        }
        let handler: fn(&mut Client, &mut Tx) = match action {
            HotkeyAction::TogglePanel => |s, tx| {
                if s.window_requests.parked
                    || !s.app.is_visible()
                    || s.app.is_minimized() == Some(true)
                {
                    show_window(s, tx);
                } else if s.tray_available {
                    #[cfg(windows)]
                    if matches!(on_close_request(s, tx), CloseResponse::Close) {
                        tx.close_window();
                    }
                    #[cfg(not(windows))]
                    s.app.close();
                }
            },
            HotkeyAction::ToggleProxyPower => |s, _| s.toggle_power(),
            HotkeyAction::ToggleSystemProxy => |s, _| s.toggle_takeover(false),
            HotkeyAction::ToggleTun => |s, _| s.toggle_takeover(true),
            HotkeyAction::EnterLightweight => |s, _| {
                if s.tray_available {
                    s.enter_lightweight();
                }
            },
            HotkeyAction::ReactivateSubscription => |s, _| s.reactivate_current(),
        };
        app = app.global_shortcut_named(chord, action.id(), action.label(strings), handler);
    }
    app
}

#[cfg(rclash_desktop)]
fn recover_desktop_ui<S>(_: &mut S, report: &rune::PanicReport, tx: &mut Tx) {
    // Rebuild once without replaying the failed command. Leave Rune's recovery
    // screen available if rebuilding immediately fails again.
    if !report.is_repeat() {
        tx.recover_panic();
    }
}

#[cfg(all(test, rclash_desktop))]
#[test]
fn desktop_recovery_does_not_replay_updates_or_loop() {
    let size = (400., 520.);
    let app = App::new(AppSpec::new("Recovery", size, || 0_u32, |_, _| rune::el()))
        .on_panic(recover_desktop_ui);
    let handle = app.handle();
    let mut rt = app.headless_runtime(size, rune::Env::default());
    rt.frame(0.);
    let fail = |count: &mut u32, _: &mut Tx| {
        *count += 1;
        panic!("simulated UI update failure");
    };
    handle.update(fail);
    rt.frame(0.1);
    rt.frame(0.2);
    assert_eq!(rt.state, 1);
    assert!(rt.panic_report().is_none());
    handle.update(fail);
    rt.frame(0.3);
    rt.frame(0.4);
    assert_eq!(rt.state, 2);
    assert!(rt.panic_report().is_some_and(|report| report.is_repeat()));
}

#[cfg(windows)]
thread_local! {
    static LAST_VIEW: std::cell::Cell<Option<NavPage>> = const { std::cell::Cell::new(None) };
}

#[cfg(rclash_desktop)]
fn record_desktop_panics(path: PathBuf) {
    // Launch Services discards stderr. Keep only the last UI-thread failure,
    // including native host panics outside Rune's view/handler boundary.
    let ui_thread = std::thread::current().id();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == ui_thread {
            // Neither the panic payload nor element keys are safe to persist:
            // either may contain a user's endpoint or subscription data.
            let location = info.location().map_or_else(
                || "unknown".to_owned(),
                |loc| {
                    let file = std::path::Path::new(loc.file())
                        .file_name()
                        .and_then(|file| file.to_str())
                        .unwrap_or("unknown");
                    format!("{file}:{}:{}", loc.line(), loc.column())
                },
            );
            let report = format!(
                "{} {} pid={} location={location}\n",
                time::OffsetDateTime::now_utc(),
                build_label(),
                std::process::id(),
            );
            #[cfg(windows)]
            let report = {
                let page = LAST_VIEW.try_with(|p| p.get()).ok().flatten();
                let frames = rclash_backend::telemetry::windows_stack_rvas();
                format!("{report}last_view={page:?} exe_call_rvas={frames}\n")
            };
            let _ = rclash_core::config::write_atomic_secure(&path, report.as_bytes());
        }
        previous(info);
    }));
}

#[cfg(rclash_desktop)]
fn observe_window(runtime: &Handle, app: &AppHandle<Client>, dir: PathBuf, source: &'static str) {
    let app = app.clone();
    runtime.spawn(async move {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let visible = app.is_visible();
        let error = app.window_error();
        if visible && error.is_none() {
            return;
        }
        // One bounded snapshot. A quick user close can also yield visible=false.
        let message = error
            .as_deref()
            .map(rclash_core::buffers::redact_secrets)
            .unwrap_or_default();
        let report = format!(
            "{} {} source={source} after=3s visible={visible} window_error={}\n",
            time::OffsetDateTime::now_utc(),
            build_label(),
            message.chars().take(1024).collect::<String>()
        );
        let _ = tokio::task::spawn_blocking(move || {
            rclash_core::config::write_atomic_secure(
                &dir.join("window-diagnostic.txt"),
                report.as_bytes(),
            )
        })
        .await;
    });
}

// Tray, Dock and shortcut requests may arrive before the first native window
// event. Only the most recent transition may run its delayed callbacks.
#[cfg(rclash_desktop)]
#[derive(Default)]
struct WindowRequests {
    revision: u64,
    opening: bool,
    parked: bool,
    #[cfg(windows)]
    native: Option<rune::WindowHandle>,
    #[cfg(windows)]
    cleanup: JoinSet<()>,
}

#[cfg(rclash_desktop)]
impl WindowRequests {
    fn begin_open(&mut self, visible: bool) -> Option<u64> {
        if self.opening && !visible {
            return None;
        }
        #[cfg(windows)]
        self.cleanup.abort_all();
        self.parked = false;
        self.opening = !visible;
        self.revision = self.revision.wrapping_add(1);
        Some(self.revision)
    }

    fn close(&mut self) -> u64 {
        self.opening = false;
        self.parked = false;
        self.revision = self.revision.wrapping_add(1);
        self.revision
    }

    #[cfg(any(windows, test))]
    fn can_release(&self, revision: u64) -> bool {
        self.parked && self.revision == revision
    }
}

#[cfg(all(test, rclash_desktop))]
#[test]
fn desktop_reopen_supersedes_close_and_coalesces_duplicate_requests() {
    let mut requests = WindowRequests::default();
    let first = requests.begin_open(false).unwrap();
    assert_eq!(requests.begin_open(false), None);
    let close = requests.close();
    requests.parked = true;
    assert!(requests.can_release(close));
    assert_ne!(first, close);
    let reopen = requests.begin_open(false).unwrap();
    assert!(!requests.can_release(close));
    assert_ne!(close, reopen);
    assert_eq!(requests.begin_open(false), None);
    assert_eq!(requests.revision, reopen);
    assert!(requests.begin_open(true).is_some());
    let next_close = requests.close();
    requests.parked = true;
    assert!(!requests.can_release(close));
    assert!(requests.can_release(next_close));
}

#[cfg(rclash_desktop)]
fn show_window(state: &mut Client, _tx: &mut Tx) {
    #[cfg(windows)]
    let warm = state.window_requests.parked;
    let Some(revision) = state.window_requests.begin_open(state.visible) else {
        return;
    };
    if state.preferences.macos_hide_dock_when_closed {
        state.app.set_dock_icon(true);
    }
    // Opening is asynchronous. Visibility and focus hooks resume the actual page;
    // reconcile below as well because Rune skips on_visibility on the very first
    // windowless -> shown transition (commits == 0 during create).
    #[cfg(windows)]
    if !state.visible {
        state.memory_trace.record_window(
            if warm { "warm_open" } else { "open" },
            state.window_requests.native.as_ref(),
        );
        if warm {
            windows_memory::read_gpu(_tx);
        }
    }
    state.app.open();
    if !state.visible {
        let app = state.app.clone();
        state.runtime.spawn(async move {
            for (delay_ms, last) in [(50_u64, false), (250, true)] {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                let (done_tx, done_rx) = tokio::sync::oneshot::channel();
                app.update_if(move |s, _| {
                    if s.window_requests.revision != revision {
                        return false;
                    }
                    if last {
                        // Allow another user request if the OS failed to show the window.
                        s.window_requests.opening = false;
                    }
                    let changed = s.reconcile_shown_window();
                    let _ = done_tx.send(s.visible);
                    changed
                });
                if done_rx.await.unwrap_or(true) {
                    break;
                }
            }
        });
    }
}

#[cfg(rclash_desktop)]
impl Client {
    fn reconcile_shown_window(&mut self) -> bool {
        if self.visible || !self.app.is_visible() || self.app.is_minimized() == Some(true) {
            return false;
        }
        #[cfg(windows)]
        if self.window_requests.parked || self.window_requests.native_visible() == Some(false) {
            return false;
        }
        self.set_window_visible(true);
        true
    }

    fn prepare_tray_close(&mut self) {
        #[cfg(windows)]
        self.memory_trace
            .record_window("tray_close", self.window_requests.native.as_ref());
        self.window_requests.close();
        self.visible = false;
        self.foreground = false;
        self.stop_page();
        self.trim_for_lightweight_mode();
        self.sync_desktop_chrome();
    }

    fn enter_lightweight(&mut self) {
        // Programmatic close skips on_close_request. Explicit lightweight
        // mode should release the device immediately, even during a warm hold.
        #[cfg(windows)]
        {
            self.prepare_tray_close();
            self.release_tray_window();
        }
        #[cfg(not(windows))]
        self.app.close();
    }
}

#[cfg(rclash_desktop)]
fn on_close_request(state: &mut Client, _tx: &mut Tx) -> CloseResponse {
    if state.tray_available {
        state.prepare_tray_close();
        #[cfg(windows)]
        if state.park_window() {
            _tx.request_cold_trim();
            return CloseResponse::Defer;
        }
        #[cfg(windows)]
        state.schedule_heap_trim(Duration::ZERO);
        #[cfg(target_os = "macos")]
        {
            let revision = state.window_requests.revision;
            let app = state.app.clone();
            let hide_dock = state.preferences.macos_hide_dock_when_closed;
            state.runtime.spawn(async move {
                // Let the native window finish closing. A reopen supersedes this
                // cleanup even before the next visibility event reaches the app.
                tokio::time::sleep(Duration::from_millis(80)).await;
                app.update_if(move |s, _| {
                    if s.window_requests.revision == revision && !s.visible && !s.app.is_visible() {
                        if hide_dock && s.preferences.macos_hide_dock_when_closed {
                            s.app.set_dock_icon(false);
                        }
                        rclash_core::trim_process_working_set();
                    }
                    false
                });
            });
        }
        CloseResponse::Close
    } else {
        // Keep a taskbar entry when the desktop has no tray host.
        #[cfg(target_os = "linux")]
        state.app.minimize();
        CloseResponse::Defer
    }
}

fn on_rest(state: &mut Client, _tx: &mut Tx) -> bool {
    state.data.trim_caches();
    false
}

#[cfg(rclash_desktop)]
fn on_power(state: &mut Client, event: rune::PowerEvent, _tx: &mut Tx) {
    if !matches!(event, rune::PowerEvent::DidWake { user: true }) {
        return;
    }
    if let Some(backend) = &state.session.backend {
        backend.clear_idle_connections();
    }
    state.exit_ip_error = None;
    let host = state.local.host.clone();
    let app = state.app.clone();
    state.runtime.spawn(async move {
        if let Some(host) = host {
            let _ = host.on_system_wake().await;
        }
        app.update(move |s, _| {
            s.sync_local();
            if s.visible && s.session.backend.is_some() {
                s.refresh_snapshot();
                s.route_changed();
            }
        });
    });
}

fn on_memory_warning(state: &mut Client, _tx: &mut Tx) -> bool {
    #[cfg(windows)]
    if state.window_requests.parked && state.window_requests.native_visible() == Some(false) {
        state.release_tray_window();
    }
    state.trim_inactive_content();
    #[cfg(target_os = "android")]
    state.trim_android_memory(true);
    #[cfg(target_os = "linux")]
    state.data.trim_history(state.visible.then_some(state.page));
    #[cfg(any(windows, target_os = "macos"))]
    rclash_core::trim_process_working_set();
    false
}

fn on_active_trim(state: &mut Client, _tx: &mut Tx) -> bool {
    state.data.trim_inactive_caches(state.page);
    false
}

#[cfg(rclash_desktop)]
fn on_quit_cleanup(state: &mut Client, cleanup: QuitCleanup, _tx: &mut Tx) {
    let writer = state.prefs_writer.clone();
    let prefs = state.preferences.clone();
    let host = state.local.host.clone();
    state.runtime.spawn(async move {
        if let Ok(Err(error)) = tokio::task::spawn_blocking(move || writer.save_now(&prefs)).await {
            eprintln!("Could not save preferences on quit: {error}");
        }
        if let Some(host) = host {
            let _ = host.stop().await;
        }
        cleanup.finish();
    });
}

fn on_key(state: &mut Client, event: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(action) = state.hotkey_recording {
        match &event.key {
            Key::Escape => {
                state.hotkey_recording = None;
                return true;
            }
            Key::Backspace | Key::Delete => {
                state.set_hotkey_binding(action, None);
                return true;
            }
            _ => {
                if let Some(spec) = record_hotkey_spec(event) {
                    state.record_hotkey_binding(action, spec);
                    return true;
                }
            }
        }
        return false;
    }
    let primary = event.mods.cmd || event.mods.ctrl;
    match (&event.key, primary) {
        (Key::Text(value), true) if value.eq_ignore_ascii_case("b") => {
            state.toggle_sidebar();
            true
        }
        (Key::Text(value), true) if value.eq_ignore_ascii_case("r") => {
            state.refresh_snapshot();
            state.sync_page();
            true
        }
        (Key::Text(value), true) if value.eq_ignore_ascii_case("k") => {
            state.command_palette_open = !state.command_palette_open;
            true
        }
        (Key::Text(value), true) if value == "," => {
            state.navigate(NavPage::Settings);
            true
        }
        (Key::Text(value), true) if value == "=" || value == "+" => {
            state.adjust_zoom(0.1);
            true
        }
        (Key::Text(value), true) if value == "-" => {
            state.adjust_zoom(-0.1);
            true
        }
        (Key::Text(value), true) if value == "0" => {
            state.set_zoom(1.0);
            true
        }
        (Key::Escape, _) if state.command_palette_open => {
            state.close_command_palette();
            true
        }
        (Key::Escape, _) if state.settings_section.is_some() && !tx.text_focused() => {
            state.navigate(NavPage::Settings);
            true
        }
        (Key::Text(value), false) if !state.command_palette_open && !tx.text_focused() => {
            let page = match value.as_str() {
                "1" => Some(NavPage::Home),
                "2" => Some(NavPage::Proxies),
                "3" => Some(NavPage::Profiles),
                "4" => Some(NavPage::Settings),
                _ => None,
            };
            if let Some(page) = page {
                state.navigate(page);
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

fn record_hotkey_spec(event: &KeyEvent) -> Option<String> {
    let key_part = match &event.key {
        Key::Text(s) if !s.trim().is_empty() => {
            if s == " " {
                "space".to_owned()
            } else {
                s.to_ascii_lowercase()
            }
        }
        Key::Command(ch) => {
            if *ch == ' ' {
                "space".to_owned()
            } else {
                ch.to_ascii_lowercase().to_string()
            }
        }
        Key::Function(n) => format!("f{n}"),
        Key::Enter => "enter".to_owned(),
        Key::Tab => "tab".to_owned(),
        Key::Left => "left".to_owned(),
        Key::Right => "right".to_owned(),
        Key::Up => "up".to_owned(),
        Key::Down => "down".to_owned(),
        Key::Home => "home".to_owned(),
        Key::End => "end".to_owned(),
        Key::PageUp => "pageup".to_owned(),
        Key::PageDown => "pagedown".to_owned(),
        _ => return None,
    };
    let mut parts = Vec::new();
    // Rune mirrors Ctrl into cmd on Windows and Linux. Only logo is the Win key.
    if event.mods.ctrl || (!cfg!(target_os = "macos") && event.mods.cmd) {
        parts.push("ctrl".to_owned());
    }
    if event.mods.alt {
        parts.push("alt".to_owned());
    }
    if event.mods.shift {
        parts.push("shift".to_owned());
    }
    if event.mods.logo || (cfg!(target_os = "macos") && event.mods.cmd) {
        parts.push("super".to_owned());
    }
    if parts.is_empty() && !matches!(event.key, Key::Function(_)) {
        return None;
    }
    parts.push(key_part);
    Some(parts.join("+"))
}

#[cfg(all(test, rclash_desktop, not(target_os = "macos")))]
#[test]
fn recording_ctrl_does_not_also_record_the_logo_key() {
    let mut event = KeyEvent {
        key: Key::Command('e'),
        mods: rune::Mods {
            ctrl: true,
            cmd: true,
            alt: true,
            ..rune::Mods::NONE
        },
    };
    assert_eq!(record_hotkey_spec(&event).as_deref(), Some("ctrl+alt+e"));
    event.mods.logo = true;
    assert_eq!(
        record_hotkey_spec(&event).as_deref(),
        Some("ctrl+alt+super+e")
    );
}
