use super::Client;
use futures::{stream::BoxStream, StreamExt};
use rclash_backend::{
    batch_logs_stream,
    streams::{connection_samples, connection_totals_samples},
    ConnectionsTracker, StreamPlan,
};
use rclash_core::{
    buffers::{redact_secrets, redact_secrets_cow, LogBuffer, TrafficHistory, TRAFFIC_HISTORY_CAP},
    models::{
        ConnectionKey, ConnectionSnapshot, ConnectionSortColumn, ConnectionStatusFilter,
        ConnectionTotals, LogEntry, LogLevel, MemorySample, ProxyProvider, RuleEntry, RuleProvider,
        SortDirection, TrafficSample,
    },
    navigation::NavPage,
    CoreError,
};
use rclash_state::{ProviderKind, RowIndices, RuleSnapshot};
use std::{
    cell::{Cell, RefCell},
    collections::{HashSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(super) struct ProviderView {
    pub name: String,
    pub rows: Vec<RuleEntry>,
    pub loading: bool,
    pub references_only: bool,
    previous_query: rune::TextEdit,
    request: Arc<()>,
}

#[derive(Default)]
pub(super) struct Diagnostics {
    pub traffic: TrafficHistory,
    live_totals_at: Option<Instant>,
    pub memory: Option<MemorySample>,
    memory_clock: rclash_backend::telemetry::MemoryClock,
    pub runtime_region: rune::RetainedRegion,
    pub probe_region: rune::RetainedRegion,
    pub connections: ConnectionsTracker,
    pub logs: LogBuffer,
    log_view: RefCell<Option<LogView>>,
    log_view_version: Cell<u64>,
    pub rules: RuleSnapshot,
    rules_view: RefCell<Option<RulesView>>,
    rules_view_version: Cell<u64>,
    pub rule_providers: Vec<RuleProvider>,
    pub rules_expanded: bool,
    pub provider_view: Option<ProviderView>,
    pub rules_refreshing: bool,
    pub proxy_providers: Vec<ProxyProvider>,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub offline_proxies: super::proxies::OfflineProxies,
    pub refreshing: HashSet<(ProviderKind, String)>,
    pub selected_connection: Option<ConnectionKey>,
    pub filter: ConnectionStatusFilter,
    pub sort: Option<(ConnectionSortColumn, SortDirection)>,
    pub closing: bool,
    pub confirm_close_all: bool,
    pub paused: Option<LogBuffer>,
    pub selected_log: Option<Arc<LogEntry>>,
    pub log_copy_feedback: Option<(bool, f64)>,
    pub selected_rule: Option<RuleEntry>,
    last_connection_update: Option<Instant>,
    cache: RefCell<Option<ConnectionView>>,
    connection_view_version: Cell<u64>,
    pub error: Option<String>,
}

pub(super) type LogRows = Arc<VecDeque<Arc<LogEntry>>>;

struct LogView {
    level: LogLevel,
    query: String,
    rows: LogRows,
    version: u64,
}

struct RulesView {
    query: String,
    indices: RowIndices,
    version: u64,
}

struct ConnectionView {
    query: String,
    filter: ConnectionStatusFilter,
    sort: Option<(ConnectionSortColumn, SortDirection)>,
    keys: Arc<Vec<ConnectionKey>>,
    version: u64,
}

impl Diagnostics {
    fn observe_connections(&mut self, memory: Option<u64>, at: Instant) -> bool {
        if self
            .last_connection_update
            .is_some_and(|latest| at < latest)
        {
            return false;
        }
        self.last_connection_update = Some(at);
        if let Some(inuse) = self.memory_clock.observe(memory, false, at) {
            self.memory = Some(MemorySample { inuse, oslimit: 0 });
        }
        true
    }

    fn ingest_at(&mut self, snapshot: ConnectionSnapshot, updated_at: Instant) -> bool {
        if !self.observe_connections(snapshot.memory, updated_at) {
            return false;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let before = self.connections.totals();
        let changes = self.connections.ingest(snapshot, now);
        self.cache.get_mut().take_if(|view| {
            changes.invalidates_order(view.filter, view.sort.map(|(column, _)| column))
        });
        // A selected connection can remain open in the detail pane across filter changes.
        before != self.connections.totals()
            || changes.affects(self.filter)
            || (self.selected_connection.is_some() && changes.affects(ConnectionStatusFilter::All))
    }

    fn push_traffic(&mut self, sample: TrafficSample, received_at: Instant) -> bool {
        let before = self.connections.totals();
        // Even at zero speed, gaps and older peaks must keep moving across the plot.
        let steady = self.traffic.len() == TRAFFIC_HISTORY_CAP
            && self.traffic.samples().enumerate().all(|(i, old)| {
                old.up == sample.up
                    && old.down == sample.down
                    && sample.timestamp_secs.checked_sub(old.timestamp_secs)
                        == Some((TRAFFIC_HISTORY_CAP - i) as u64)
            });
        self.traffic.push(sample);
        self.live_totals_at =
            sample
                .upload_total
                .zip(sample.download_total)
                .map(|(upload, download)| {
                    self.connections.upload_total = upload;
                    self.connections.download_total = download;
                    received_at
                });
        !steady || before != self.connections.totals()
    }

    fn has_live_totals(&self, now: Instant) -> bool {
        self.live_totals_at
            .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_secs(3))
    }

    #[cfg(any(target_os = "android", test))]
    pub(super) fn traffic_idle(&self, now: Instant) -> bool {
        self.has_live_totals(now)
            && self
                .traffic
                .latest()
                .is_some_and(|sample| sample.up == 0 && sample.down == 0)
    }

    fn apply_connection_totals(&mut self, mut totals: ConnectionTotals, updated_at: Instant) {
        if !self.observe_connections(totals.memory, updated_at) {
            return;
        }
        if self.has_live_totals(updated_at) {
            totals.upload_total = self.connections.upload_total;
            totals.download_total = self.connections.download_total;
        }
        self.connections.apply_totals(totals);
    }

    fn refresh_runtime(&self, tx: &mut rune::Tx) -> bool {
        if let Some(token) = self.runtime_region.mount_token() {
            tx.retained_only(token);
        }
        true
    }

    pub fn connection_keys(&self, query: &str) -> (Arc<Vec<ConnectionKey>>, u64) {
        let query = query.trim();
        let mut cache = self.cache.borrow_mut();
        if let Some(view) = cache.as_ref() {
            if view.query == query && view.filter == self.filter && view.sort == self.sort {
                return (view.keys.clone(), view.version);
            }
        }
        let keys = Arc::new(
            self.connections
                .sorted_rows(self.filter, query, self.sort.as_slice())
                .into_iter()
                .map(|row| row.key())
                .collect::<Vec<_>>(),
        );
        let version = self.connection_view_version.get().wrapping_add(1);
        self.connection_view_version.set(version);
        *cache = Some(ConnectionView {
            query: query.into(),
            filter: self.filter,
            sort: self.sort,
            keys: keys.clone(),
            version,
        });
        (keys, version)
    }

    pub fn set_filter(&mut self, filter: ConnectionStatusFilter) {
        self.filter = filter;
        self.confirm_close_all = false;
    }

    pub fn cycle_sort_column(&mut self) {
        let current = self
            .sort
            .map(|(column, _)| column)
            .unwrap_or(ConnectionSortColumn::Start);
        let next = match current {
            ConnectionSortColumn::Host => ConnectionSortColumn::Network,
            ConnectionSortColumn::Network => ConnectionSortColumn::Chain,
            ConnectionSortColumn::Chain => ConnectionSortColumn::Rule,
            ConnectionSortColumn::Rule => ConnectionSortColumn::Upload,
            ConnectionSortColumn::Upload => ConnectionSortColumn::Download,
            ConnectionSortColumn::Download => ConnectionSortColumn::Speed,
            ConnectionSortColumn::Speed => ConnectionSortColumn::Start,
            ConnectionSortColumn::Start => ConnectionSortColumn::Host,
        };
        self.sort = Some((next, SortDirection::Descending));
    }

    pub fn toggle_sort_direction(&mut self) {
        self.sort = Some(match self.sort {
            Some((column, SortDirection::Ascending)) => (column, SortDirection::Descending),
            Some((column, SortDirection::Descending)) => (column, SortDirection::Ascending),
            None => (ConnectionSortColumn::Start, SortDirection::Ascending),
        });
    }

    pub fn visible_logs(&self, level: LogLevel, query: &str) -> (LogRows, u64) {
        let query = query.trim();
        let mut cache = self.log_view.borrow_mut();
        if let Some(view) = cache.as_ref() {
            if view.level == level && view.query == query {
                return (view.rows.clone(), view.version);
            }
        }
        let buffer = self.paused.as_ref().unwrap_or(&self.logs);
        let rows = Arc::new(buffer.filtered(level, query));
        let version = self.log_view_version.get().wrapping_add(1);
        self.log_view_version.set(version);
        *cache = Some(LogView {
            level,
            query: query.to_owned(),
            rows: rows.clone(),
            version,
        });
        (rows, version)
    }

    pub fn visible_rules(&self) -> &[RuleEntry] {
        match &self.provider_view {
            Some(view) if view.loading => &[],
            Some(view) => &view.rows,
            None => &self.rules,
        }
    }

    pub fn rule_indices(&self, query: &str) -> (RowIndices, u64) {
        let query = query.trim();
        let mut cache = self.rules_view.borrow_mut();
        if let Some(view) = cache.as_ref() {
            if view.query == query {
                return (view.indices.clone(), view.version);
            }
        }
        let indices = RowIndices::rules(self.visible_rules(), query);
        let version = self.rules_view_version.get().wrapping_add(1);
        self.rules_view_version.set(version);
        *cache = Some(RulesView {
            query: query.to_owned(),
            indices: indices.clone(),
            version,
        });
        (indices, version)
    }

    pub fn push_log(&mut self, mut entry: LogEntry) -> bool {
        if let std::borrow::Cow::Owned(payload) = redact_secrets_cow(&entry.payload) {
            entry.payload = payload;
        }
        let len = self.logs.len();
        if self.paused.is_some() {
            self.logs.push(entry);
            return len == 0; // The first live entry enables Clear even while paused.
        }
        let Some(view) = self.log_view.get_mut() else {
            self.logs.push(entry);
            return true;
        };
        if !self
            .logs
            .push_filtered(entry, Some(&mut view.rows), view.level, &view.query)
        {
            return len != self.logs.len(); // The toolbar also shows the unfiltered count.
        }
        view.version = view.version.wrapping_add(1);
        self.log_view_version.set(view.version);
        true
    }

    pub fn toggle_log_pause(&mut self) {
        // Freeze all buffered levels, sharing the entries with the live ring.
        if self.paused.take().is_none() {
            self.paused = Some(self.logs.clone());
        } else {
            self.log_view.get_mut().take();
        }
        self.log_copy_feedback = None;
    }

    pub fn clear_logs(&mut self) {
        self.log_copy_feedback = None;
        self.log_view.get_mut().take();
        self.logs.clear();
        if let Some(paused) = &mut self.paused {
            paused.clear();
        }
        self.selected_log = None;
    }

    pub(super) fn trim_caches(&mut self) {
        self.cache.get_mut().take();
        self.log_view.get_mut().take();
        self.rules_view.get_mut().take();
    }

    pub(super) fn trim_inactive_caches(&mut self, active: NavPage) {
        if active != NavPage::Connections {
            self.cache.get_mut().take();
        }
        if active != NavPage::Logs {
            self.log_view.get_mut().take();
        }
        if active != NavPage::Rules {
            self.rules_view.get_mut().take();
        }
    }

    pub(super) fn release_rules(&mut self) {
        self.rules_view.get_mut().take();
        self.rules.release_rows();
        self.rule_providers = Vec::new();
        self.selected_rule = None;
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_os = "ios", test))]
    pub(super) fn trim_history(&mut self, visible_page: Option<NavPage>) {
        if visible_page != Some(NavPage::Logs) {
            self.log_view.get_mut().take();
            self.logs.retain_recent(256);
            if let Some(paused) = &mut self.paused {
                paused.retain_recent(256);
            }
        }
        if visible_page != Some(NavPage::Connections) {
            self.cache.get_mut().take();
            self.connections.retain_recent_closed(64);
            if self
                .selected_connection
                .as_ref()
                .is_some_and(|key| self.connections.selected_row(key).is_none())
            {
                self.selected_connection = None;
            }
        }
    }

    pub(super) fn trim_for_lightweight_mode(&mut self) {
        self.trim_caches();
        self.connections = self.connections.totals_only();
        self.selected_connection = None;
        self.confirm_close_all = false;
        self.logs.clear_and_shrink();
        self.paused = None;
        self.selected_log = None;
        self.log_copy_feedback = None;
        self.provider_view = None;
        self.release_rules();
        self.rules_refreshing = false;
    }
}

impl Client {
    pub(super) fn poll_log_feedback(&mut self, time: f64, _tx: &mut rune::Tx) -> bool {
        let mut changed = false;
        if self
            .data
            .log_copy_feedback
            .is_some_and(|(_, until)| time >= until)
        {
            self.data.log_copy_feedback = None;
            changed = true;
        }
        if self.lan_ip_copied_until.is_some_and(|until| time >= until) {
            self.lan_ip_copied_until = None;
            changed = true;
        }
        if self
            .shell_export_copied_until
            .is_some_and(|until| time >= until)
        {
            self.shell_export_copied_until = None;
            changed = true;
        }
        changed
    }

    pub(super) fn set_log_level(&mut self, level: LogLevel) {
        if self.preferences.managed_log_level == level {
            return;
        }
        self.data.log_copy_feedback = None;
        self.preferences.managed_log_level = level;
        if self.page == NavPage::Logs {
            self.sync_page();
        }
        self.save_preferences();
    }

    pub(super) fn navigate(&mut self, page: NavPage) {
        if self.page == NavPage::Profiles && self.profiles.workspace_open {
            self.close_profile_workspace();
        }
        // Re-selecting Settings also returns to its index.
        if self.settings_section.take().is_some() {
            self.hotkey_recording = None;
            self.hotkey_conflict = None;
        }
        if self.page != page {
            if self.page == NavPage::Connections {
                self.data.cache.get_mut().take();
                self.data.connections.release_active();
            }
            if self.page == NavPage::Logs {
                self.data.log_view.get_mut().take();
            }
            if self.page == NavPage::Rules {
                self.data.release_rules();
            }
            if self.page == NavPage::Profiles {
                self.profiles.trim_editor_if_clean();
                self.diff_preview = None;
            }
            self.data.confirm_close_all = false;
            self.chart_hover.age = None;
            self.page = page;
            self.sync_page();
            #[cfg(rclash_desktop)]
            self.sync_tray_traffic();
        }
    }

    pub(super) fn close_rule_provider(&mut self) {
        if let Some(view) = self.data.provider_view.take() {
            self.data.rules_view.get_mut().take();
            self.data.selected_rule = None;
            self.rules_query = view.previous_query;
        }
    }

    pub(super) fn open_rule_provider(&mut self, name: String) {
        let Some(provider) = self.data.rule_providers.iter().find(|p| p.name == name) else {
            return;
        };
        let behavior = provider.behavior.clone();
        let managed = self.session.capabilities.is_managed;
        self.data.rules_expanded = false;
        self.data.selected_rule = None;
        self.data.rules_view.get_mut().take();
        let request = Arc::new(());
        let references = self
            .data
            .rules
            .iter()
            .filter(|r| {
                r.payload.as_str() == name
                    && (r.rule_type.eq_ignore_ascii_case("RuleSet")
                        || r.rule_type.eq_ignore_ascii_case("RULE-SET"))
            })
            .cloned()
            .collect();
        self.data.provider_view = Some(ProviderView {
            name: name.clone(),
            rows: references,
            previous_query: std::mem::take(&mut self.rules_query),
            request: request.clone(),
            loading: managed,
            references_only: true,
        });
        if !managed {
            return;
        }
        let paths = self.profiles.paths();
        let revision = self.page_revision;
        let epoch = self.session.epoch;
        let app = self.app.clone();
        self.page_tasks.spawn_on(
            async move {
                let rows = tokio::task::spawn_blocking(move || {
                    rclash_backend::rule_content::map_managed_payload(&paths, &name, |line| {
                        RuleEntry {
                            rule_type: behavior.as_str().into(),
                            payload: line.into(),
                            proxy: "—".into(),
                            ..Default::default()
                        }
                    })
                })
                .await
                .ok()
                .flatten();
                app.update_if(move |s, _| {
                    if revision != s.page_revision || epoch != s.session.epoch {
                        return false;
                    }
                    let Some(view) = s
                        .data
                        .provider_view
                        .as_mut()
                        .filter(|v| Arc::ptr_eq(&v.request, &request))
                    else {
                        return false;
                    };
                    view.loading = false;
                    if let Some(rows) = rows {
                        view.references_only = false;
                        view.rows = rows;
                    }
                    s.data.rules_view.get_mut().take();
                    true
                });
            },
            &self.runtime,
        );
    }

    pub(super) fn stop_page(&mut self) {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            self.data.offline_proxies = Default::default();
        }
        if self.diff_busy {
            self.diff_busy = false;
            self.profiles.show_diff = false;
        }
        self.close_rule_provider();
        if !self.visible || self.page != NavPage::Proxies {
            self.data.proxy_providers = Vec::new();
        }
        self.route_revision = self.route_revision.wrapping_add(1);
        if self.exit_ip_loading {
            self.exit_ip_loading = false;
            self.exit_ip = None;
        }
        for probe in &mut self.service_probes {
            if probe.status == super::ServiceProbeStatus::Probing {
                probe.status = super::ServiceProbeStatus::Idle;
            }
        }
        self.data.live_totals_at = None;
        self.page_revision = self.page_revision.wrapping_add(1);
        self.page_tasks.abort_all();
        while self.page_tasks.try_join_next().is_some() {}
        self.data.rules_refreshing = false;
        self.data.error = None;
    }

    pub(super) fn stream_plan(&self) -> StreamPlan {
        #[cfg(rclash_desktop)]
        let menubar = self.tray_speed_enabled();
        #[cfg(not(rclash_desktop))]
        let menubar = false;
        let active = self.visible && self.snapshot.is_some();
        StreamPlan::for_page(active.then_some(self.page), menubar)
    }

    // Page changes and hiding the window cancel this task via stop_page.
    pub(super) fn start_home_timer(&mut self) {
        if !self.visible || self.page != NavPage::Home {
            return;
        }
        let revision = self.page_revision;
        let app = self.app.clone();
        self.page_tasks.spawn_on(
            async move {
                let period = Duration::from_secs(1);
                let mut timer = tokio::time::interval(period);
                #[cfg(any(target_os = "linux", target_os = "android"))]
                let mut next_sample = None;
                #[cfg(not(any(target_os = "linux", target_os = "android")))]
                timer.tick().await; // Other platforms sampled synchronously on show.
                timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    let _tick = timer.tick().await;
                    // smaps_rollup walks page tables. Keep it off the UI thread and
                    // independent of the one-second uptime and stale-data clock.
                    #[cfg(any(target_os = "linux", target_os = "android"))]
                    let memory = if next_sample.is_none_or(|due| _tick >= due) {
                        next_sample = Some(_tick + Duration::from_secs(5));
                        tokio::task::spawn_blocking(rclash_backend::current_process_memory)
                            .await
                            .ok()
                    } else {
                        None
                    };
                    #[cfg(not(any(target_os = "linux", target_os = "android")))]
                    let memory = Some(rclash_backend::current_process_memory());
                    app.update_if(move |s, tx| {
                        if s.page_revision != revision {
                            return false;
                        }
                        let previous = s.app_memory;
                        if let Some(sample) = memory {
                            s.app_memory = sample;
                        }
                        let stale_cleared = s.data.memory_clock.stale(Instant::now())
                            && s.data.memory.take().is_some();
                        if s.app_memory == previous && !stale_cleared && s.connected_at.is_none() {
                            return false;
                        }
                        s.data.refresh_runtime(tx)
                    });
                }
            },
            &self.runtime,
        );
    }

    pub(super) fn sync_page(&mut self) {
        self.stop_page();
        self.ensure_editor_loaded();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if self.visible && self.page == NavPage::Proxies && self.session.backend.is_none() {
            self.load_offline_proxies();
            return;
        }
        #[cfg(rclash_desktop)]
        if self.visible && self.settings_section == Some(crate::settings::Section::Core) {
            self.refresh_core_source_async();
        }
        if !self.visible || self.snapshot.is_none() {
            // The process counter is independent of controller availability.
            #[cfg(any(windows, target_os = "linux", target_os = "android"))]
            self.start_home_timer();
            return;
        }
        #[cfg(all(debug_assertions, rclash_desktop))]
        if self.simulating_connection() && self.page == NavPage::Home {
            self.preview_traffic();
            return;
        }
        if self.page == NavPage::Home
            && self.session.capabilities.is_managed
            && matches!(
                self.local.session.pending_command(),
                Some(rclash_state::managed::HostCommand::Stop)
            )
        {
            return;
        }
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let epoch = self.session.epoch;
        let plan = self.stream_plan();
        if plan.home {
            self.ensure_home_probes();
            self.start_home_timer();
            self.subscribe(epoch, backend.subscribe_traffic(), |s, item, at, _| {
                #[cfg(rclash_desktop)]
                s.update_tray_speed(item.as_ref().ok().copied());
                Ok(s.data.push_traffic(item?, at))
            });
            if !self.session.capabilities.shares_app_process {
                self.subscribe(epoch, backend.subscribe_memory(), |client, item, at, tx| {
                    let data = &mut client.data;
                    let sample = item?;
                    if data
                        .memory_clock
                        .observe(Some(sample.inuse), true, at)
                        .is_none()
                    {
                        return Ok(false);
                    }
                    let previous = data.memory.replace(sample).map(|previous| previous.inuse);
                    Ok(previous != Some(sample.inuse) && data.refresh_runtime(tx))
                });
            }
            self.subscribe(
                epoch,
                connection_totals_samples(backend.clone()),
                |s, item, at, tx| {
                    let mut totals = item?;
                    if s.session.capabilities.shares_app_process {
                        totals.memory = None;
                    }
                    let data = &mut s.data;
                    let (count, up, down) = data.connections.totals();
                    let memory = data.memory.map(|sample| sample.inuse);
                    data.apply_connection_totals(totals, at);
                    let (new_count, new_up, new_down) = data.connections.totals();
                    // Cumulative traffic is displayed outside the runtime region.
                    let runtime_changed =
                        count != new_count || memory != data.memory.map(|sample| sample.inuse);
                    Ok((up, down) != (new_up, new_down)
                        || (runtime_changed && data.refresh_runtime(tx)))
                },
            );
        }
        if plan.connections_ws {
            self.subscribe(
                epoch,
                connection_samples(backend.clone()),
                |s, item, at, _| Ok(s.data.ingest_at(item?, at)),
            );
        }
        if plan.logs_ws && self.preferences.managed_log_level != LogLevel::Silent {
            self.subscribe(
                epoch,
                batch_logs_stream(backend.subscribe_logs(self.preferences.managed_log_level)),
                |s, item, _, _| {
                    let mut changed = false;
                    for entry in item? {
                        changed |= s.data.push_log(entry);
                    }
                    Ok(changed)
                },
            );
        }
        if cfg!(rclash_desktop) && self.page == NavPage::Proxies {
            let revision = self.page_revision;
            let app = self.app.clone();
            self.page_tasks.spawn_on(
                async move {
                    if let Ok(providers) = backend.get_proxy_providers().await {
                        app.update_if(move |state, _| {
                            if state.page_revision != revision || state.session.epoch != epoch {
                                return false;
                            }
                            state.data.proxy_providers = providers;
                            true
                        });
                    }
                },
                &self.runtime,
            );
        } else if self.page == NavPage::Rules {
            let app = self.app.clone();
            let revision = self.page_revision;
            let epoch = self.session.epoch;
            self.data.rules_refreshing = true;
            self.page_tasks.spawn_on(
                async move {
                    let (rules, providers) = rclash_state::fetch_rules(backend.as_ref()).await;
                    app.update_if(move |s, _| {
                        if s.page_revision != revision || s.session.epoch != epoch {
                            return false;
                        }
                        s.data.rules_refreshing = false;
                        match rules {
                            Ok(rules) => {
                                if s.data
                                    .selected_rule
                                    .as_ref()
                                    .is_some_and(|r| !rules.contains(r))
                                {
                                    s.data.selected_rule = None;
                                }
                                s.data.rules = rules;
                                s.data.rules_view.get_mut().take();
                            }
                            Err(err) => s.data.error = Some(redact_secrets(&err.to_string())),
                        }
                        if let Ok(providers) = providers {
                            s.data.rule_providers = providers;
                        }
                        true
                    });
                },
                &self.runtime,
            );
        }
    }

    fn subscribe<T: Send + 'static>(
        &mut self,
        epoch: u64,
        mut stream: BoxStream<'static, Result<T, CoreError>>,
        apply: fn(
            &mut Client,
            Result<T, CoreError>,
            Instant,
            &mut rune::Tx,
        ) -> Result<bool, CoreError>,
    ) {
        let revision = self.page_revision;
        let app = self.app.clone();
        self.page_tasks.spawn_on(
            async move {
                while let Some(item) = stream.next().await {
                    let received_at = Instant::now();
                    // Do not queue unbounded frames if the window stops servicing updates.
                    let (sent, received) = tokio::sync::oneshot::channel();
                    app.update_if(move |s, tx| {
                        if s.page_revision != revision || s.session.epoch != epoch {
                            return false;
                        }
                        // Windows publishes the latest traffic and counters
                        // together on the uptime tick instead of per stream.
                        let on_tick = cfg!(windows)
                            && s.page == NavPage::Home
                            && s.connected_at.is_some();
                        let changed = match apply(s, item, received_at, tx) {
                            Ok(changed) => changed && !on_tick,
                            Err(err) => {
                                s.data.error = Some(redact_secrets(&err.to_string()));
                                true
                            }
                        };
                        let _ = sent.send(());
                        changed
                    });
                    if received.await.is_err() {
                        break;
                    }
                }
            },
            &self.runtime,
        );
    }

    pub(super) fn close_connections(&mut self, id: Option<String>) {
        if self.data.closing || self.page != NavPage::Connections {
            return;
        }
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        self.data.closing = true;
        let revision = self.page_revision;
        self.data.confirm_close_all = false;
        self.data.error = None;
        let epoch = self.session.epoch;
        let app = self.app.clone();
        while self.tasks.try_join_next().is_some() {}
        self.tasks.spawn_on(
            async move {
                let result = rclash_state::close_connections(backend.as_ref(), id).await;
                let completed_at = Instant::now();
                app.update_if(move |s, _| {
                    if epoch != s.session.epoch {
                        return false;
                    }
                    s.data.closing = false;
                    if revision != s.page_revision || !s.visible {
                        return s.visible && s.page == NavPage::Connections;
                    }
                    match result {
                        Ok(snapshot) => {
                            s.data.ingest_at(snapshot, completed_at);
                        }
                        Err(err) => s.data.error = Some(redact_secrets(&err.to_string())),
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    pub(super) fn refresh_provider(&mut self, kind: ProviderKind, name: String) {
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let key = (kind, name.clone());
        if !self.data.refreshing.insert(key.clone()) {
            return;
        }
        let epoch = self.session.epoch;
        let app = self.app.clone();
        while self.tasks.try_join_next().is_some() {}
        self.tasks.spawn_on(
            async move {
                let result = kind.refresh(backend.as_ref(), name).await;
                app.update_if(move |s, _| {
                    if s.session.epoch != epoch {
                        return false;
                    }
                    s.data.refreshing.remove(&key);
                    match result {
                        Err(err) => s.error = Some(redact_secrets(&err.to_string())),
                        Ok(()) if kind == ProviderKind::Proxy => s.refresh_snapshot(),
                        Ok(()) if s.page == NavPage::Rules => s.sync_page(),
                        Ok(()) => {}
                    }
                    true
                });
            },
            &self.runtime,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_pressure_keeps_visible_logs_and_preserves_pause() {
        let mut data = Diagnostics::default();
        for _ in 0..300 {
            data.push_log(LogEntry::default());
        }
        data.toggle_log_pause();
        data.trim_history(Some(NavPage::Logs));
        assert_eq!(data.logs.len(), 300);
        data.trim_history(None);
        assert_eq!(data.logs.len(), 256);
        assert_eq!(data.paused.as_ref().unwrap().len(), 256);
    }

    #[test]
    fn idle_reclaim_requires_fresh_traffic_with_both_rates_zero() {
        let mut data = Diagnostics::default();
        let now = Instant::now();
        assert!(!data.traffic_idle(now));
        let idle = TrafficSample {
            upload_total: Some(123),
            download_total: Some(456),
            ..Default::default()
        };
        data.push_traffic(idle, now);
        assert!(data.traffic_idle(now + Duration::from_secs(2)));
        assert!(!data.traffic_idle(now + Duration::from_secs(3)));
        data.push_traffic(TrafficSample { up: 1, ..idle }, now);
        assert!(!data.traffic_idle(now));
        data.push_traffic(TrafficSample { down: 1, ..idle }, now);
        assert!(!data.traffic_idle(now));
        data.push_traffic(TrafficSample::default(), now);
        assert!(!data.traffic_idle(now));
    }

    #[test]
    fn live_totals_win_over_late_snapshots_but_not_after_a_stall() {
        let mut data = Diagnostics::default();
        let start = Instant::now();
        let snapshot = ConnectionTotals {
            active_count: 42,
            upload_total: 5,
            download_total: 8,
            memory: None,
        };
        let sample =
            serde_json::from_str(r#"{"up":1,"down":2,"upTotal":9,"downTotal":12}"#).unwrap();
        data.push_traffic(sample, start);
        data.apply_connection_totals(snapshot, start + Duration::from_secs(1));
        assert_eq!(data.connections.totals(), (42, 9, 12));
        data.apply_connection_totals(snapshot, start + Duration::from_secs(3));
        assert_eq!(data.connections.totals(), (42, 5, 8));
        let legacy = serde_json::from_str(r#"{"up":3,"down":4}"#).unwrap();
        data.push_traffic(sample, start + Duration::from_secs(4));
        data.push_traffic(legacy, start + Duration::from_secs(5));
        data.apply_connection_totals(snapshot, start + Duration::from_secs(5));
        assert_eq!(data.connections.totals(), (42, 5, 8));
    }

    #[test]
    fn steady_traffic_skips_redraw_but_keeps_sampling() {
        let mut data = Diagnostics::default();
        let at = Instant::now();
        let sample = |timestamp_secs| TrafficSample {
            timestamp_secs,
            ..Default::default()
        };
        let cap = TRAFFIC_HISTORY_CAP as u64;
        for second in 1..=cap {
            assert!(data.push_traffic(sample(second), at));
        }
        let later = at + Duration::from_secs(1);
        let same_totals = TrafficSample {
            upload_total: Some(0),
            download_total: Some(0),
            ..sample(cap + 1)
        };
        assert!(!data.push_traffic(same_totals, later));
        assert_eq!(data.traffic.latest(), Some(same_totals));
        assert_eq!(data.live_totals_at, Some(later));
        assert!(data.push_traffic(
            TrafficSample {
                download_total: Some(1),
                timestamp_secs: cap + 2,
                ..same_totals
            },
            later
        ));
        assert!(data.push_traffic(sample(cap + 4), later)); // A missing second changes the chart.

        data.traffic.clear();
        data.push_traffic(
            TrafficSample {
                down: 10,
                ..sample(1)
            },
            at,
        );
        for second in 2..=cap {
            data.push_traffic(sample(second), at);
        }
        assert!(data.push_traffic(sample(cap + 1), later)); // The peak leaves the chart.
    }

    #[test]
    fn paused_logs_keep_receiving_without_changing_the_visible_rows() {
        let mut data = Diagnostics::default();
        data.toggle_log_pause();
        let (rows, version) = data.visible_logs(LogLevel::Info, "");
        let entry = |payload: &str| LogEntry {
            level: LogLevel::Info,
            payload: payload.into(),
            ..Default::default()
        };
        assert!(data.push_log(entry("first"))); // Enables Clear.
        assert!(!data.push_log(entry("second")));
        assert!(!data.push_log(entry("third")));
        let (still_paused, paused_version) = data.visible_logs(LogLevel::Info, "");
        assert!(Arc::ptr_eq(&rows, &still_paused));
        assert_eq!(version, paused_version);
        assert!(still_paused.is_empty());
        data.toggle_log_pause();
        let (live, _) = data.visible_logs(LogLevel::Info, "");
        assert!(live
            .iter()
            .map(|entry| entry.payload.as_str())
            .eq(["first", "second", "third"]));
    }

    #[test]
    fn connection_keys_reuse_stable_order_and_resolve_live_counters() {
        let mut data = Diagnostics::default();
        let at = Instant::now();
        let frame = |upload, rule: &str| ConnectionSnapshot {
            connections: [("a", upload, rule), ("b", 5, "proxy")]
                .map(|(id, upload, rule)| rclash_core::models::ConnectionRecord {
                    id: id.into(),
                    rule: rule.into(),
                    upload,
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        assert!(data.ingest_at(frame(1, "proxy"), at));
        let (keys, version) = data.connection_keys("proxy");
        assert!(!data.ingest_at(frame(1, "proxy"), at));
        assert!(data.ingest_at(frame(2, "proxy"), at));
        let (next, next_version) = data.connection_keys(" proxy ");
        assert!(Arc::ptr_eq(&keys, &next));
        assert_eq!(version, next_version);
        assert_eq!(
            data.connections
                .row_for_key(&keys[0])
                .unwrap()
                .record
                .upload,
            2
        );

        data.sort = Some((ConnectionSortColumn::Upload, SortDirection::Descending));
        assert_eq!(data.connection_keys("proxy").0[0].id.as_ref(), "b");
        data.ingest_at(frame(8, "proxy"), at);
        assert_eq!(data.connection_keys("proxy").0[0].id.as_ref(), "a");
        data.sort = None;
        assert_eq!(data.connection_keys("proxy").0.len(), 2);
        data.ingest_at(frame(9, "direct"), at);
        assert_eq!(
            data.connection_keys("proxy").0.as_slice(),
            &[ConnectionKey::from("b")]
        );
    }

    #[test]
    fn older_connection_sample_does_not_overwrite_a_newer_close_result() {
        let mut data = Diagnostics::default();
        let start = Instant::now();
        let active = || ConnectionSnapshot {
            connections: vec![rclash_core::models::ConnectionRecord {
                id: "one".into(),
                ..Default::default()
            }],
            ..Default::default()
        };

        data.ingest_at(active(), start);
        data.ingest_at(
            ConnectionSnapshot::default(),
            start + std::time::Duration::from_secs(1),
        );
        assert!(!data.ingest_at(active(), start + Duration::from_millis(500)));

        assert_eq!(data.connections.active_count(), 0);
        assert_eq!(data.connections.closed_count(), 1);
    }
}
