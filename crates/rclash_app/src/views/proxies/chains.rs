use super::*;
use gpui_component::{
    select::{SearchableVec, Select, SelectState},
    IndexPath, WindowExt,
};
use rclash_backend::{
    proxy_chain::{self, ChainEdit},
    OverridePipeline, ProfileStore,
};

pub(super) fn node_menu(
    tile: Stateful<Div>,
    store: &Entity<AppStore>,
    profile_id: &str,
    name: &str,
    removable: bool,
    theme: &ThemeColors,
) -> AnyElement {
    let store = store.clone();
    let profile_id = profile_id.to_owned();
    let name = name.to_owned();
    let theme = theme.clone();
    tile.context_menu(move |menu, _, cx| {
        let state = store.read(cx);
        let labels = proxy_chain::labels(state.preferences.effective_locale());
        let supported = proxy_chain::validate_engine(state.preferences.core_engine);
        let edit = ChainEdit {
            profile_id: profile_id.clone(),
            landing: name.clone(),
            upstream: None,
        };
        let target = store.clone();
        let style = theme.clone();
        let draft = edit.clone();
        let mut menu = menu.item(
            PopupMenuItem::new(labels.edit)
                .disabled(supported.is_err())
                .on_click(move |_, window, cx| choose(&target, draft.clone(), &style, window, cx)),
        );
        if let Err(err) = supported {
            menu = menu.label(err.to_string());
        }
        if removable {
            let target = store.clone();
            let test = store.clone();
            let name = name.clone();
            let result = rclash_state::delay::chain_delay_label(
                state.session.chain_delays.get(&name),
                state.preferences.effective_locale(),
            );
            menu = menu
                .label(labels.limit)
                .item(PopupMenuItem::new(result).on_click(move |_, _, cx| {
                    test.update(cx, |s, cx| s.test_chain_delay(name.clone(), cx));
                }));
            menu = menu.item(
                PopupMenuItem::new(labels.remove).on_click(move |_, window, cx| {
                    confirm(&target, edit.clone(), window, cx);
                }),
            );
        }
        menu
    })
    .into_any()
}

fn choose(
    store: &Entity<AppStore>,
    edit: ChainEdit,
    theme: &ThemeColors,
    window: &mut Window,
    cx: &mut App,
) {
    let state = store.read(cx);
    let labels = proxy_chain::labels(state.preferences.effective_locale());
    let pipeline = OverridePipeline::new(ProfileStore::new(state.paths.clone()));
    let choices =
        match proxy_chain::upstream_candidates(&pipeline, &state.profile_index, &edit.landing) {
            Ok(names) => names,
            Err(err) => {
                let _ = window.prompt(
                    PromptLevel::Warning,
                    labels.edit,
                    Some(&err.to_string()),
                    &[PromptButton::new("OK")],
                    cx,
                );
                return;
            }
        };
    let current = state
        .chain_profile()
        .and_then(|p| p.proxy_chains.get(&edit.landing));
    let selected = choices
        .iter()
        .position(|choice| Some(choice) == current)
        .map(IndexPath::new);
    let input = cx.new(|cx| {
        SelectState::new(SearchableVec::new(choices), selected, window, cx).searchable(true)
    });
    let store = store.clone();
    let theme = theme.clone();
    window.open_dialog(cx, move |dialog, _, _| {
        let input_value = input.clone();
        let target = store.clone();
        let draft = edit.clone();
        dialog
            .title(format!("{} · {}", labels.edit, edit.landing))
            .child(Select::new(&input).placeholder(labels.choose).w_full())
            .footer(toolbar_btn(
                "preview-proxy-chain",
                labels.preview,
                true,
                &theme,
                move |_, window, cx| {
                    let Some(upstream) = input_value.read(cx).selected_value().cloned() else {
                        return;
                    };
                    let mut edit = draft.clone();
                    edit.upstream = Some(upstream);
                    window.close_dialog(cx);
                    confirm(&target, edit, window, cx);
                },
            ))
    });
}

fn confirm(store: &Entity<AppStore>, edit: ChainEdit, window: &mut Window, cx: &mut App) {
    let state = store.read(cx);
    let labels = proxy_chain::labels(state.preferences.effective_locale());
    let t = I18nStrings::for_locale(state.preferences.effective_locale());
    let preview = match state.preview_chain(&edit) {
        Ok(prepared) => prepared.route,
        Err(err) => {
            let _ = window.prompt(
                PromptLevel::Warning,
                labels.preview,
                Some(&err.to_string()),
                &[PromptButton::new("OK")],
                cx,
            );
            return;
        }
    };
    let detail = preview.as_ref().map_or_else(
        || format!("{} · {}", labels.remove, edit.landing),
        |route| proxy_chain::describe_route(route, &labels),
    );
    let answer = window.prompt(
        PromptLevel::Info,
        labels.preview,
        Some(&detail),
        &[
            PromptButton::cancel(t.cancel),
            PromptButton::new(labels.apply),
        ],
        cx,
    );
    let store = store.clone();
    cx.spawn(async move |cx| {
        if let Ok(1) = answer.await {
            let _ = cx.update(|cx| {
                store.update(cx, |store, cx| {
                    if let Err(err) = store.apply_chain(&edit, &preview, cx) {
                        store.last_error = Some(err.to_string());
                        cx.notify();
                    }
                })
            });
        }
    })
    .detach();
}
