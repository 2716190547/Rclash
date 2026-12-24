use super::*;
use gpui_component::{
    select::{SearchableVec, Select, SelectState},
    IndexPath, WindowExt,
};
use rclash_backend::{
    proxy_chain::{self, ChainEdit},
    OverridePipeline, ProfileStore,
};

fn blocked(state: &AppStore, socks: bool) -> Option<&'static str> {
    let zh = state.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
    let Some(profile) = state.chain_profile() else {
        return Some(if zh {
            "请先启用托管 Concord 和本地配置"
        } else {
            "Start a managed Concord profile first"
        });
    };
    if proxy_chain::validate_engine(state.preferences.core_engine).is_err() {
        return Some(if zh {
            "链式代理仅支持托管 Concord"
        } else {
            "Chains require managed Concord"
        });
    }
    if rclash_backend::override_pipeline::has_script_overrides(&state.profile_index, profile) {
        return Some(if zh {
            "无法静态预览链路，请先停用全局和当前配置中的 JS 覆写"
        } else {
            "Disable global and current profile JS overrides before previewing chains"
        });
    }
    if !socks {
        return Some(if zh {
            "落地节点仅支持静态 SOCKS5"
        } else {
            "Only static SOCKS5 destinations are supported"
        });
    }
    None
}

pub(super) fn manager(store: &Entity<AppStore>, theme: &ThemeColors, cx: &App) -> AnyElement {
    let locale = store.read(cx).preferences.effective_locale();
    let zh = locale == rclash_core::config::SupportedLocale::ZhCn;
    let title = if zh { "链式代理" } else { "Proxy chains" };
    let handle = store.clone();
    let style = theme.clone();
    toolbar_btn("proxy-chains", title, false, theme, move |_, window, cx| {
        open_manager(&handle, title, zh, &style, window, cx);
    })
    .into_any_element()
}

fn open_manager(
    handle: &Entity<AppStore>,
    title: &'static str,
    zh: bool,
    style: &ThemeColors,
    window: &mut Window,
    cx: &mut App,
) {
    let state = handle.read(cx);
    let labels = proxy_chain::labels(state.preferences.effective_locale());
    let Some(profile) = state
        .chain_profile()
        .filter(|_| blocked(state, true).is_none())
    else {
        let _ = window.prompt(
            PromptLevel::Info,
            title,
            blocked(state, true),
            &[PromptButton::new("OK")],
            cx,
        );
        return;
    };
    let pipeline = OverridePipeline::new(ProfileStore::new(state.paths.clone()));
    let empty = if zh {
        "没有可编辑的静态 SOCKS5 节点。订阅自带的前置出口请在源配置中修改。"
    } else {
        "No editable static SOCKS5 nodes. Edit source dialers in the original profile."
    };
    let names = match proxy_chain::landing_candidates(&pipeline, &state.profile_index) {
        Ok(names) if !names.is_empty() => names,
        Ok(_) => {
            let _ = window.prompt(
                PromptLevel::Info,
                title,
                Some(empty),
                &[PromptButton::new("OK")],
                cx,
            );
            return;
        }
        Err(error) => {
            let _ = window.prompt(
                PromptLevel::Warning,
                title,
                Some(&error.to_string()),
                &[PromptButton::new("OK")],
                cx,
            );
            return;
        }
    };
    let profile_id = profile.id.clone();
    let saved = profile.proxy_chains.clone();
    let target = handle.clone();
    let theme = style.clone();
    let help = if zh {
        "前置出口支持静态 SOCKS5 或静态 select 组。选择落地节点设置链路。"
    } else {
        "Choose a destination. Use a static SOCKS5 node or static select group upstream."
    };
    let placeholder = if zh {
        "选择落地节点"
    } else {
        "Choose destination"
    };
    let input =
        cx.new(|cx| SelectState::new(SearchableVec::new(names), None, window, cx).searchable(true));
    window.open_dialog(cx, move |dialog, _, _| {
        let selected = input.clone();
        let store = target.clone();
        let theme2 = theme.clone();
        let pid = profile_id.clone();
        let routes = saved.iter().map(|(landing, upstream)| {
            let remove = target.clone();
            let edit = ChainEdit {
                profile_id: profile_id.clone(),
                landing: landing.clone(),
                upstream: None,
            };
            let button = toolbar_btn(
                ("remove-saved-chain", gpui::hash(landing)),
                labels.remove,
                false,
                &theme,
                move |_, window, cx| {
                    window.close_dialog(cx);
                    confirm(&remove, edit.clone(), window, cx);
                },
            );
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(ui_rem(tk::GAP_COMPACT))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .child(format!("{upstream} → {landing}")),
                )
                .child(button)
        });
        let next = toolbar_btn(
            "choose-chain-landing",
            labels.edit,
            true,
            &theme,
            move |_, window, cx| {
                let Some(landing) = selected.read(cx).selected_value().cloned() else {
                    return;
                };
                window.close_dialog(cx);
                let edit = ChainEdit {
                    profile_id: pid.clone(),
                    landing,
                    upstream: None,
                };
                choose(&store, edit, &theme2, window, cx);
            },
        );
        dialog
            .title(title)
            .child(
                div()
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .text_color(theme.text_muted)
                    .child(help),
            )
            .child(Select::new(&input).placeholder(placeholder).w_full())
            .child(
                div()
                    .id("saved-proxy-chains")
                    .max_h(ui_rem(tk::SIDEBAR_W))
                    .overflow_y_scroll()
                    .children(routes),
            )
            .footer(next)
    });
}

pub(super) fn node_menu(
    tile: Stateful<Div>,
    store: &Entity<AppStore>,
    profile_id: &str,
    name: &str,
    removable: bool,
    socks: bool,
    theme: &ThemeColors,
) -> AnyElement {
    let store = store.clone();
    let profile_id = profile_id.to_owned();
    let name = name.to_owned();
    let theme = theme.clone();
    tile.context_menu(move |menu, _, cx| {
        let state = store.read(cx);
        let labels = proxy_chain::labels(state.preferences.effective_locale());
        let reason = blocked(state, socks);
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
                .disabled(reason.is_some())
                .on_click(move |_, window, cx| choose(&target, draft.clone(), &style, window, cx)),
        );
        if let Some(reason) = reason {
            menu = menu.label(reason);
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
                PopupMenuItem::new(labels.remove)
                    .disabled(reason.is_some())
                    .on_click(move |_, window, cx| {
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
    if let Some(reason) = blocked(state, true) {
        let _ = window.prompt(
            PromptLevel::Warning,
            labels.edit,
            Some(reason),
            &[PromptButton::new("OK")],
            cx,
        );
        return;
    }
    let zh = state.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
    let pipeline = OverridePipeline::new(ProfileStore::new(state.paths.clone()));
    let choices =
        match proxy_chain::upstream_candidates(&pipeline, &state.profile_index, &edit.landing) {
            Ok(names) if names.is_empty() => {
                let _ = window.prompt(
                    PromptLevel::Info,
                    labels.edit,
                    Some(if zh {
                        "没有可用的前置出口。请检查静态节点、策略组及循环引用。"
                    } else {
                        "No eligible upstream. Check static nodes, groups and cycles."
                    }),
                    &[PromptButton::new("OK")],
                    cx,
                );
                return;
            }
            Ok(names) => names,
            Err(err) => {
                let _ = window.prompt(
                    PromptLevel::Warning,
                    labels.edit,
                    Some(
                        &if zh && matches!(err, rclash_core::CoreError::Unsupported(_)) {
                            "请使用未设置源前置出口的静态 SOCKS5 节点".to_owned()
                        } else {
                            err.to_string()
                        },
                    ),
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
