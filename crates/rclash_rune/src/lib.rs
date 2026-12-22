use rclash_core::config::Preferences;
use rclash_core::{
    models::{CoreConfig, ProxiesSnapshot, RoutingMode},
    traits::CoreBackend,
};
use rclash_state::{EndpointSession, HostCapabilities, ModeRequest, Selection};
use rune::{App, AppHandle, AppSpec};
use std::{path::PathBuf, sync::Arc};
use tokio::{runtime::Handle, task::JoinSet};

mod proxies;

struct Client {
    app: AppHandle<Self>,
    runtime: Handle,
    tasks: JoinSet<()>,
    endpoints: Vec<Arc<dyn CoreBackend>>,
    active: usize,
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
        self.session.disconnect();
        self.snapshot = None;
        self.config = CoreConfig::default();
        self.error = None;
    }

    fn connect(&mut self, index: usize) {
        self.disconnect();
        self.active = index;
        self.session
            .connect(self.endpoints[index].clone(), HostCapabilities::default());
        let Some(request) = self.session.snapshot() else {
            return;
        };
        let app = self.app.clone();
        self.tasks.spawn_on(
            async move {
                let snapshot = request.await;
                app.update_if(move |state, _| {
                    let Some(update) = state.session.restore(snapshot) else {
                        return false;
                    };
                    state.error = update.error;
                    state.snapshot = update.proxies;
                    if let Some(config) = update.config {
                        state.config = config;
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

    fn select(&mut self, group: String, node: String) {
        self.error = None;
        if let Some(request) = self.session.selections.begin(group, node) {
            self.send(request);
        }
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

pub fn run(endpoints: Vec<Arc<dyn CoreBackend>>, runtime: Handle, preferences_path: PathBuf) {
    assert!(!endpoints.is_empty());
    let mut spec = AppSpec::without_init("Rclash Rune", (800., 420.), proxies::view);
    spec.min_size = Some((400., 380.));
    let app = App::new(spec);
    let handle = app.handle();
    let init = handle.clone();
    app.init(move || Client {
        app: init,
        runtime,
        endpoints,
        preferences: Preferences::load_or_default(&preferences_path),
        session: Default::default(),
        preferences_path,
        active: 0,
        config: Default::default(),
        snapshot: None,
        error: None,
        tasks: JoinSet::new(),
    })
    .on_ready(move |_| handle.update(|s, _| s.connect(0)))
    .run();
}
