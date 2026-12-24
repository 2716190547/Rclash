use gpui::prelude::*;
use gpui::*;
use gpui_component::diff::{Diff, DiffFile, DiffState};
use gpui_component::input::{Editor, EditorState, Input, InputState};
use rclash_core::config::SubscriptionProxyMode;
use rclash_core::formatting::format_bytes;
use rclash_core::i18n::I18nStrings;
use rclash_core::models::{
    CoreEndpoint, EndpointDiscoveryState, EndpointHealth, EndpointTransport, OverrideKind,
    ProfileKind, TlsMode,
};
use std::cell::Cell;

use crate::platform;
use crate::state::{AppStore, EditorTarget, ProfileSection, ProfilesTab, SubscriptionTask};
use crate::theme::ThemeColors;
use crate::tokens as tk;
use crate::views::components::{
    render_ios_toggle, render_loading_primary_button, render_loading_secondary_button,
    render_page_header, render_segment, render_segmented,
};
use crate::views::{motion, pill, svg_icon, ui_rem, with_tooltip};

pub struct ProfilesInputs {
    pub endpoint_name: Entity<InputState>,
    pub endpoint_url: Entity<InputState>,
    pub endpoint_secret: Entity<InputState>,
    pub unlock_secret: Entity<InputState>,
    pub sub_url: Entity<InputState>,
    pub sub_name: Entity<InputState>,
    pub sub_agent: Entity<InputState>,
    pub edit_agent: Entity<InputState>,
    pub yaml_editor: Entity<EditorState>,
    pub js_editor: Entity<EditorState>,
    pub diff_state: Entity<DiffState>,
    pub synced_edit_rev: Cell<u64>,
    pub synced_diff_rev: Cell<u64>,
}

impl ProfilesInputs {
    pub fn new(i18n: &'static I18nStrings, window: &mut Window, cx: &mut App) -> Self {
        let endpoint_name =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n.profiles_endpoint_name));
        let endpoint_url =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n.profiles_endpoint_url));
        let endpoint_secret =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n.profiles_endpoint_secret));
        let unlock_secret =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n.profiles_endpoint_secret));
        let sub_url =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n.profiles_sub_url_placeholder));
        let sub_name = cx
            .new(|cx| InputState::new(window, cx).placeholder(i18n.profiles_sub_name_placeholder));
        let yaml_editor = cx.new(|cx| EditorState::new(window, cx).language("yaml"));
        let js_editor = cx.new(|cx| EditorState::new(window, cx).language("javascript"));
        let diff_state = cx.new(|cx| DiffState::new(Vec::new(), cx));
        Self {
            endpoint_name,
            endpoint_url,
            endpoint_secret,
            unlock_secret,
            sub_url,
            sub_name,
            sub_agent: cx.new(|cx| InputState::new(window, cx).placeholder("User-Agent")),
            edit_agent: cx.new(|cx| InputState::new(window, cx).placeholder("User-Agent")),
            yaml_editor,
            js_editor,
            diff_state,
            synced_edit_rev: Cell::new(0),
            synced_diff_rev: Cell::new(0),
        }
    }

    pub fn sync_placeholders(&self, i18n: &'static I18nStrings, window: &mut Window, cx: &mut App) {
        for (input, text) in [
            (&self.endpoint_name, i18n.profiles_endpoint_name),
            (&self.endpoint_url, i18n.profiles_endpoint_url),
            (&self.endpoint_secret, i18n.profiles_endpoint_secret),
            (&self.unlock_secret, i18n.profiles_endpoint_secret),
            (&self.sub_url, i18n.profiles_sub_url_placeholder),
            (&self.sub_name, i18n.profiles_sub_name_placeholder),
        ] {
            input.update(cx, |input, cx| input.set_placeholder(text, window, cx));
        }
    }
}

pub(super) fn render_import_actions(
    entity: &Entity<AppStore>,
    show_picker: bool,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    cx: &App,
) -> Div {
    let store = entity.read(cx);
    let reduce_motion = store.preferences.reduce_motion;
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(ui_rem(tk::GAP_COMPACT));
    if store.importing_profiles {
        return row.child(
            render_loading_secondary_button(
                "profiles-import-busy",
                "icons/download.svg",
                i18n.profiles_importing,
                true,
                reduce_motion,
                theme,
                |_, _, _| {},
            )
            .cursor_default(),
        );
    }
    for (client, dir) in &store.import_sources {
        let handle = entity.clone();
        let source = dir.clone();
        let label = i18n.profiles_import_from.replace("{}", client);
        let id = format!("import-{client}");
        let import = move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
            handle.update(cx, |store, cx| store.import_profiles(source.clone(), cx));
        };
        let button = if store.profile_index.profiles.is_empty() {
            render_loading_primary_button(
                id,
                "icons/download.svg",
                label,
                false,
                reduce_motion,
                theme,
                import,
            )
        } else {
            render_loading_secondary_button(
                id,
                "icons/download.svg",
                label,
                false,
                reduce_motion,
                theme,
                import,
            )
        };
        row = row.child(with_tooltip(
            button,
            dir.display().to_string(),
            None,
            theme.tooltip_colors(),
        ));
    }
    if show_picker {
        let handle = entity.clone();
        row = row.child(action_btn(
            "profiles-import-folder",
            i18n.profiles_import_dir,
            false,
            theme,
            move |_, _, cx| handle.update(cx, |store, cx| store.choose_import_directory(cx)),
        ));
    }
    row.when(!store.can_import_profiles(), |row| row.opacity(0.5))
}

pub fn render_profiles(
    store_entity: &Entity<AppStore>,
    inputs: &ProfilesInputs,
    layout: super::PageLayout,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let store = store_entity.read(cx);
    let tab = store.profiles_tab;
    let reduce_motion = store.preferences.reduce_motion;
    let diff_rev = store.diff_revision;
    let edit_rev = store.editing_revision;
    if inputs.synced_edit_rev.replace(edit_rev) != edit_rev {
        let editor = if store.editing_language == "javascript" {
            &inputs.js_editor
        } else {
            &inputs.yaml_editor
        };
        let content = store.editing_content.clone();
        editor.update(cx, |ed, cx| ed.set_value(content, window, cx));
    }
    if inputs.synced_diff_rev.replace(diff_rev) != diff_rev {
        let files = store_entity
            .read(cx)
            .last_diff_preview
            .as_ref()
            .and_then(|d| DiffFile::parse(&d.unified_patch).ok())
            .unwrap_or_default();
        inputs
            .diff_state
            .update(cx, |ds, cx| ds.set_files(files, cx));
    }

    let tab_idx = match tab {
        ProfilesTab::Managed => 0,
        ProfilesTab::Endpoints => 1,
    };
    let tab_bar = render_segmented("seg-profiles-tab", Some(tab_idx), 2, reduce_motion, theme)
        .when(layout.narrow, |el| el.w_full())
        .children(
            [
                (ProfilesTab::Managed, i18n.profiles_tab_managed),
                (ProfilesTab::Endpoints, i18n.profiles_tab_endpoints),
            ]
            .into_iter()
            .map(|(t, label)| {
                let active = tab == t;
                let s_c = store_entity.clone();
                let segment = render_segment(
                    format!("profiles-tab-{}", t as usize),
                    label,
                    active,
                    theme,
                    move |_, _, cx| {
                        s_c.update(cx, |s, cx| s.set_profiles_tab(t, cx));
                    },
                );
                layout.fit_segment(segment, label, theme)
            }),
        );

    let store = store_entity.read(cx);
    let next_idx = store.profile_index.profiles.len() + 1;
    let zh = store.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
    let create = store_entity.clone();
    let new = store_entity.clone();
    let actions = div()
        .flex()
        .flex_wrap()
        .items_center()
        .when(layout.narrow, |el| el.w_full())
        .when(!layout.narrow, |el| el.justify_end())
        .gap(ui_rem(tk::GAP_COMPACT))
        .child(tab_bar)
        .when(tab == ProfilesTab::Managed, |row| {
            let start = store_entity.clone();
            row.child(action_btn(
                "profile-create-menu",
                if zh {
                    "+ 新建 / 导入"
                } else {
                    "+ New / Import"
                },
                store.profile_create_open,
                theme,
                move |_, _, cx| {
                    create.update(cx, |s, cx| {
                        s.profile_create_open = !s.profile_create_open;
                        cx.notify();
                    });
                },
            ))
            .when(
                !store.session.capabilities.is_managed && !store.profile_index.profiles.is_empty(),
                |row| {
                    row.child(action_btn(
                        "managed-tab-start-core-btn",
                        i18n.profiles_start_managed_now,
                        true,
                        theme,
                        move |_, _, cx| {
                            start.update(cx, |s, cx| s.start_managed_core(cx));
                        },
                    ))
                },
            )
        });
    let body = match tab {
        ProfilesTab::Managed => render_managed_tab(store_entity, inputs, layout, theme, i18n, cx),
        ProfilesTab::Endpoints => {
            render_endpoints_tab(store_entity, inputs, layout, theme, i18n, cx)
        }
    };

    div()
        .p(ui_rem(layout.pad))
        .flex()
        .flex_col()
        .gap(ui_rem(layout.section_gap))
        .w_full()
        .child(render_page_header(
            i18n.nav_profiles,
            Some(actions.into_any_element()),
            theme,
        ))
        .when(
            tab == ProfilesTab::Managed && store.profile_create_open,
            |page| {
                page.child(
                    layout
                        .card(theme)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(tk::GAP_COMPACT))
                        .child(action_btn(
                            "new-local-profile",
                            i18n.profiles_new_local,
                            false,
                            theme,
                            move |_, _, cx| {
                                new.update(cx, |s, cx| {
                                    s.profile_create_open = false;
                                    s.create_local_profile(format!("Profile {next_idx}"), cx)
                                });
                            },
                        ))
                        .child(render_import_actions(store_entity, true, theme, i18n, cx)),
                )
            },
        )
        .child(motion::animated(
            div().w_full().child(body).when(
                store.importing_profiles && tab == ProfilesTab::Managed,
                |el| {
                    el.relative()
                        .opacity(0.5)
                        .child(div().absolute().inset_0().block_mouse_except_scroll())
                },
            ),
            reduce_motion,
            format!("profiles-tab-body-{tab:?}"),
            150,
            |el, d| el.opacity(0.5 + 0.5 * d),
        ))
        .into_any_element()
}

fn render_managed_tab(
    store_entity: &Entity<AppStore>,
    inputs: &ProfilesInputs,
    layout: super::PageLayout,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    cx: &App,
) -> AnyElement {
    let store = store_entity.read(cx);
    let profiles = &store.profile_index.profiles;
    let active_profile_id = store
        .profile_index
        .active_profile_or_first()
        .map(|p| p.id.as_str());
    let selected_profile_id = store.selected_profile_id.as_deref();
    let selected_profile = selected_profile_id.and_then(|id| profiles.iter().find(|p| p.id == id));
    let editing_target = store.editing_target.clone();
    let editing_lang = store.editing_language;
    let show_diff = store.show_diff_preview;
    let outcome = store.last_pipeline_outcome.as_ref();
    let diff_preview = store.last_diff_preview.as_ref();
    let import_report = store.last_import_report.as_ref();
    let sub_proxy_mode = store.preferences.subscription_proxy_mode;
    let reduce_motion = store.preferences.reduce_motion;
    let subscription_task = store.subscription_task.as_ref();
    let adding = matches!(subscription_task, Some(SubscriptionTask::Add(_)));
    let zoom = store.preferences.clamped_zoom();
    let layout_w = layout.width;
    let split_workspace = layout_w >= tk::PROFILES_SPLIT_W;
    let list_width = (layout_w * 0.34).clamp(tk::PROFILE_LIST_MIN_W, tk::PROFILE_LIST_MAX_W);
    let mode_index = |sub_proxy_mode| match sub_proxy_mode {
        SubscriptionProxyMode::AutoFallback => 0,
        SubscriptionProxyMode::Direct => 1,
        SubscriptionProxyMode::ViaProxy => 2,
    };

    let modes = [
        (
            SubscriptionProxyMode::AutoFallback,
            i18n.profiles_sub_proxy_auto,
        ),
        (
            SubscriptionProxyMode::Direct,
            i18n.profiles_sub_proxy_direct,
        ),
        (SubscriptionProxyMode::ViaProxy, i18n.profiles_sub_proxy_via),
    ];
    let store_sub_add = store_entity.clone();
    let store_run = store_entity.clone();
    let store_diff_btn = store_entity.clone();
    let store_ext = store_entity.clone();
    let store_save = store_entity.clone();
    let sub_url_in = inputs.sub_url.clone();
    let sub_name_in = inputs.sub_name.clone();
    let sub_agent_in = inputs.sub_agent.clone();
    let zh = store.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
    let advanced = store_entity.clone();
    let active_editor = if editing_lang == "javascript" {
        inputs.js_editor.clone()
    } else {
        inputs.yaml_editor.clone()
    };
    let editor_for_save = active_editor.clone();

    div()
        .flex()
        .flex_col()
        .w_full()
        // Subscription Fetch Bar
        .child(
            layout
                .card(theme)
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(ui_rem(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(ui_rem(200.0))
                        .child(Input::new(&inputs.sub_url)),
                )
                .child(action_btn(
                    "subscription-advanced",
                    if zh { "高级设置" } else { "Advanced" },
                    store.subscription_advanced,
                    theme,
                    move |_, _, cx| {
                        advanced.update(cx, |s, cx| {
                            s.subscription_advanced = !s.subscription_advanced;
                            cx.notify();
                        });
                    },
                ))
                .child(
                    render_loading_primary_button(
                        "add-subscription-btn",
                        "icons/plus.svg",
                        i18n.profiles_sub_add,
                        adding,
                        reduce_motion,
                        theme,
                        move |_, _, cx| {
                            let url = sub_url_in.read(cx).value().to_string();
                            let name = sub_name_in.read(cx).value().to_string();
                            let ua = sub_agent_in.read(cx).value().to_string();
                            store_sub_add.update(cx, |s, cx| {
                                s.add_subscription(name, url, sub_proxy_mode, ua, cx);
                            });
                        },
                    )
                    .when(subscription_task.is_some() && !adding, |el| {
                        el.opacity(0.5).cursor_default()
                    }),
                )
                .when(store.subscription_advanced, |row| {
                    row.child(
                        div()
                            .w_full()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(ui_rem(tk::GAP_COMPACT))
                            .child(
                                div()
                                    .min_w(ui_rem(tk::SIDEBAR_MIN_EXPANDED_W))
                                    .flex_1()
                                    .child(Input::new(&inputs.sub_agent)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(ui_rem(130.0))
                                    .max_w(ui_rem(220.0))
                                    .child(Input::new(&inputs.sub_name)),
                            )
                            .child(
                                render_segmented(
                                    "seg-sub-proxy-mode",
                                    Some(mode_index(sub_proxy_mode)),
                                    3,
                                    reduce_motion,
                                    theme,
                                )
                                .children(modes.into_iter().map(
                                    |(mode_opt, lbl)| {
                                        let active = sub_proxy_mode == mode_opt;
                                        let s_c = store_entity.clone();
                                        let segment = render_segment(
                                            format!("sub-proxy-mode-{}", mode_opt as usize),
                                            lbl,
                                            active,
                                            theme,
                                            move |_, _, cx| {
                                                s_c.update(cx, |s, cx| {
                                                    s.preferences.subscription_proxy_mode =
                                                        mode_opt;
                                                    s.save_preferences();
                                                    cx.notify();
                                                });
                                            },
                                        );
                                        layout.fit_segment(segment, lbl, theme)
                                    },
                                )),
                            ),
                    )
                }),
        )
        // Import Report banner (collapsible)
        .child({
            let import_card = import_report.map(|rep| {
                layout
                    .card(theme)
                    .flex()
                    .flex_col()
                    .gap(ui_rem(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap(ui_rem(tk::GAP_COMPACT))
                            .child(
                                div()
                                    .text_size(ui_rem(tk::TEXT_LABEL))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child(i18n.profiles_import_report),
                            )
                            .child(pill(
                                theme.control_selection_bg(),
                                theme.accent,
                                format!(
                                    "{} {} · {} {} · {} GeoDB",
                                    rep.imported_profiles.len(),
                                    i18n.profiles_count_label,
                                    rep.imported_overrides.len(),
                                    i18n.profiles_overrides_label,
                                    rep.imported_geodb.len()
                                ),
                            )),
                    )
                    .children(rep.warnings.iter().map(|warning| {
                        div()
                            .text_size(ui_rem(tk::TEXT_SMALL))
                            .text_color(theme.health_reconnecting)
                            .child(rclash_core::buffers::redact_secrets(warning))
                    }))
                    .when(!rep.skipped_items.is_empty(), |el2| {
                        el2.child(
                            div()
                                .text_size(ui_rem(tk::TEXT_SMALL))
                                .text_color(theme.health_reconnecting)
                                .child(format!(
                                    "{} {}",
                                    i18n.profiles_import_skipped,
                                    rep.skipped_items
                                        .iter()
                                        .map(|s| s.feature.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                )),
                        )
                    })
                    .into_any_element()
            });
            motion::collapsible(
                "profiles-import-report-collapse",
                import_card.is_some(),
                layout.content_w,
                2.0 * layout.pad,
                reduce_motion,
                import_card,
            )
            .gap_top(tk::GAP_CARD)
        })
        // Responsive Workspace: Profiles & Overrides + Editor / Diff / Console
        .child({
            let profiles_list_card = layout
                .card(theme)
                .p(ui_rem(tk::GAP_COMPACT))
                .w_full()
                .flex()
                .flex_col()
                .gap(ui_rem(8.0))
                .when(profiles.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(ui_rem(tk::TEXT_BODY))
                            .text_color(theme.text_muted)
                            .child(i18n.profiles_no_profiles),
                    )
                })
                .children(profiles.iter().map(|prof| {
                    let is_active = active_profile_id == Some(prof.id.as_str());
                    let is_sel = selected_profile_id == Some(prof.id.as_str());
                    let pid_sel = prof.id.clone();
                    let pid_act = prof.id.clone();
                    let pid_ref = prof.id.clone();
                    let is_sub = matches!(prof.kind, ProfileKind::Subscription { .. });
                    let details = store
                        .profile_details
                        .as_ref()
                        .filter(|(id, _)| id == &prof.id);
                    let (mode, agent) = match &prof.kind {
                        ProfileKind::Subscription {
                            proxy_mode,
                            user_agent,
                            ..
                        } => (
                            proxy_mode.unwrap_or(sub_proxy_mode),
                            user_agent.clone().unwrap_or_default(),
                        ),
                        _ => (sub_proxy_mode, String::new()),
                    };
                    let details_id = prof.id.clone();
                    let toggle = store_entity.clone();
                    let input = inputs.edit_agent.clone();
                    let refreshing = matches!(subscription_task,
                        Some(SubscriptionTask::Refresh(id)) if id == &prof.id);
                    let s_sel = store_entity.clone();
                    let s_act = store_entity.clone();
                    let s_ref = store_entity.clone();
                    let s_delete = store_entity.clone();
                    let pid_delete = prof.id.clone();
                    let profile_action = |action: &'static str, enabled: bool| {
                        div()
                            .id((action, gpui::hash(&prof.id)))
                            .debug_selector(|| format!("{action}-{}", prof.id))
                            .h(ui_rem(tk::CONTROL_H))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(ui_rem(tk::RADIUS))
                            .when(enabled, |el| {
                                el.cursor_pointer()
                                    .focusable()
                                    .tab_stop(true)
                                    .focus_visible(|st| st.bg(theme.control_hover_bg()))
                                    .hover(|st| st.bg(theme.control_hover_bg()))
                            })
                    };
                    let blocked = store.profile_delete_blocker(is_active, i18n);
                    let delete_button = with_tooltip(
                        profile_action("delete-profile", blocked.is_none())
                            .w(ui_rem(tk::CONTROL_H))
                            .when(blocked.is_some(), |el| el.opacity(0.5).cursor_default())
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                if blocked.is_none() {
                                    s_delete.update(cx, |s, cx| {
                                        s.confirm_delete_profile(&pid_delete, window, cx);
                                    });
                                }
                            })
                            .child(svg_icon(
                                "icons/trash.svg",
                                tk::TEXT_LABEL,
                                theme.destructive_text(),
                            )),
                        format!("{} · {}", i18n.profiles_delete, prof.name),
                        blocked.map(str::to_owned),
                        theme.tooltip_colors(),
                    );

                    let refresh_button = || {
                        with_tooltip(
                            profile_action("refresh-sub", subscription_task.is_none())
                                .px(ui_rem(tk::GAP_COMPACT))
                                .bg(theme.surface)
                                .border_1()
                                .border_color(theme.hairline())
                                .text_size(ui_rem(tk::TEXT_BODY))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.selection_text())
                                .gap(ui_rem(tk::TITLE_GAP))
                                .when(subscription_task.is_some() && !refreshing, |el| {
                                    el.opacity(0.5)
                                })
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    s_ref.update(cx, |s, cx| {
                                        s.refresh_subscription(pid_ref.clone(), cx);
                                    });
                                })
                                .child(if refreshing {
                                    motion::spinning_icon(
                                        format!("sub-ref-spin-{}", gpui::hash(&prof.id)),
                                        "icons/loader-circle.svg",
                                        tk::TEXT_LABEL,
                                        theme.accent,
                                        reduce_motion,
                                    )
                                } else {
                                    svg_icon("icons/refresh-cw.svg", tk::TEXT_LABEL, theme.accent)
                                        .into_any_element()
                                })
                                .when(!split_workspace && !layout.narrow, |el| {
                                    el.child(i18n.profiles_sub_refresh)
                                }),
                            format!("{} · {}", i18n.profiles_sub_refresh, prof.name),
                            Some(i18n.profiles_sub_refresh_tip.to_string()),
                            theme.tooltip_colors(),
                        )
                    };

                    let quota_info = match &prof.kind {
                        ProfileKind::Subscription {
                            userinfo: Some(u), ..
                        } if u.total > 0 => {
                            let used = u.used_bytes();
                            let pct =
                                ((used as f64 / u.total as f64) * 100.0).clamp(0.0, 100.0) as f32;
                            Some((used, u.total, pct))
                        }
                        _ => None,
                    };

                    div()
                        .id(("profile-card", gpui::hash(&prof.id)))
                        .debug_selector(|| format!("profile-card-{}", prof.id))
                        .p(ui_rem(tk::GAP_COMPACT))
                        .rounded(ui_rem(tk::RADIUS))
                        .when(is_sel, |el| el.bg(theme.control_selection_bg()))
                        .when(!is_sel, |el| el.hover(|st| st.bg(theme.hover_bg())))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            s_sel.update(cx, |s, cx| {
                                s.select_profile(pid_sel.clone(), cx);
                            });
                        })
                        .flex()
                        .flex_col()
                        .gap(ui_rem(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(ui_rem(6.0))
                                .child(
                                    div()
                                        .text_size(ui_rem(tk::TEXT_LABEL))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text_primary)
                                        .truncate()
                                        .min_w_0()
                                        .flex_1()
                                        .child(prof.name.clone()),
                                )
                                .child(if is_active {
                                    pill(
                                        theme.accent.opacity(0.18),
                                        theme.accent,
                                        i18n.profiles_active_badge,
                                    )
                                    .into_any_element()
                                } else {
                                    div()
                                        .id(("activate-prof", gpui::hash(&pid_act)))
                                        .px(ui_rem(6.0))
                                        .py(ui_rem(2.0))
                                        .rounded(ui_rem(tk::RADIUS_INNER))
                                        .bg(theme.surface)
                                        .text_size(ui_rem(tk::TEXT_SMALL))
                                        .text_color(theme.text_muted)
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            s_act.update(cx, |s, cx| {
                                                s.set_active_profile(pid_act.clone(), cx);
                                            });
                                        })
                                        .child(i18n.profiles_activate)
                                        .into_any_element()
                                })
                                .when(is_sub, |el| el.child(refresh_button()))
                                .child(
                                    profile_action("profile-more", true)
                                        .w(ui_rem(tk::CONTROL_H))
                                        .text_color(theme.text_primary)
                                        .child("⋯")
                                        .on_click(move |_, window, cx| {
                                            cx.stop_propagation();
                                            let closing = toggle
                                                .read(cx)
                                                .profile_details
                                                .as_ref()
                                                .is_some_and(|(id, _)| id == &details_id);
                                            if !closing {
                                                input.update(cx, |u, cx| {
                                                    u.set_value(agent.clone(), window, cx)
                                                });
                                            }
                                            toggle.update(cx, |s, cx| {
                                                s.profile_details =
                                                    (!closing).then(|| (details_id.clone(), mode));
                                                cx.notify();
                                            });
                                        }),
                                ),
                        )
                        .when_some(details, |card, (_, draft)| {
                            let draft = *draft;
                            let target = store_entity.clone();
                            let id = prof.id.clone();
                            let input = inputs.edit_agent.clone();
                            card.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(ui_rem(tk::GAP_COMPACT))
                                    .when(is_sub, |panel| {
                                        panel
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .gap(ui_rem(tk::GAP_INLINE))
                                                    .children(modes.into_iter().map(
                                                        |(choice, label)| {
                                                            let handle = store_entity.clone();
                                                            let pid = prof.id.clone();
                                                            action_btn(
                                                                format!(
                                                                    "profile-mode-{}-{}",
                                                                    prof.id, choice as usize
                                                                ),
                                                                label,
                                                                draft == choice,
                                                                theme,
                                                                move |_, _, cx| {
                                                                    cx.stop_propagation();
                                                                    handle.update(cx, |s, cx| {
                                                                        s.profile_details = Some((
                                                                            pid.clone(),
                                                                            choice,
                                                                        ));
                                                                        cx.notify();
                                                                    });
                                                                },
                                                            )
                                                        },
                                                    )),
                                            )
                                            .child(Input::new(&inputs.edit_agent))
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .when(is_sub, |row| {
                                                row.child(action_btn(
                                                    ("save-sub-options", gpui::hash(&prof.id)),
                                                    i18n.profiles_save,
                                                    false,
                                                    theme,
                                                    move |_, _, cx| {
                                                        cx.stop_propagation();
                                                        let ua = input.read(cx).value().to_string();
                                                        target.update(cx, |s, cx| {
                                                            s.save_subscription_options(
                                                                &id, draft, &ua, cx,
                                                            )
                                                        });
                                                    },
                                                ))
                                            })
                                            .child(delete_button),
                                    )
                                    .id(("profile-details", gpui::hash(&prof.id)))
                                    .on_click(|_, _, cx| cx.stop_propagation()),
                            )
                        })
                        .when_some(
                            rclash_backend::profile_sync::schedule::labels(
                                prof,
                                store.preferences.effective_locale(),
                            ),
                            |element, labels| {
                                use rclash_backend::profile_sync::schedule::ScheduleChange;
                                let mut controls =
                                    div().flex().items_center().gap(ui_rem(tk::GAP_COMPACT));
                                for (key, label, change) in [
                                    ("auto-sub", labels.toggle, ScheduleChange::Toggle),
                                    ("period-sub", labels.cycle, ScheduleChange::Cycle),
                                ] {
                                    let target = prof.id.clone();
                                    let entity = store_entity.clone();
                                    controls = controls.child(
                                        profile_action(key, subscription_task.is_none())
                                            .px(ui_rem(tk::GAP_COMPACT))
                                            .text_size(ui_rem(tk::TEXT_SMALL))
                                            .text_color(theme.selection_text())
                                            .child(label)
                                            .on_click(move |_, _, cx| {
                                                cx.stop_propagation();
                                                entity.update(cx, |state, cx| {
                                                    state.change_subscription_schedule(
                                                        &target, change, cx,
                                                    )
                                                });
                                            }),
                                    );
                                }
                                element
                                    .when(details.is_some(), |el| el.child(controls))
                                    .child(
                                        div()
                                            .text_size(ui_rem(tk::TEXT_SMALL))
                                            .text_color(theme.text_muted)
                                            .child(labels.details),
                                    )
                            },
                        )
                        .when_some(quota_info, |el, (used, total, pct)| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(ui_rem(4.0))
                                    .child(
                                        div()
                                            .font_family(platform::DEFAULT_MONO_FONT)
                                            .text_size(ui_rem(tk::TEXT_SMALL))
                                            .text_color(theme.text_muted)
                                            .flex()
                                            .gap(ui_rem(tk::TITLE_GAP))
                                            .when(!split_workspace && layout_w >= 400., |el| {
                                                el.child(i18n.profiles_quota_used)
                                            })
                                            .child(format!(
                                                "{} / {}",
                                                format_bytes(used),
                                                format_bytes(total)
                                            )),
                                    )
                                    .child(
                                        div()
                                            .h(ui_rem(4.0))
                                            .w_full()
                                            .rounded_full()
                                            .bg(theme.surface)
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(relative(pct / 100.0))
                                                    .bg(theme.accent),
                                            ),
                                    ),
                            )
                        })
                }));

            let left_panel = div()
                .when(split_workspace, |panel| {
                    panel.w(ui_rem(list_width)).flex_shrink_0()
                })
                .when(!split_workspace, |panel| panel.w_full())
                .child(profiles_list_card);
            let section = store.profile_section;
            let tabs = div()
                .flex()
                .flex_wrap()
                .gap(ui_rem(tk::GAP_INLINE))
                .children(
                    [
                        (
                            ProfileSection::File,
                            if zh { "配置文件" } else { "Profile" },
                        ),
                        (
                            ProfileSection::LocalOverrides,
                            i18n.profiles_profile_overrides,
                        ),
                        (
                            ProfileSection::GlobalOverrides,
                            i18n.profiles_global_overrides,
                        ),
                    ]
                    .into_iter()
                    .map(|(target, title)| {
                        let entity = store_entity.clone();
                        action_btn(
                            ("profile-workspace", target as usize),
                            title,
                            section == target,
                            theme,
                            move |_, _, cx| {
                                entity.update(cx, |s, cx| {
                                    s.profile_section = target;
                                    cx.notify();
                                });
                            },
                        )
                    }),
                );
            let overrides = match section {
                ProfileSection::File => None,
                ProfileSection::GlobalOverrides => Some(render_override_group(
                    layout,
                    store_entity,
                    true,
                    i18n.profiles_global_overrides,
                    &store.profile_index.global_overrides,
                    &editing_target,
                    None,
                    reduce_motion,
                    theme,
                    i18n,
                )),
                ProfileSection::LocalOverrides => selected_profile.map(|prof| {
                    render_override_group(
                        layout,
                        store_entity,
                        false,
                        i18n.profiles_profile_overrides,
                        &prof.overrides,
                        &editing_target,
                        Some(prof.id.clone()),
                        reduce_motion,
                        theme,
                        i18n,
                    )
                }),
            };
            let editor_visible = editing_target.as_ref().is_some_and(|target| {
                target.section() == section
                    && match target {
                        EditorTarget::Profile(id)
                        | EditorTarget::ProfileOverride { profile_id: id, .. } => {
                            Some(id.as_str()) == selected_profile_id
                        }
                        EditorTarget::GlobalOverride(_) => true,
                    }
            });
            let right_w = if split_workspace {
                (layout.content_w - (2.0 * layout.pad + list_width + tk::GAP_CARD) * zoom)
                    .max(240.0)
            } else {
                (layout.content_w - 2.0 * layout.pad * zoom).max(240.0)
            };
            let diff_card = if show_diff {
                let trunc = diff_preview.as_ref().is_some_and(|d| d.truncated);
                Some(
                    layout
                        .card(theme)
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(ui_rem(6.0))
                        .when(trunc, |el2| {
                            el2.child(
                                div()
                                    .text_size(ui_rem(tk::TEXT_SMALL))
                                    .text_color(theme.health_reconnecting)
                                    .child(i18n.profiles_diff_truncated),
                            )
                        })
                        .child(div().h(ui_rem(260.0)).child(Diff::new(&inputs.diff_state)))
                        .into_any_element(),
                )
            } else {
                None
            };
            let outcome_card = outcome.map(|out| {
                layout
                    .card(theme)
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(ui_rem(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(ui_rem(tk::TEXT_BODY))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_muted)
                                    .child(i18n.profiles_console_output),
                            )
                            .when(out.rolled_back_to_last_good, |el2| {
                                el2.child(pill(
                                    theme.health_error.opacity(0.15),
                                    theme.health_error,
                                    i18n.profiles_rollback_notice,
                                ))
                            }),
                    )
                    .when_some(out.error.clone(), |el2, err| {
                        el2.child(
                            div()
                                .font_family(platform::DEFAULT_MONO_FONT)
                                .text_size(ui_rem(tk::TEXT_SMALL))
                                .text_color(theme.health_error)
                                .child(err),
                        )
                    })
                    .children(out.console_logs.iter().cloned().map(|line| {
                        div()
                            .font_family(platform::DEFAULT_MONO_FONT)
                            .text_size(ui_rem(tk::TEXT_SMALL))
                            .text_color(theme.text_primary)
                            .child(line)
                    }))
                    .into_any_element()
            });

            let lang_badge = if editing_lang == "javascript" {
                "JS"
            } else {
                "YAML"
            };
            let editor_card = layout
                .card(theme)
                .w_full()
                .min_h(ui_rem(340.0))
                .when(split_workspace, |el| el.flex_grow(1.0).max_h(ui_rem(640.0)))
                .when(!split_workspace, |el| el.h(ui_rem(340.0)))
                .p(ui_rem(0.0))
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .px(ui_rem(12.0))
                        .py(ui_rem(8.0))
                        .border_b_1()
                        .border_color(theme.hairline())
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(ui_rem(8.0))
                        .child(pill(theme.control_bg(), theme.text_muted, lang_badge))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(ui_rem(6.0))
                                .child(action_btn(
                                    "save-editor-btn",
                                    i18n.profiles_save,
                                    false,
                                    theme,
                                    move |_, _, cx| {
                                        let txt = editor_for_save.read(cx).value().to_string();
                                        store_save.update(cx, |s, cx| {
                                            s.save_editing_content(txt, cx);
                                        });
                                    },
                                ))
                                .child(with_tooltip(
                                    action_btn(
                                        "run-pipeline-btn",
                                        i18n.profiles_run_pipeline,
                                        true,
                                        theme,
                                        move |_, _, cx| {
                                            store_run
                                                .update(cx, |s, cx| s.run_override_pipeline(cx));
                                        },
                                    ),
                                    i18n.profiles_run_pipeline_tip,
                                    None,
                                    theme.tooltip_colors(),
                                ))
                                .child(with_tooltip(
                                    action_btn(
                                        "toggle-diff-btn",
                                        if show_diff {
                                            i18n.profiles_hide_diff
                                        } else {
                                            i18n.profiles_preview_diff
                                        },
                                        false,
                                        theme,
                                        move |_, _, cx| {
                                            store_diff_btn
                                                .update(cx, |s, cx| s.toggle_diff_preview(cx));
                                        },
                                    ),
                                    i18n.profiles_preview_diff_tip,
                                    None,
                                    theme.tooltip_colors(),
                                ))
                                .child(with_tooltip(
                                    action_btn(
                                        "open-external-editor-btn",
                                        i18n.profiles_open_external,
                                        false,
                                        theme,
                                        move |_, _, cx| {
                                            store_ext.read(cx).open_editing_in_external_editor();
                                        },
                                    ),
                                    i18n.profiles_open_external_tip,
                                    None,
                                    theme.tooltip_colors(),
                                )),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(Editor::new(&active_editor).h(relative(1.0)).bordered(false)),
                );

            let right_panel = div()
                .when(split_workspace, |el| el.flex_1().min_w_0())
                .when(!split_workspace, |el| el.w_full())
                .flex()
                .flex_col()
                .child(tabs)
                .when_some(overrides, |panel, group| {
                    panel.child(group.mt(ui_rem(tk::GAP_COMPACT)))
                })
                .when(editor_visible, |panel| {
                    panel.child(editor_card.mt(ui_rem(tk::GAP_COMPACT)))
                })
                .when(
                    !editor_visible && section != ProfileSection::GlobalOverrides,
                    |panel| {
                        panel.child(
                            layout
                                .card(theme)
                                .mt(ui_rem(tk::GAP_COMPACT))
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(ui_rem(tk::GAP_COMPACT))
                                .text_size(ui_rem(tk::TEXT_BODY))
                                .text_color(theme.text_muted)
                                .child(match (selected_profile, section) {
                                    (Some(p), ProfileSection::File) => p.name.clone(),
                                    (Some(_), _) => if zh {
                                        "选择或添加一条覆写以开始编辑"
                                    } else {
                                        "Choose or add an override to edit"
                                    }
                                    .to_string(),
                                    _ => i18n.profiles_no_profiles.to_string(),
                                })
                                .when(section == ProfileSection::File, |row| {
                                    row.when_some(selected_profile, |row, p| {
                                        let id = p.id.clone();
                                        let entity = store_entity.clone();
                                        row.child(action_btn(
                                            "profile-open-file",
                                            if zh { "打开编辑器" } else { "Open editor" },
                                            false,
                                            theme,
                                            move |_, _, cx| {
                                                entity.update(cx, |s, cx| {
                                                    s.select_profile(id.clone(), cx)
                                                });
                                            },
                                        ))
                                    })
                                }),
                        )
                    },
                )
                .child(
                    motion::collapsible(
                        "profiles-diff-collapse",
                        editor_visible && diff_card.is_some(),
                        right_w,
                        0.0,
                        reduce_motion,
                        diff_card,
                    )
                    .gap_top(tk::GAP_CARD),
                )
                .child(
                    motion::collapsible(
                        "profiles-outcome-collapse",
                        editor_visible && outcome_card.is_some(),
                        right_w,
                        0.0,
                        reduce_motion,
                        outcome_card,
                    )
                    .gap_top(tk::GAP_CARD),
                );

            div()
                .w_full()
                .mt(ui_rem(tk::GAP_CARD))
                .flex()
                .gap(ui_rem(tk::GAP_CARD))
                .when(!split_workspace, |el| el.flex_col())
                .child(left_panel)
                .child(right_panel)
        })
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_override_group(
    layout: super::PageLayout,
    store_entity: &Entity<AppStore>,
    global: bool,
    title: &'static str,
    overrides: &[rclash_core::models::Override],
    editing_target: &Option<EditorTarget>,
    profile_id: Option<String>,
    reduce_motion: bool,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
) -> Div {
    let s_yaml = store_entity.clone();
    let s_js = store_entity.clone();
    let next_n = overrides.len() + 1;
    let prefix = if global { "global" } else { "prof" };

    layout
        .card(theme)
        .w_full()
        .flex()
        .flex_col()
        .gap(ui_rem(8.0))
        .child(
            div()
                .text_size(ui_rem(tk::TEXT_BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_muted)
                .child(title),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(ui_rem(6.0))
                .child(action_btn(
                    SharedString::from(format!("add-yaml-{prefix}")),
                    i18n.profiles_add_yaml_merge,
                    false,
                    theme,
                    move |_, _, cx| {
                        s_yaml.update(cx, |s, cx| {
                            s.add_override(
                                global,
                                format!("Merge {next_n}"),
                                OverrideKind::YamlMerge,
                                cx,
                            );
                        });
                    },
                ))
                .child(action_btn(
                    SharedString::from(format!("add-js-{prefix}")),
                    i18n.profiles_add_js_script,
                    false,
                    theme,
                    move |_, _, cx| {
                        s_js.update(cx, |s, cx| {
                            s.add_override(
                                global,
                                format!("Script {next_n}"),
                                OverrideKind::JsScript,
                                cx,
                            );
                        });
                    },
                )),
        )
        .children(overrides.iter().map(|ov| {
            let oid = ov.id.clone();
            let oid_tog = ov.id.clone();
            let target = if global {
                EditorTarget::GlobalOverride(oid.clone())
            } else {
                EditorTarget::ProfileOverride {
                    profile_id: profile_id.clone().unwrap_or_default(),
                    override_id: oid.clone(),
                }
            };
            let selected = editing_target.as_ref() == Some(&target);
            let s_open = store_entity.clone();
            let s_tog = store_entity.clone();
            let s_del = store_entity.clone();
            let delete_profile_id = profile_id.clone();
            let badge = match ov.kind {
                OverrideKind::YamlMerge => "YAML",
                OverrideKind::JsScript => "JS",
            };

            div()
                .id(("ov-row", gpui::hash(&ov.file_name)))
                .p(ui_rem(tk::TITLE_GAP))
                .rounded(ui_rem(tk::RADIUS_INNER))
                .bg(if selected {
                    theme.control_selection_bg()
                } else {
                    theme.control_bg()
                })
                .flex()
                .items_center()
                .gap(ui_rem(tk::TITLE_GAP))
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    s_open.update(cx, |s, cx| {
                        s.open_editor_target(target.clone(), cx);
                    });
                })
                .child(pill(theme.surface, theme.text_muted, badge).flex_shrink_0())
                .child(with_tooltip(
                    div()
                        .id(("ov-name", gpui::hash(&ov.file_name)))
                        .flex_1()
                        .min_w_0()
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .text_color(theme.text_primary)
                        .truncate()
                        .child(ov.name.clone()),
                    ov.name.clone(),
                    None,
                    theme.tooltip_colors(),
                ))
                .child(
                    render_ios_toggle(
                        format!("tog-ov-{}", gpui::hash(&ov.file_name)),
                        ov.enabled,
                        false,
                        reduce_motion,
                        theme,
                        move |_, _, cx| {
                            cx.stop_propagation();
                            s_tog.update(cx, |s, cx| {
                                s.toggle_override(global, &oid_tog, cx);
                            });
                        },
                    )
                    .flex_shrink_0(),
                )
                .child(
                    action_btn(
                        SharedString::from(format!("del-ov-{}", gpui::hash(&ov.file_name))),
                        i18n.profiles_delete,
                        false,
                        theme,
                        move |_, window, cx| {
                            cx.stop_propagation();
                            s_del.update(cx, |s, cx| {
                                s.confirm_delete_override(
                                    global,
                                    delete_profile_id.as_deref(),
                                    &oid,
                                    window,
                                    cx,
                                );
                            });
                        },
                    )
                    .h(ui_rem(28.0))
                    .px(ui_rem(8.0))
                    .text_size(ui_rem(11.0))
                    .flex_shrink_0(),
                )
        }))
}

fn action_btn(
    id: impl Into<ElementId>,
    label: &'static str,
    primary: bool,
    theme: &ThemeColors,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(ui_rem(tk::CONTROL_H))
        .px(ui_rem(tk::CONTROL_PX))
        .rounded(ui_rem(tk::RADIUS))
        .bg(if primary {
            theme.accent
        } else {
            theme.control_bg()
        })
        .when(primary, |el| el.hover(|s| s.opacity(0.90)))
        .when(!primary, |el| el.hover(|s| s.bg(theme.control_hover_bg())))
        .text_size(ui_rem(tk::TEXT_BODY))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if primary {
            theme.on_accent_text()
        } else {
            theme.text_primary
        })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .active(|s| s.opacity(0.84))
        .on_click(on_click)
        .child(label)
}

fn render_endpoints_tab(
    store_entity: &Entity<AppStore>,
    inputs: &ProfilesInputs,
    layout: super::PageLayout,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    cx: &App,
) -> AnyElement {
    let store = store_entity.read(cx);
    let reduce_motion = store.preferences.reduce_motion;
    let active_id = store.session.active_endpoint.as_ref().map(|e| e.id.clone());
    let layout_w = layout.width;

    let mut all_endpoints: Vec<(CoreEndpoint, &'static str)> = store
        .discovered_endpoints
        .iter()
        .map(|d| {
            let badge = match &d.state {
                EndpointDiscoveryState::Ready { .. } => i18n.status_connected,
                EndpointDiscoveryState::RequiresSecret => i18n.status_requires_secret,
                EndpointDiscoveryState::Unreachable { .. } => i18n.status_disconnected,
            };
            (d.endpoint.clone(), badge)
        })
        .collect();

    for ep in &store.preferences.endpoints {
        if !all_endpoints.iter().any(|(e, _)| e.id == ep.id) {
            all_endpoints.push((ep.clone(), i18n.status_disconnected));
        }
    }

    let store_rescan = store_entity.clone();
    let store_unlock = store_entity.clone();
    let unlock_input = inputs.unlock_secret.clone();

    let name_in = inputs.endpoint_name.clone();
    let url_in = inputs.endpoint_url.clone();
    let sec_in = inputs.endpoint_secret.clone();
    let store_add = store_entity.clone();

    let secret_prompt_card = if store.session.health == EndpointHealth::RequiresSecret {
        let active_ep = store.session.active_endpoint.clone();
        Some(
            layout
                .card(theme)
                .flex()
                .flex_col()
                .gap(ui_rem(10.0))
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_LABEL))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.health_reconnecting)
                        .child(i18n.profiles_secret_required_hint),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(ui_rem(180.0))
                                .max_w(ui_rem(280.0))
                                .child(Input::new(&unlock_input)),
                        )
                        .child(action_btn(
                            "unlock-endpoint-btn",
                            i18n.profiles_submit_secret,
                            true,
                            theme,
                            move |_, _, cx| {
                                if let Some(mut ep) = active_ep.clone() {
                                    let sec = unlock_input.read(cx).value().to_string();
                                    ep.secret = if sec.is_empty() { None } else { Some(sec) };
                                    store_unlock.update(cx, |s, cx| {
                                        s.connect_endpoint(ep, cx);
                                    });
                                }
                            },
                        )),
                )
                .into_any_element(),
        )
    } else {
        None
    };

    div()
        .flex()
        .flex_col()
        .gap(ui_rem(layout.section_gap))
        .w_full()
        // 401 Requires Secret prompt (collapsible)
        .child(motion::collapsible(
            "profiles-secret-prompt-collapse",
            secret_prompt_card.is_some(),
            layout.content_w,
            2.0 * layout.pad,
            reduce_motion,
            secret_prompt_card,
        ))
        // Endpoints list
        .child(
            div()
                .flex()
                .flex_col()
                .gap(ui_rem(tk::TITLE_GAP))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(ui_rem(tk::TEXT_BODY))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_muted)
                                .child(i18n.profiles_endpoints_title),
                        )
                        .child(action_btn(
                            "rescan-endpoints",
                            i18n.profiles_rescan,
                            false,
                            theme,
                            move |_, _, cx| {
                                store_rescan.update(cx, |s, cx| s.discover_and_connect(cx));
                            },
                        )),
                )
                .child({
                    let ep_count = all_endpoints.len();
                    layout
                        .card(theme)
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(ui_rem(6.0))
                        .children(
                            all_endpoints
                                .into_iter()
                                .enumerate()
                                .map(|(i, (ep, badge))| {
                                    let is_active = active_id.as_deref() == Some(ep.id.as_str());
                                    let ep_c = ep.clone();
                                    let ep_id_rm = ep.id.clone();
                                    let is_custom = !ep.is_auto_discovered;
                                    let s_c = store_entity.clone();
                                    let s_rm = store_entity.clone();
                                    let addr_label = match &ep.transport {
                                        EndpointTransport::Http { base_url, .. } => {
                                            base_url.clone()
                                        }
                                        EndpointTransport::UnixSocket { path } => {
                                            path.display().to_string()
                                        }
                                        EndpointTransport::NamedPipe { path } => path.clone(),
                                    };
                                    div()
                                        .py(ui_rem(8.0))
                                        .when(i + 1 < ep_count, |el| {
                                            el.border_b_1().border_color(theme.hairline())
                                        })
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_between()
                                        .gap(ui_rem(8.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(ui_rem(180.0))
                                                .flex()
                                                .flex_col()
                                                .gap(ui_rem(2.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_wrap()
                                                        .items_center()
                                                        .gap(ui_rem(8.0))
                                                        .child(
                                                            div()
                                                                .text_size(ui_rem(tk::TEXT_LABEL))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(theme.text_primary)
                                                                .child(ep.short_label()),
                                                        )
                                                        .child(pill(
                                                            theme.control_bg(),
                                                            theme.text_muted,
                                                            ep.transport.transport_badge(),
                                                        ))
                                                        .child(pill(
                                                            if is_active {
                                                                theme.control_selection_bg()
                                                            } else {
                                                                theme.control_bg()
                                                            },
                                                            if is_active {
                                                                theme.accent
                                                            } else {
                                                                theme.text_muted
                                                            },
                                                            badge,
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(ui_rem(tk::TEXT_SMALL))
                                                        .text_color(theme.text_muted)
                                                        .truncate()
                                                        .child(addr_label),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(ui_rem(6.0))
                                                .when(is_custom, |el| {
                                                    el.child(action_btn(
                                                        ("remove-ep", gpui::hash(&ep_id_rm)),
                                                        i18n.profiles_remove,
                                                        false,
                                                        theme,
                                                        move |_, _, cx| {
                                                            s_rm.update(cx, |s, cx| {
                                                                s.remove_custom_endpoint(
                                                                    &ep_id_rm, cx,
                                                                );
                                                            });
                                                        },
                                                    ))
                                                })
                                                .child(
                                                    div()
                                                        .id(("connect-ep", gpui::hash(&ep.id)))
                                                        .h(ui_rem(tk::CONTROL_H))
                                                        .px(ui_rem(tk::CONTROL_PX))
                                                        .rounded(ui_rem(tk::RADIUS))
                                                        .bg(if is_active {
                                                            theme.control_selection_bg()
                                                        } else {
                                                            theme.control_bg()
                                                        })
                                                        .hover(|s| s.bg(theme.control_hover_bg()))
                                                        .text_size(ui_rem(tk::TEXT_BODY))
                                                        .text_color(if is_active {
                                                            theme.accent
                                                        } else {
                                                            theme.text_primary
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .cursor_pointer()
                                                        .on_click(move |_, _, cx| {
                                                            s_c.update(cx, |s, cx| {
                                                                s.connect_endpoint(
                                                                    ep_c.clone(),
                                                                    cx,
                                                                );
                                                            });
                                                        })
                                                        .child(i18n.profiles_connect),
                                                ),
                                        )
                                }),
                        )
                }),
        )
        // Add custom HTTP/HTTPS endpoint
        .child(
            div()
                .flex()
                .flex_col()
                .gap(ui_rem(tk::TITLE_GAP))
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child(i18n.profiles_add_endpoint),
                )
                .child(
                    layout
                        .card(theme)
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(ui_rem(140.0))
                                .max_w(ui_rem(200.0))
                                .child(Input::new(&inputs.endpoint_name)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(ui_rem(200.0))
                                .child(Input::new(&inputs.endpoint_url)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(ui_rem(140.0))
                                .max_w(ui_rem(200.0))
                                .child(Input::new(&inputs.endpoint_secret)),
                        )
                        .child(action_btn(
                            "add-endpoint-btn",
                            i18n.profiles_connect,
                            true,
                            theme,
                            move |_, _, cx| {
                                let url = url_in.read(cx).value().trim().to_string();
                                if url.is_empty() {
                                    return;
                                }
                                let name = name_in.read(cx).value().trim().to_string();
                                let sec = sec_in.read(cx).value().trim().to_string();
                                let ep = CoreEndpoint {
                                    id: format!("custom-{}", gpui::hash(&url)),
                                    name: if name.is_empty() { url.clone() } else { name },
                                    transport: EndpointTransport::Http {
                                        base_url: url,
                                        tls_mode: TlsMode::SystemRoots,
                                    },
                                    secret: if sec.is_empty() { None } else { Some(sec) },
                                    is_auto_discovered: false,
                                    is_verge_managed: false,
                                    allow_runtime_config_patch: Some(true),
                                };
                                store_add.update(cx, |s, cx| {
                                    s.add_or_update_custom_endpoint(ep, cx);
                                });
                            },
                        )),
                ),
        )
        // Read-only Runtime Config summary
        .child(
            div()
                .flex()
                .flex_col()
                .gap(ui_rem(tk::TITLE_GAP))
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child(i18n.profiles_runtime_config),
                )
                .child(
                    layout
                        .card(theme)
                        .w_full()
                        .grid()
                        .grid_cols(if layout_w >= 640.0 { 4 } else { 2 })
                        .gap(ui_rem(10.0))
                        .child(config_stat(
                            theme,
                            i18n.profiles_mixed_port,
                            store.core_config.mixed_port.to_string(),
                        ))
                        .child(config_stat(
                            theme,
                            i18n.profiles_allow_lan,
                            store.core_config.allow_lan.to_string(),
                        ))
                        .child(config_stat(
                            theme,
                            i18n.profiles_ipv6,
                            store.core_config.ipv6.to_string(),
                        ))
                        .child(config_stat(
                            theme,
                            i18n.profiles_log_level,
                            store.core_config.log_level.as_mihomo_str().to_string(),
                        )),
                ),
        )
        .into_any_element()
}

fn config_stat(theme: &ThemeColors, label: &'static str, val: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(ui_rem(2.0))
        .child(
            div()
                .text_size(ui_rem(tk::TEXT_SMALL))
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(
            div()
                .text_size(ui_rem(tk::TEXT_LABEL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_primary)
                .child(val),
        )
}
