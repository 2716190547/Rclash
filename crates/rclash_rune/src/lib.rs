use rclash_core::config::Preferences;
use rclash_core::{models::ProxiesSnapshot, traits::CoreBackend};
use rclash_state::{Selection, Selections};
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
    generation: u64,
    snapshot: Option<ProxiesSnapshot>,
    error: Option<String>,
    selections: Selections,
    preferences: Preferences,
    preferences_path: PathBuf,
}

impl Client {
    fn connect(&mut self, index: usize) {
        self.tasks.abort_all();
        while self.tasks.try_join_next().is_some() {}
        self.selections.reset();
        self.active = index;
        self.generation = self.generation.wrapping_add(1);
        self.snapshot = None;
        self.error = None;
        let generation = self.generation;
        let app = self.app.clone();
        let backend = self.endpoints[index].clone();
        self.tasks.spawn_on(
            async move {
                let result = backend.get_proxies().await;
                app.update_if(move |state, _| {
                    if state.generation != generation {
                        return false;
                    }
                    match result {
                        Ok(snapshot) => state.snapshot = Some(snapshot),
                        Err(err) => state.error = Some(err.to_string()),
                    }
                    true
                });
            },
            &self.runtime,
        );
    }

    fn select(&mut self, group: String, node: String) {
        self.error = None;
        if let Some(request) = self.selections.begin(group, node) {
            self.send(request);
        }
    }

    fn send(&mut self, request: Selection) {
        while self.tasks.try_join_next().is_some() {}
        let app = self.app.clone();
        let backend = self.endpoints[self.active].clone();
        self.tasks.spawn_on(
            async move {
                let result = request.execute(backend.as_ref()).await;
                app.update_if(move |state, _| {
                    let Some(snapshot) = state.snapshot.as_mut() else {
                        return false;
                    };
                    let Some(update) =
                        state
                            .selections
                            .finish(request, result, snapshot, &mut state.preferences)
                    else {
                        return false;
                    };
                    if update.save {
                        if let Err(err) = state.preferences.save_atomic(&state.preferences_path) {
                            state.error = Some(err.to_string());
                        }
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
        selections: Default::default(),
        preferences_path,
        active: 0,
        generation: 0,
        snapshot: None,
        error: None,
        tasks: JoinSet::new(),
    })
    .on_ready(move |_| handle.update(|s, _| s.connect(0)))
    .run();
}
