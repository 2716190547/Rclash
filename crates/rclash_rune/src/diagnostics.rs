use super::Client;
use futures::{stream::BoxStream, StreamExt};
use rclash_backend::{
    batch_logs_stream,
    streams::{connection_samples, connection_totals_samples},
    ConnectionsTracker, StreamPlan,
};
use rclash_core::{
    buffers::{redact_secrets, redact_secrets_cow, LogBuffer, TrafficHistory},
    models::{
        ConnectionKey, ConnectionSnapshot, ConnectionSortColumn,
        ConnectionStatusFilter, ConnectionTotals, LogEntry, LogLevel, MemorySample, ProxyProvider,
        RuleEntry, RuleProvider, SortDirection, TrafficSample,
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
    fn ingest_at(&mut self, snapshot: ConnectionSnapshot, updated_at: Instant) {
        if self
            .last_connection_update
            .is_some_and(|latest| updated_at < latest)
        {
            return;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.last_connection_update = Some(updated_at);
        if let Some(inuse) = self
            .memory_clock
            .observe(snapshot.memory, false, updated_at)
        {
            self.memory = Some(MemorySample { inuse, oslimit: 0 });
        }
        let changes = self.connections.ingest(snapshot, now);
        self.cache.get_mut().take_if(|view| {
            changes.invalidates_order(view.filter, view.sort.map(|(column, _)| column))
        });
    }

    fn push_traffic(&mut self, sample: TrafficSample, received_at: Instant) {
        self.traffic.push(sample);
        self.live_totals_at = sample.upload_total.zip(sample.download_total).map(|(upload, download)| {
            self.connections.upload_total = upload;
            self.connections.download_total = download;
            received_at
        });
    }

    fn apply_connection_totals(&mut self, mut totals: ConnectionTotals, updated_at: Instant) {
        if self
            .last_connection_update
            .is_some_and(|latest| updated_at < latest)
        {
            return;
        }
        self.last_connection_update = Some(updated_at);
        if let Some(inuse) = self.memory_clock.observe(totals.memory, false, updated_at) {
            self.memory = Some(MemorySample { inuse, oslimit: 0 });
        }
        if self.live_totals_at.is_some_and(|last| updated_at.saturating_duration_since(last) < Duration::from_secs(3)) {
            totals.upload_total = self.connections.upload_total;
            totals.download_total = self.connections.download_total;
        }
        self.connections.apply_totals(totals);
    }

    fn should_apply_connection_result(&self, completed_at: Instant) -> bool {
        self.last_connection_update
            .map_or(true, |updated_at| updated_at <= completed_at)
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

    pub fn push_log(&mut self, mut entry: LogEntry) {
        if let std::borrow::Cow::Owned(payload) = redact_secrets_cow(&entry.payload) {
            entry.payload = payload;
        }
        if self.paused.is_none() {
            if let Some(view) = self.log_view.get_mut() {
                if self
                    .logs
                    .push_filtered(entry, Some(&mut view.rows), view.level, &view.query)
                {
                    let version = self.log_view_version.get().wrapping_add(1);
                    self.log_view_version.set(version);
                    view.version = version;
                }
                return;
            }
        }
        self.logs.push(entry);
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
                    let payload = rclash_backend::rule_content::managed_payload(&paths, &name)?;
                    Some(
                        payload
                            .into_iter()
                            .map(|line| RuleEntry {
                                rule_type: behavior.as_str().into(),
                                payload: line.into(),
                                proxy: "—".into(),
                                ..Default::default()
                            })
                            .collect::<Vec<_>>(),
                    )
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

    pub(super) fn sync_page(&mut self) {
        self.stop_page();
        self.ensure_editor_loaded();
        #[cfg(rclash_desktop)]
        if self.visible && self.page == NavPage::Settings {
            self.refresh_core_source_async();
        }
        if !self.visible || self.snapshot.is_none() {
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
        // Keep the uptime display ticking only while the dashboard is visible.
        if plan.home {
            self.ensure_home_probes();
            let revision = self.page_revision;
            let app = self.app.clone();
            self.page_tasks.spawn_on(
                async move {
                    let period = std::time::Duration::from_secs(1);
                    let mut timer =
                        tokio::time::interval_at(tokio::time::Instant::now() + period, period);
                    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    loop {
                        timer.tick().await;
                        let rss = rclash_backend::current_process_rss_bytes();
                        app.update_if(move |s, tx| {
                            if s.page_revision != revision {
                                return false;
                            }
                            let prev_rss = s.app_memory_bytes;
                            let had_memory = s.data.memory.is_some();
                            s.app_memory_bytes = rss;
                            let stale_cleared = if s.data.memory_clock.stale(Instant::now()) {
                                s.data.memory = None;
                                had_memory
                            } else {
                                false
                            };
                            if rss == prev_rss && !stale_cleared && s.connected_at.is_none() {
                                return false;
                            }
                            tx.retained_only(s.data.runtime_region.token());
                            true
                        });
                    }
                },
                &self.runtime,
            );
            let mut stream = backend.subscribe_traffic();
            let revision = self.page_revision;
            let app = self.app.clone();
            self.page_tasks.spawn_on(
                async move {
                    while let Some(item) = stream.next().await {
                        let received_at = Instant::now();
                        let (sent, received) = tokio::sync::oneshot::channel();
                        app.update_if(move |s, _| {
                            if s.page_revision != revision || s.session.epoch != epoch {
                                return false;
                            }
                            match item {
                                Ok(sample) => {
                                    s.data.push_traffic(sample, received_at);
                                    #[cfg(rclash_desktop)]
                                    s.update_tray_speed(Some(sample));
                                }
                                Err(err) => {
                                    #[cfg(rclash_desktop)]
                                    s.update_tray_speed(None);
                                    s.data.error = Some(redact_secrets(&err.to_string()));
                                }
                            }
                            let _ = sent.send(());
                            true
                        });
                        if received.await.is_err() {
                            break;
                        }
                    }
                },
                &self.runtime,
            );
            self.subscribe(epoch, backend.subscribe_memory(), |data, sample, at, tx| {
                if data
                    .memory_clock
                    .observe(Some(sample.inuse), true, at)
                    .is_none()
                {
                    return;
                }
                data.memory = Some(sample);
                if let Some(token) = data.runtime_region.mount_token() {
                    tx.retained_only(token);
                }
            });
            self.subscribe(
                epoch,
                connection_totals_samples(backend.clone()),
                |data, totals, at, _| data.apply_connection_totals(totals, at),
            );
        }
        if plan.connections_ws {
            self.subscribe(
                epoch,
                connection_samples(backend.clone()),
                |data, snapshot, at, _| data.ingest_at(snapshot, at),
            );
        }
        if plan.logs_ws && self.preferences.managed_log_level != LogLevel::Silent {
            self.subscribe(
                epoch,
                batch_logs_stream(backend.subscribe_logs(self.preferences.managed_log_level)),
                |data, entries: Vec<LogEntry>, _, _| {
                    for entry in entries {
                        data.push_log(entry);
                    }
                },
            );
        }
        if self.page == NavPage::Proxies {
            let revision = self.page_revision;
            let app = self.app.clone();
            self.page_tasks.spawn_on(async move {
                if let Ok(providers) = backend.get_proxy_providers().await {
                    app.update_if(move |state, _| {
                        if state.page_revision != revision || state.session.epoch != epoch {
                            return false;
                        }
                        state.data.proxy_providers = providers;
                        true
                    });
                }
            }, &self.runtime);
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
        apply: fn(&mut Diagnostics, T, Instant, &mut rune::Tx),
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
                        match item {
                            Ok(item) => apply(&mut s.data, item, received_at, tx),
                            Err(err) => s.data.error = Some(redact_secrets(&err.to_string())),
                        }
                        let _ = sent.send(());
                        true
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
                        Ok(snapshot) if s.data.should_apply_connection_result(completed_at) => {
                            s.data.ingest_at(snapshot, completed_at);
                        }
                        Ok(_) => (),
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
    fn live_totals_win_over_late_snapshots_but_not_after_a_stall() {
        let mut data = Diagnostics::default();
        let start = Instant::now();
        let snapshot = ConnectionTotals { active_count: 42, upload_total: 5, download_total: 8, memory: None };
        let sample = serde_json::from_str(r#"{"up":1,"down":2,"upTotal":9,"downTotal":12}"#).unwrap();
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
        data.ingest_at(frame(1, "proxy"), at);
        let (keys, version) = data.connection_keys("proxy");
        data.ingest_at(frame(2, "proxy"), at);
        let (next, next_version) = data.connection_keys(" proxy ");
        assert!(Arc::ptr_eq(&keys, &next));
        assert_eq!(version, next_version);
        assert_eq!(data.connections.row_for_key(&keys[0]).unwrap().record.upload, 2);

        data.sort = Some((ConnectionSortColumn::Upload, SortDirection::Descending));
        assert_eq!(data.connection_keys("proxy").0[0].id.as_ref(), "b");
        data.ingest_at(frame(8, "proxy"), at);
        assert_eq!(data.connection_keys("proxy").0[0].id.as_ref(), "a");
        data.sort = None;
        assert_eq!(data.connection_keys("proxy").0.len(), 2);
        data.ingest_at(frame(9, "direct"), at);
        assert_eq!(data.connection_keys("proxy").0.as_slice(), &[ConnectionKey::from("b")]);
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
        data.ingest_at(active(), start + std::time::Duration::from_millis(500));

        assert_eq!(data.connections.active_count(), 0);
        assert_eq!(data.connections.closed_count(), 1);
    }
}
