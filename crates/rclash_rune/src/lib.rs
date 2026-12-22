use rclash_core::{models::ProxiesSnapshot, traits::CoreBackend};
use rune::{col, text, App, AppHandle, AppSpec, Cx, El};
use std::{path::PathBuf, sync::Arc};
use tokio::{runtime::Handle, task::JoinSet};

struct Client {
    app: AppHandle<Self>,
    runtime: Handle,
    tasks: JoinSet<()>,
    endpoints: Vec<Arc<dyn CoreBackend>>,
    active: usize,
    generation: u64,
    snapshot: Option<ProxiesSnapshot>,
    error: Option<String>,
    preferences_path: PathBuf,
}

impl Client {
    fn connect(&mut self, index: usize) {
        self.tasks.abort_all();
        while self.tasks.try_join_next().is_some() {}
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
}

fn view(state: &Client, cx: &mut Cx<Client>) -> El {
    let theme = rune::tok::theme(cx.system_dark());
    let message = match (&state.snapshot, &state.error) {
        (_, Some(error)) => error.clone(),
        (Some(snapshot), _) => format!("{} 个代理组", snapshot.groups.len()),
        _ => "连接中…".into(),
    };
    col()
        .w_full()
        .h_full()
        .center()
        .fill(theme.bg)
        .child(text(message).color(theme.text))
}

pub fn run(endpoints: Vec<Arc<dyn CoreBackend>>, runtime: Handle, preferences_path: PathBuf) {
    let mut spec = AppSpec::without_init("Rclash · Rune", (840., 600.), view);
    spec.min_size = Some((400., 380.));
    let app = App::new(spec);
    let handle = app.handle();
    let init = handle.clone();
    app.init(move || Client {
        app: init,
        runtime,
        endpoints,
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
