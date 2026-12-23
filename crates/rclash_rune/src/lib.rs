use futures::StreamExt;
use rclash_core::config::Preferences;
use rclash_core::{
    models::{CoreConfig, ProxiesSnapshot, RoutingMode},
    traits::CoreBackend,
};
use rclash_state::{EndpointSession, HostCapabilities, ModeRequest, Selection};
use rune::{App, AppHandle, AppSpec};
use std::{path::PathBuf, sync::Arc};
use tokio::{runtime::Handle, task::JoinSet};

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub mod desktop;
mod diagnostics;
pub mod endpoints;
mod lists;
mod local;
mod profiles;
mod proxies;
mod shell;
use rclash_core::navigation::NavPage;

struct Client {
    app: AppHandle<Self>,
    runtime: Handle,
    tasks: JoinSet<()>,
    endpoints: Vec<Arc<dyn CoreBackend>>,
    active: usize,
    page: NavPage,
    page_revision: u64,
    page_tasks: JoinSet<()>,
    data: diagnostics::Diagnostics,
    foreground: bool,
    refreshing: bool,
    followup: bool,
    search: rune::TextEdit,
    connection_query: rune::TextEdit,
    rules_query: rune::TextEdit,
    logs_query: rune::TextEdit,
    delay_url: rune::TextEdit,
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
    preferences: Preferences,
    preferences_path: PathBuf,
}

impl Client {
    fn disconnect(&mut self) {
        self.tasks.abort_all();
        while self.tasks.try_join_next().is_some() {}
        self.stop_page();
        self.data = Default::default();
        self.session.disconnect();
        self.refreshing = false;
        self.followup = false;
        self.snapshot = None;
        self.profiles.chain = None;
        self.config = CoreConfig::default();
        self.error = None;
    }

    fn connect(&mut self, index: usize) {
        if index >= self.endpoints.len() {
            return;
        }
        self.disconnect();
        self.active = index;
        if let Some(endpoint) = self.endpoints[index].endpoint() {
            self.preferences.active_endpoint_id = Some(endpoint.id.clone());
            self.save_preferences();
        }
        self.session.connect(
            self.endpoints[index].clone(),
            HostCapabilities {
                profiles: self.local.host.is_some(),
                ..HostCapabilities::default()
            },
        );
        self.refresh_snapshot();
    }

    fn refresh_snapshot(&mut self) {
        if self.refreshing {
            self.followup = true;
            return;
        }
        let Some(request) = self.session.snapshot() else {
            return;
        };
        self.refreshing = true;
        while self.tasks.try_join_next().is_some() {}
        let app = self.app.clone();
        self.tasks.spawn_on(
            async move {
                let snapshot = request.await;
                app.update_if(move |state, _| {
                    let Some(update) = state.session.restore(snapshot) else {
                        return false;
                    };
                    state.refreshing = false;
                    state.error = update.error;
                    let initial = state.snapshot.is_none();
                    if let Some(proxies) = update.proxies {
                        if let Some(before) = &state.snapshot {
                            state.session.chain_delays.observe_groups(before, &proxies);
                        }
                        state.snapshot = Some(proxies);
                    }
                    if let Some(providers) = update.providers {
                        state.data.proxy_providers = providers;
                    }
                    if let Some(config) = update.config {
                        state.config = config;
                    }
                    if initial && state.snapshot.is_some() {
                        state.sync_page();
                    }
                    if std::mem::take(&mut state.followup) || update.retry {
                        state.refresh_snapshot();
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    fn save_preferences(&mut self) {
        if let Err(err) = self.preferences.save_atomic(&self.preferences_path) {
            self.error = Some(err.to_string());
        }
    }

    fn change_mode(&mut self, mode: RoutingMode) {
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
                    if let Some(error) = update.error {
                        state.error = Some(error);
                    }
                    if let Some(next) = update.next {
                        state.send_mode(next);
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    fn measure(&mut self, names: &[String]) {
        let (Some(backend), Some(snapshot)) =
            (self.session.backend.clone(), self.snapshot.as_ref())
        else {
            return;
        };
        let requests = self
            .session
            .begin_delays(snapshot, names.iter().map(String::as_str));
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
                    app.update_if(move |state, _| {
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
                            state.session.finish_delay(request, result.ok(), snapshot);
                        }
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
                    if let Some(error) = update.error {
                        state.error = Some(error);
                    }
                    if let Some(next) = update.next {
                        state.send(next);
                    }
                    true
                });
            },
            &self.runtime,
        );
    }
}

pub fn run(
    endpoints: Vec<Arc<dyn CoreBackend>>,
    runtime: Handle,
    paths: rclash_core::config::AppPaths,
    secrets: Arc<dyn rclash_backend::profile_sync::SubscriptionSecrets>,
    host: Option<Arc<dyn rclash_state::managed::ManagedHost>>,
) {
    let preferences_path = paths.preferences_file();
    let preferences = Preferences::load_or_default(&preferences_path);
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
    let page = if endpoints.is_empty() {
        NavPage::Profiles
    } else {
        NavPage::Proxies
    };
    let mut spec = AppSpec::without_init("Rclash Rune", (960., 680.), shell::view);
    spec.min_size = Some((rclash_core::layout::WINDOW_MIN_W, 380.));
    let app = App::new(spec);
    let handle = app.handle();
    let init = handle.clone();
    app.init(move || Client {
        app: init,
        runtime,
        endpoints,
        delay_url: rune::TextEdit::new(&preferences.delay_test_url),
        endpoint_name: Default::default(),
        endpoint_url: Default::default(),
        endpoint_secret: rune::TextEdit::default().secure(),
        secrets: secrets.clone(),
        profile_rollback: None,
        preferences,
        page,
        page_revision: 0,
        page_tasks: JoinSet::new(),
        data: Default::default(),
        foreground: true,
        refreshing: false,
        followup: false,
        connection_query: Default::default(),
        rules_query: Default::default(),
        logs_query: Default::default(),
        profiles: profiles::Library::open(paths, secrets),
        local: local::Local::new(host),
        session: Default::default(),
        preferences_path,
        active,
        search: Default::default(),
        config: Default::default(),
        snapshot: None,
        error: None,
        tasks: JoinSet::new(),
    })
    .on_ready(move |_| {
        let startup_error = startup_error.clone();
        handle.update(move |s, _| {
            s.sync_local();
            s.start_subscription_updates();
            if !s.endpoints.is_empty() {
                s.connect(s.active);
            }
            if let Some(error) = startup_error {
                s.error = Some(error);
            }
        })
    })
    .run();
}
