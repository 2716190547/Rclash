//! GPUI comparison window. No startup, discovery, tray, service or system proxy.
use gpui::{prelude::*, *};
use gpui_component::input::InputState;
use rclash_app::{
    assets::AppAssets,
    state::AppStore,
    theme::{self, ThemeColors},
    tokens as tk,
    tokio_bridge::TokioBridge,
    views::{
        components::{render_segment, render_segmented},
        proxies::render_proxies,
        ui_rem, PageLayout,
    },
};
use rclash_backend::ExternalCoreBackend;
use rclash_core::{
    config::{AppPaths, Preferences},
    i18n::ZH_CN,
    models::{CoreEndpoint, RoutingMode},
};
use std::sync::Arc;

struct Preview {
    store: Entity<AppStore>,
    search: Entity<InputState>,
    endpoints: [CoreEndpoint; 2],
    active: usize,
}

impl Preview {
    fn connect(&mut self, index: usize, cx: &mut Context<Self>) {
        let endpoint = self.endpoints[index].clone();
        let backend = Arc::new(ExternalCoreBackend::new(endpoint).unwrap());
        self.active = index;
        let request = self.store.update(cx, |s, _| {
            s.reset_runtime_telemetry();
            s.session
                .connect(backend, rclash_state::HostCapabilities::default());
            s.last_error = None;
            s.session.snapshot().unwrap()
        });
        let task = cx.global::<TokioBridge>().spawn(request);
        let store = self.store.clone();
        cx.spawn(async move |_, cx| {
            let result = task.await.unwrap();
            store.update(cx, |s, cx| {
                let Some(update) = s.session.restore(result) else {
                    return;
                };
                s.last_error = update.error;
                if let Some(config) = update.config {
                    s.core_config = config;
                }
                if let Some(proxies) = update.proxies {
                    s.proxies = proxies;
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme =
            ThemeColors::from_spec(rclash_core::theme::PaletteSpec::resolve("default", false));
        let layout = PageLayout::new(window.viewport_size().width.into(), 1.);
        let endpoints = render_segmented("endpoints", Some(self.active), 2, false, &theme)
            .w(ui_rem(tk::SIDEBAR_W))
            .children(self.endpoints.iter().enumerate().map(|(i, ep)| {
                render_segment(
                    ep.id.clone(),
                    ep.name.clone(),
                    self.active == i,
                    &theme,
                    cx.listener(move |s, _, _, cx| s.connect(i, cx)),
                )
            }));
        let current = self.store.read(cx).core_config.mode;
        let modes = render_segmented(
            "modes",
            RoutingMode::ALL.iter().position(|m| *m == current),
            3,
            false,
            &theme,
        )
        .w(ui_rem(tk::HOME_MODE_W))
        .children(
            RoutingMode::ALL
                .into_iter()
                .zip([ZH_CN.mode_rule, ZH_CN.mode_global, ZH_CN.mode_direct])
                .map(|(mode, label)| {
                    let store = self.store.clone();
                    render_segment(
                        mode.as_mihomo_str(),
                        label,
                        mode == current,
                        &theme,
                        move |_, _, cx| {
                            store.update(cx, |s, cx| s.set_routing_mode(mode, cx));
                        },
                    )
                }),
        );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg)
            .child(
                div()
                    .flex()
                    .gap(ui_rem(tk::GAP_TOOLBAR))
                    .px(ui_rem(layout.pad))
                    .pt(ui_rem(layout.pad))
                    .items_center()
                    .child(endpoints)
                    .child(modes)
                    .when_some(self.store.read(cx).last_error.clone(), |row, error| {
                        row.text_color(theme.health_error).child(error)
                    }),
            )
            .child(render_proxies(
                &self.store,
                &self.search,
                layout,
                &theme,
                &ZH_CN,
                cx,
            ))
    }
}

fn main() {
    let endpoints: [CoreEndpoint; 2] = serde_json::from_str(
        &std::env::args()
            .nth(1)
            .expect("Launch via selection_preview.py"),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: dir.path().into(),
        data_dir: dir.path().into(),
    };
    eprintln!("GPUI preferences: {}", paths.preferences_file().display());
    gpui_platform::application()
        .with_assets(AppAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            theme::init_components(cx);
            cx.set_global(TokioBridge::new().unwrap());
            let opening = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1060.), px(560.)),
                        cx,
                    ))),
                    ..Default::default()
                },
                move |window, cx| {
                    window.set_window_title("Rclash GPUI · 模拟端点");
                    let view = cx.new(|cx| {
                        let store = cx.new(|_| AppStore::new(Preferences::default(), paths));
                        let search = cx.new(|cx| {
                            InputState::new(window, cx)
                                .placeholder(ZH_CN.proxies_search_placeholder)
                        });
                        cx.observe(&store, |_, _, cx| cx.notify()).detach();
                        cx.observe(&search, |_, _, cx| cx.notify()).detach();
                        let mut preview = Preview {
                            store,
                            search,
                            endpoints,
                            active: 0,
                        };
                        preview.connect(0, cx);
                        preview
                    });
                    cx.new(|cx| gpui_component::Root::new(view, window, cx))
                },
            );
            cx.spawn(async move |cx| {
                opening.await.unwrap();
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}
