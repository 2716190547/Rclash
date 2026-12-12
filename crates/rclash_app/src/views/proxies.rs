use gpui::prelude::*;
use gpui::*;
use gpui_component::input::{Input, InputState};
use rclash_core::config::{ProxySortMode, ProxyViewMode};
use rclash_core::i18n::I18nStrings;

use crate::state::AppStore;
use crate::theme::ThemeColors;
use crate::tokens as tk;
use crate::views::components::{
    proxy_group_grip, render_delay_value, render_empty_state, render_loading_primary_button,
    render_loading_secondary_button, render_node_label, render_page_header, render_segment,
    render_segmented, render_selection_bar, reorderable_proxy_group,
};
use crate::views::slide_thumb::{SlideThumb, SlotLayout};
use crate::views::{card, motion, pill, ui_rem, with_tooltip, TooltipView};

pub fn render_proxies(
    store_entity: &Entity<AppStore>,
    search_input: &Entity<InputState>,
    content_width: f32,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    cx: &App,
) -> AnyElement {
    let store = store_entity.read(cx);
    let groups = store.ordered_proxy_groups();

    let reduce_motion = store.preferences.reduce_motion;
    if groups.is_empty() {
        return div()
            .p(ui_rem(tk::CONTENT_PAD))
            .flex()
            .flex_col()
            .gap(ui_rem(tk::SECTION_GAP))
            .w_full()
            .child(render_page_header(i18n.nav_proxies, None, theme))
            .child(card(theme).child(render_empty_state(
                "icons/globe.svg",
                i18n.proxies_empty,
                theme,
            )))
            .into_any_element();
    }

    let selected_group_name = store
        .selected_proxy_group
        .clone()
        .filter(|name| groups.iter().any(|g| &g.name == name))
        .unwrap_or_else(|| groups[0].name.clone());

    let active_group = groups
        .iter()
        .find(|g| g.name == selected_group_name)
        .copied()
        .unwrap_or(groups[0]);

    let query = search_input.read(cx).value().to_string().to_ascii_lowercase();
    let hide_unavailable = store.preferences.hide_unavailable_proxies;
    let sort_mode = store.preferences.proxy_sort_mode;
    let view_mode = store.preferences.proxy_view_mode;
    let is_testing = store.testing_groups.contains(&active_group.name);
    let tooltip_colors = theme.tooltip_colors();
    let single_test_tip = i18n.proxies_test_single_tip.to_string();
    let group_test_tip = i18n.proxies_test_active_node_tip.to_string();
    let delay_cfg_sub = format!(
        "{} · {}ms",
        store.preferences.delay_test_url, store.preferences.delay_test_timeout_ms
    );

    let mut candidate_nodes: Vec<(String, String, Option<u32>, bool, bool)> = active_group
        .all
        .iter()
        .filter_map(|name| {
            let node = store.proxies.nodes.get(name);
            let node_type = node
                .map(|n| n.node_type.clone())
                .unwrap_or_else(|| "Proxy".into());
            let delay = store.proxies.resolve_node_delay(name);
            let alive = node.map(|n| n.alive).unwrap_or(true);
            let udp = node.map(|n| n.udp).unwrap_or(false);
            if !query.is_empty() && !name.to_ascii_lowercase().contains(&query) {
                return None;
            }
            if hide_unavailable && delay.is_none() && !alive {
                return None;
            }
            Some((name.clone(), node_type, delay, name == &active_group.now, udp))
        })
        .collect();

    match sort_mode {
        ProxySortMode::Default => {}
        ProxySortMode::DelayAsc => {
            candidate_nodes.sort_by_key(|(_, _, d, _, _)| d.unwrap_or(u32::MAX));
        }
        ProxySortMode::NameAsc => {
            candidate_nodes.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        }
    }

    let active_group_idx = groups
        .iter()
        .position(|g| g.name == active_group.name)
        .unwrap_or(0);
    let layout_w = content_width / store.preferences.clamped_zoom();
    let is_split = layout_w >= tk::PROXIES_SPLIT_BREAKPOINT;
    let can_reorder = groups.iter().filter(|group| group.name != "GLOBAL").count() > 1;

    let providers_card: Option<AnyElement> = if !store.proxy_providers.is_empty() {
        let providers = store.proxy_providers.clone();
        let refreshing_provs = store.refreshing_proxy_providers.clone();
        let store_prov = store_entity.clone();
        let prov_count = providers.len();
        Some(
            card(theme)
                .flex()
                .flex_col()
                .gap(ui_rem(8.0))
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child(i18n.proxies_providers),
                )
                .children(providers.into_iter().enumerate().map(|(i, prov)| {
                    let p_name = prov.name.clone();
                    let p_hash = gpui::hash(&p_name);
                    let is_ref = refreshing_provs.contains(&p_name);
                    let s_c = store_prov.clone();
                    div()
                        .py(ui_rem(6.0))
                        .when(i + 1 < prov_count, |el| {
                            el.border_b_1().border_color(theme.hairline())
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(ui_rem(8.0))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(ui_rem(3.0))
                                .child(render_node_label(
                                    &prov.name,
                                    tk::TEXT_LABEL,
                                    FontWeight::MEDIUM,
                                    theme.text_primary,
                                    theme.text_muted,
                                ))
                                .child(
                                    div()
                                        .text_size(ui_rem(tk::TEXT_SMALL))
                                        .text_color(theme.text_muted)
                                        .truncate()
                                        .child(format!(
                                            "{} · {} nodes",
                                            prov.vehicle_type,
                                            prov.proxies.len()
                                        )),
                                ),
                        )
                        .child(with_tooltip(
                            render_loading_secondary_button(
                                format!("prov-refresh-{p_hash}"),
                                "icons/refresh-cw.svg",
                                if is_ref {
                                    i18n.proxies_refreshing
                                } else {
                                    i18n.proxies_refresh
                                },
                                is_ref,
                                reduce_motion,
                                theme,
                                move |_, _, cx| {
                                    s_c.update(cx, |s, cx| {
                                        s.refresh_proxy_provider(p_name.clone(), cx);
                                    });
                                },
                            ),
                            i18n.proxies_provider_refresh_tip,
                            None,
                            tooltip_colors,
                        ))
                }))
                .into_any_element(),
        )
    } else {
        None
    };

    let group_list_panel = if is_split {
        div()
            .id("proxies-left-col")
            .w(ui_rem(tk::PROXIES_GROUP_COL_W))
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(ui_rem(12.0))
            .child(
                card(theme)
                    .w_full()
                    .p(ui_rem(6.0))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(ui_rem(4.0))
                            .child(
                                SlideThumb::new(
                                    "proxies-group-thumb",
                                    active_group_idx,
                                    SlotLayout::Column { height: 52.0 },
                                    div()
                                        .size_full()
                                        .rounded(ui_rem(tk::RADIUS))
                                        .bg(theme.control_selection_bg()),
                                )
                                .inset(0.0)
                                .gap(4.0)
                                .reduce_motion(reduce_motion),
                            )
                            .children(groups.iter().map(|group| {
                                let selected = group.name == active_group.name;
                                let g_name = group.name.clone();
                                let g_test = group.name.clone();
                                let g_hash = gpui::hash(&g_name);
                                let s_c = store_entity.clone();
                                let s_grp_test = store_entity.clone();
                                let chain = store.proxies.resolve_group_chain(&g_name);
                                let group_now_label = if chain.len() > 2 {
                                    format!(
                                        "{} › {}",
                                        chain[1],
                                        chain.last().map(String::as_str).unwrap_or("")
                                    )
                                } else {
                                    group.now.clone()
                                };
                                let group_delay =
                                    store.proxies.resolve_node_delay(&g_name).or(group.delay);
                                let group_testing = store.is_group_delay_testing(&g_name);
                                let group_gen = store.group_delay_generation(&g_name);
                                let testable = AppStore::is_proxy_delay_testable(&group.now);
                                let grp_tip_sub = if can_reorder && group.name != "GLOBAL" {
                                    format!(
                                        "{} · {} · {}",
                                        group.group_type,
                                        group_now_label,
                                        i18n.proxies_group_drag_tip
                                    )
                                } else {
                                    format!("{} · {}", group.group_type, group_now_label)
                                };
                                let g_tip = group_test_tip.clone();
                                with_tooltip(
                                    div()
                                        .id(("proxy-group", g_hash))
                                        .w_full()
                                        .h(ui_rem(52.0))
                                        .px(ui_rem(10.0))
                                        .py(ui_rem(8.0))
                                        .rounded(ui_rem(tk::RADIUS))
                                        .cursor_pointer()
                                        .when(can_reorder && group.name != "GLOBAL", |row| {
                                            reorderable_proxy_group(
                                                row,
                                                &group.name,
                                                store_entity,
                                                theme,
                                                false,
                                            )
                                            .child(proxy_group_grip(theme))
                                        })
                                        .when(!selected, |el| el.hover(|s| s.bg(theme.hover_bg())))
                                        .on_click(move |_, _, cx| {
                                            s_c.update(cx, |s, cx| {
                                                s.select_proxy_group(g_name.clone(), cx);
                                            });
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(ui_rem(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_1()
                                                .flex_col()
                                                .min_w_0()
                                                .child(render_node_label(
                                                    &group.name,
                                                    tk::TEXT_LABEL,
                                                    if selected {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::NORMAL
                                                    },
                                                    if selected {
                                                        theme.selection_text()
                                                    } else {
                                                        theme.text_primary
                                                    },
                                                    if selected {
                                                        theme.accent
                                                    } else {
                                                        theme.text_muted
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(ui_rem(6.0))
                                                        .text_size(ui_rem(tk::TEXT_SMALL))
                                                        .text_color(theme.text_muted)
                                                        .child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .text_color(theme.text_subtle())
                                                                .child(group.group_type.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .truncate()
                                                                .child(group_now_label),
                                                        ),
                                                ),
                                        )
                                        .child(if testable {
                                            with_tooltip(
                                                div()
                                                    .id(("proxies-grp-delay-btn", g_hash))
                                                    .min_w(ui_rem(40.0))
                                                    .px(ui_rem(5.0))
                                                    .py(ui_rem(2.0))
                                                    .rounded(ui_rem(tk::RADIUS_INNER))
                                                    .flex()
                                                    .items_center()
                                                    .justify_end()
                                                    .hover(|s| s.bg(theme.control_bg()))
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        |_, _, cx| {
                                                            cx.stop_propagation();
                                                        },
                                                    )
                                                    .on_click(move |_, _, cx| {
                                                        cx.stop_propagation();
                                                        s_grp_test.update(cx, |s, cx| {
                                                            s.test_single_proxy_delay(
                                                                g_test.clone(),
                                                                cx,
                                                            );
                                                        });
                                                    })
                                                    .child(render_delay_value(
                                                        format!("proxies-grp-{g_hash}"),
                                                        group_delay,
                                                        group_testing,
                                                        group_gen,
                                                        reduce_motion,
                                                        theme,
                                                    )),
                                                g_tip,
                                                None,
                                                tooltip_colors,
                                            )
                                            .into_any_element()
                                        } else {
                                            render_delay_value(
                                                format!("proxies-grp-{g_hash}"),
                                                group_delay,
                                                group_testing,
                                                group_gen,
                                                reduce_motion,
                                                theme,
                                            )
                                        }),
                                    group.name.clone(),
                                    Some(grp_tip_sub),
                                    tooltip_colors,
                                )
                            })),
                    ),
            )
            .when_some(providers_card.filter(|_| is_split), |col, card_el| {
                col.child(card_el)
            })
            .into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(ui_rem(6.0))
            .children(groups.iter().map(|group| {
                let selected = group.name == active_group.name;
                let g_name = group.name.clone();
                let g_test = group.name.clone();
                let g_hash = gpui::hash(&g_name);
                let s_c = store_entity.clone();
                let s_grp_test = store_entity.clone();
                let group_delay = store.proxies.resolve_node_delay(&g_name).or(group.delay);
                let group_testing = store.is_group_delay_testing(&g_name);
                let group_gen = store.group_delay_generation(&g_name);
                let testable = AppStore::is_proxy_delay_testable(&group.now);
                let g_tip = group_test_tip.clone();
                let tab_sub = format!("{} · {}", group.group_type, group.now);
                with_tooltip(
                    div()
                        .id(("proxy-group", g_hash))
                        .px(ui_rem(10.0))
                        .py(ui_rem(6.0))
                        .rounded(ui_rem(tk::RADIUS))
                        .border_1()
                        .border_color(if selected {
                            theme.accent.opacity(0.35)
                        } else {
                            theme.card_border()
                        })
                        .bg(if selected {
                            theme.control_selection_bg()
                        } else {
                            theme.card_bg()
                        })
                        .hover(|s| s.bg(theme.control_hover_bg()))
                        .cursor_pointer()
                        .when(can_reorder && group.name != "GLOBAL", |tab| {
                            reorderable_proxy_group(tab, &group.name, store_entity, theme, false)
                                .child(proxy_group_grip(theme))
                        })
                        .on_click(move |_, _, cx| {
                            s_c.update(cx, |s, cx| {
                                s.select_proxy_group(g_name.clone(), cx);
                            });
                        })
                        .flex()
                        .items_center()
                        .gap(ui_rem(8.0))
                        .child(render_node_label(
                            &group.name,
                            tk::TEXT_BODY,
                            if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            },
                            if selected {
                                theme.selection_text()
                            } else {
                                theme.text_primary
                            },
                            if selected {
                                theme.accent
                            } else {
                                theme.text_muted
                            },
                        ))
                        .child(if testable {
                            with_tooltip(
                                div()
                                    .id(("proxies-grp-narrow-delay-btn", g_hash))
                                    .px(ui_rem(4.0))
                                    .py(ui_rem(1.0))
                                    .rounded(ui_rem(tk::RADIUS_INNER))
                                    .hover(|s| s.bg(theme.control_bg()))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        s_grp_test.update(cx, |s, cx| {
                                            s.test_single_proxy_delay(g_test.clone(), cx);
                                        });
                                    })
                                    .child(render_delay_value(
                                        format!("proxies-grp-narrow-{g_hash}"),
                                        group_delay,
                                        group_testing,
                                        group_gen,
                                        reduce_motion,
                                        theme,
                                    )),
                                g_tip,
                                None,
                                tooltip_colors,
                            )
                            .into_any_element()
                        } else {
                            render_delay_value(
                                format!("proxies-grp-narrow-{g_hash}"),
                                group_delay,
                                group_testing,
                                group_gen,
                                reduce_motion,
                                theme,
                            )
                        }),
                    group.name.clone(),
                    Some(tab_sub),
                    tooltip_colors,
                )
            }))
            .into_any_element()
    };

    let nodes_w = if is_split {
        layout_w - tk::PROXIES_GROUP_COL_W - 14.0 - 2.0 * tk::CONTENT_PAD
    } else {
        layout_w - 2.0 * tk::CONTENT_PAD
    };
    let grid_cols = if nodes_w >= 860.0 {
        4
    } else if nodes_w >= 580.0 {
        3
    } else if nodes_w >= 400.0 {
        2
    } else {
        1
    };

    let active_group_name = active_group.name.clone();
    let store_nodes = store_entity.clone();

    let narrow_providers = if !is_split && !store.proxy_providers.is_empty() {
        let providers = store.proxy_providers.clone();
        let refreshing_provs = store.refreshing_proxy_providers.clone();
        let store_prov = store_entity.clone();
        let prov_count = providers.len();
        Some(
            card(theme)
                .w_full()
                .flex()
                .flex_col()
                .gap(ui_rem(8.0))
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_muted)
                        .child(i18n.proxies_providers),
                )
                .children(providers.into_iter().enumerate().map(|(i, prov)| {
                    let p_name = prov.name.clone();
                    let p_hash = gpui::hash(&p_name);
                    let is_ref = refreshing_provs.contains(&p_name);
                    let s_c = store_prov.clone();
                    div()
                        .py(ui_rem(6.0))
                        .when(i + 1 < prov_count, |el| {
                            el.border_b_1().border_color(theme.hairline())
                        })
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(ui_rem(8.0))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(ui_rem(8.0))
                                .child(render_node_label(
                                    &prov.name,
                                    tk::TEXT_LABEL,
                                    FontWeight::MEDIUM,
                                    theme.text_primary,
                                    theme.text_muted,
                                ))
                                .child(pill(
                                    theme.control_bg(),
                                    theme.text_muted,
                                    format!("{} ({} nodes)", prov.vehicle_type, prov.proxies.len()),
                                )),
                        )
                        .child(
                            div().flex_shrink_0().child(with_tooltip(
                                render_loading_secondary_button(
                                    format!("prov-refresh-narrow-{p_hash}"),
                                    "icons/refresh-cw.svg",
                                    if is_ref {
                                        i18n.proxies_refreshing
                                    } else {
                                        i18n.proxies_refresh
                                    },
                                    is_ref,
                                    reduce_motion,
                                    theme,
                                    move |_, _, cx| {
                                        s_c.update(cx, |s, cx| {
                                            s.refresh_proxy_provider(p_name.clone(), cx);
                                        });
                                    },
                                ),
                                i18n.proxies_provider_refresh_tip,
                                None,
                                tooltip_colors,
                            )),
                        )
                })),
        )
    } else {
        None
    };

    let nodes_panel = div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .h_full()
        .flex()
        .flex_col()
        .gap(ui_rem(10.0))
        // Toolbar
        .child(
            div()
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
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(ui_rem(150.0))
                                .max_w(ui_rem(240.0))
                                .child(Input::new(search_input)),
                        )
                        .child({
                            let s_c = store_entity.clone();
                            with_tooltip(
                                toolbar_btn(
                                    "proxy-hide-timeout",
                                    i18n.proxies_hide_unavailable,
                                    hide_unavailable,
                                    theme,
                                    move |_, _, cx| {
                                        s_c.update(cx, |s, cx| s.toggle_hide_unavailable(cx));
                                    },
                                ),
                                i18n.proxies_hide_unavailable_tip,
                                None,
                                tooltip_colors,
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(6.0))
                        // Grid / List segmented toggle
                        .child({
                            let s_g = store_entity.clone();
                            let s_l = store_entity.clone();
                            render_segmented(
                                "seg-proxy-view",
                                Some(usize::from(view_mode == ProxyViewMode::List)),
                                2,
                                reduce_motion,
                                theme,
                            )
                            .child(with_tooltip(
                                render_segment(
                                    "proxy-view-grid",
                                    i18n.proxies_view_grid,
                                    view_mode == ProxyViewMode::Grid,
                                    theme,
                                    move |_, _, cx| {
                                        s_g.update(cx, |s, cx| {
                                            s.set_proxy_view_mode(ProxyViewMode::Grid, cx);
                                        });
                                    },
                                ),
                                i18n.proxies_view_grid_tip,
                                None,
                                tooltip_colors,
                            ))
                            .child(with_tooltip(
                                render_segment(
                                    "proxy-view-list",
                                    i18n.proxies_view_list,
                                    view_mode == ProxyViewMode::List,
                                    theme,
                                    move |_, _, cx| {
                                        s_l.update(cx, |s, cx| {
                                            s.set_proxy_view_mode(ProxyViewMode::List, cx);
                                        });
                                    },
                                ),
                                i18n.proxies_view_list_tip,
                                None,
                                tooltip_colors,
                            ))
                        })
                        // Sort segmented control
                        .child({
                            let sort_idx = match sort_mode {
                                ProxySortMode::Default => 0,
                                ProxySortMode::DelayAsc => 1,
                                ProxySortMode::NameAsc => 2,
                            };
                            render_segmented(
                                "seg-proxy-sort",
                                Some(sort_idx),
                                3,
                                reduce_motion,
                                theme,
                            )
                            .children(
                                [
                                    (
                                        ProxySortMode::Default,
                                        i18n.proxies_sort_default,
                                        i18n.proxies_sort_default_tip,
                                    ),
                                    (
                                        ProxySortMode::DelayAsc,
                                        i18n.proxies_sort_delay,
                                        i18n.proxies_sort_delay_tip,
                                    ),
                                    (
                                        ProxySortMode::NameAsc,
                                        i18n.proxies_sort_name,
                                        i18n.proxies_sort_name_tip,
                                    ),
                                ]
                                .into_iter()
                                .map(|(sm, label, tip)| {
                                    let s_c = store_entity.clone();
                                    with_tooltip(
                                        render_segment(
                                            format!("proxy-sort-{}", sm as usize),
                                            label,
                                            sort_mode == sm,
                                            theme,
                                            move |_, _, cx| {
                                                s_c.update(cx, |s, cx| {
                                                    s.set_proxy_sort_mode(sm, cx)
                                                });
                                            },
                                        ),
                                        tip,
                                        None,
                                        tooltip_colors,
                                    )
                                }),
                            )
                        })
                        // Group delay test
                        .child({
                            let g = active_group_name.clone();
                            let s_c = store_entity.clone();
                            with_tooltip(
                                render_loading_primary_button(
                                    "proxy-test-delay",
                                    "icons/gauge.svg",
                                    if is_testing {
                                        i18n.proxies_testing
                                    } else {
                                        i18n.proxies_test_delay
                                    },
                                    is_testing,
                                    reduce_motion,
                                    theme,
                                    move |_, _, cx| {
                                        s_c.update(cx, |s, cx| s.test_group_delay(g.clone(), cx));
                                    },
                                ),
                                i18n.proxies_test_group_tip,
                                Some(delay_cfg_sub),
                                tooltip_colors,
                            )
                        }),
                ),
        )
        // Scrollable Nodes grid or list
        .child(
            div()
                .id("proxies-nodes-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(ui_rem(12.0))
                .child(motion::animated(
                    div().w_full().child(if view_mode == ProxyViewMode::Grid {
                        div()
                            .w_full()
                            .grid()
                            .grid_cols(grid_cols)
                            .gap(ui_rem(tk::GAP_COMPACT))
                            .children(candidate_nodes.iter().map(|(name, kind, delay, selected, udp)| {
                                let g = active_group_name.clone();
                                let n = name.clone();
                                let n_test = name.clone();
                                let pair_hash = gpui::hash(&(g.clone(), n.clone()));
                                let s_c = store_nodes.clone();
                                let s_test = store_nodes.clone();
                                let node_testing = store.is_node_testing(&active_group.name, name);
                                let node_gen = store.node_delay_gen.get(name).copied().unwrap_or(0);
                                let testable = AppStore::is_proxy_delay_testable(name);
                                let tip = single_test_tip.clone();
                                let card_sub = if *udp {
                                    format!("{kind} · UDP · {}", i18n.proxies_click_select_tip)
                                } else {
                                    format!("{kind} · {}", i18n.proxies_click_select_tip)
                                };
                                with_tooltip(
                                    div()
                                        .id(("proxy-card", pair_hash))
                                        .min_w_0()
                                        .h(ui_rem(tk::PROXY_CARD_H))
                                        .rounded(ui_rem(tk::RADIUS_CARD))
                                        .border_1()
                                        .border_color(if *selected {
                                            theme.accent.opacity(0.35)
                                        } else {
                                            theme.card_border()
                                        })
                                        .bg(if *selected {
                                            theme.control_selection_bg()
                                        } else {
                                            theme.card_bg()
                                        })
                                        .hover(|s| s.bg(theme.control_hover_bg()))
                                        .active(|s| s.opacity(0.84))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .overflow_hidden()
                                        .on_click(move |_, _, cx| {
                                            s_c.update(cx, |s, cx| {
                                                s.select_proxy(g.clone(), n.clone(), cx)
                                            });
                                        })
                                        .when(*selected, |c| {
                                            c.child(render_selection_bar(30.0, theme))
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .h_full()
                                                .min_w_0()
                                                .px(ui_rem(10.0))
                                                .py(ui_rem(7.0))
                                                .flex()
                                                .flex_col()
                                                .justify_between()
                                                .child(render_node_label(
                                                    name,
                                                    tk::TEXT_LABEL,
                                                    if *selected {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::NORMAL
                                                    },
                                                    if *selected {
                                                        theme.selection_text()
                                                    } else {
                                                        theme.text_primary
                                                    },
                                                    if *selected {
                                                        theme.accent
                                                    } else {
                                                        theme.text_muted
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .child(pill(
                                                            theme.control_bg(),
                                                            theme.text_muted,
                                                            kind.clone(),
                                                        ))
                                                        .child(if testable {
                                                            div()
                                                                .id((
                                                                    "proxy-delay-test-card",
                                                                    pair_hash,
                                                                ))
                                                                .min_w(ui_rem(42.0))
                                                                .px(ui_rem(6.0))
                                                                .py(ui_rem(2.0))
                                                                .rounded(ui_rem(tk::RADIUS_INNER))
                                                                .flex()
                                                                .items_center()
                                                                .justify_end()
                                                                .hover(|s| s.bg(theme.control_bg()))
                                                                .cursor_pointer()
                                                                .tooltip(move |_w, cx| {
                                                                    let t = tip.clone();
                                                                    cx.new(|_| {
                                                                        TooltipView::new(
                                                                            t,
                                                                            tooltip_colors,
                                                                        )
                                                                    })
                                                                    .into()
                                                                })
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    |_, _, cx| {
                                                                        cx.stop_propagation();
                                                                    },
                                                                )
                                                                .on_click(move |_, _, cx| {
                                                                    cx.stop_propagation();
                                                                    s_test.update(cx, |s, cx| {
                                                                        s.test_single_proxy_delay(
                                                                            n_test.clone(),
                                                                            cx,
                                                                        );
                                                                    });
                                                                })
                                                                .child(render_delay_value(
                                                                    format!(
                                                                        "proxy-card-delay-{pair_hash}"
                                                                    ),
                                                                    *delay,
                                                                    node_testing,
                                                                    node_gen,
                                                                    reduce_motion,
                                                                    theme,
                                                                ))
                                                                .into_any_element()
                                                        } else {
                                                            render_delay_value(
                                                                format!(
                                                                    "proxy-card-delay-{pair_hash}"
                                                                ),
                                                                *delay,
                                                                node_testing,
                                                                node_gen,
                                                                reduce_motion,
                                                                theme,
                                                            )
                                                        }),
                                                ),
                                        ),
                                    name.clone(),
                                    Some(card_sub),
                                    tooltip_colors,
                                )
                            }))
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(ui_rem(4.0))
                            .children(candidate_nodes.iter().map(|(name, kind, delay, selected, udp)| {
                                let g = active_group_name.clone();
                                let n = name.clone();
                                let n_test = name.clone();
                                let pair_hash = gpui::hash(&(g.clone(), n.clone()));
                                let s_c = store_nodes.clone();
                                let s_test = store_nodes.clone();
                                let node_testing = store.is_node_testing(&active_group.name, name);
                                let node_gen = store.node_delay_gen.get(name).copied().unwrap_or(0);
                                let testable = AppStore::is_proxy_delay_testable(name);
                                let tip = single_test_tip.clone();
                                let row_sub = if *udp {
                                    format!("{kind} · UDP · {}", i18n.proxies_click_select_tip)
                                } else {
                                    format!("{kind} · {}", i18n.proxies_click_select_tip)
                                };
                                with_tooltip(
                                    div()
                                        .id(("proxy-row", pair_hash))
                                        .h(ui_rem(tk::PROXY_ROW_H))
                                        .rounded(ui_rem(tk::RADIUS))
                                        .border_1()
                                        .border_color(if *selected {
                                            theme.accent.opacity(0.35)
                                        } else {
                                            theme.card_border()
                                        })
                                        .bg(if *selected {
                                            theme.control_selection_bg()
                                        } else {
                                            theme.card_bg()
                                        })
                                        .hover(|s| s.bg(theme.control_hover_bg()))
                                        .active(|s| s.opacity(0.84))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .overflow_hidden()
                                        .on_click(move |_, _, cx| {
                                            s_c.update(cx, |s, cx| {
                                                s.select_proxy(g.clone(), n.clone(), cx)
                                            });
                                        })
                                        .when(*selected, |c| {
                                            c.child(render_selection_bar(18.0, theme))
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .px(ui_rem(12.0))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(ui_rem(10.0))
                                                .child(render_node_label(
                                                    name,
                                                    tk::TEXT_LABEL,
                                                    if *selected {
                                                        FontWeight::MEDIUM
                                                    } else {
                                                        FontWeight::NORMAL
                                                    },
                                                    if *selected {
                                                        theme.selection_text()
                                                    } else {
                                                        theme.text_primary
                                                    },
                                                    if *selected {
                                                        theme.accent
                                                    } else {
                                                        theme.text_muted
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(ui_rem(8.0))
                                                        .child(pill(
                                                            theme.control_bg(),
                                                            theme.text_muted,
                                                            kind.clone(),
                                                        ))
                                                        .child(if testable {
                                                            div()
                                                                .id((
                                                                    "proxy-delay-test-row",
                                                                    pair_hash,
                                                                ))
                                                                .min_w(ui_rem(56.0))
                                                                .px(ui_rem(6.0))
                                                                .py(ui_rem(2.0))
                                                                .rounded(ui_rem(tk::RADIUS_INNER))
                                                                .flex()
                                                                .justify_end()
                                                                .hover(|s| s.bg(theme.control_bg()))
                                                                .cursor_pointer()
                                                                .tooltip(move |_w, cx| {
                                                                    let t = tip.clone();
                                                                    cx.new(|_| {
                                                                        TooltipView::new(
                                                                            t,
                                                                            tooltip_colors,
                                                                        )
                                                                    })
                                                                    .into()
                                                                })
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    |_, _, cx| {
                                                                        cx.stop_propagation();
                                                                    },
                                                                )
                                                                .on_click(move |_, _, cx| {
                                                                    cx.stop_propagation();
                                                                    s_test.update(cx, |s, cx| {
                                                                        s.test_single_proxy_delay(
                                                                            n_test.clone(),
                                                                            cx,
                                                                        );
                                                                    });
                                                                })
                                                                .child(render_delay_value(
                                                                    format!(
                                                                        "proxy-row-delay-{pair_hash}"
                                                                    ),
                                                                    *delay,
                                                                    node_testing,
                                                                    node_gen,
                                                                    reduce_motion,
                                                                    theme,
                                                                ))
                                                                .into_any_element()
                                                        } else {
                                                            render_delay_value(
                                                                format!(
                                                                    "proxy-row-delay-{pair_hash}"
                                                                ),
                                                                *delay,
                                                                node_testing,
                                                                node_gen,
                                                                reduce_motion,
                                                                theme,
                                                            )
                                                        }),
                                                ),
                                        ),
                                    name.clone(),
                                    Some(row_sub),
                                    tooltip_colors,
                                )
                            }))
                            .into_any_element()
                    }),
                    reduce_motion,
                    format!(
                        "proxies-nodes-{}-{:?}-{:?}",
                        gpui::hash(&active_group_name),
                        view_mode,
                        sort_mode
                    ),
                    150,
                    |el, d| el.opacity(0.45 + 0.55 * d),
                ))
                .when_some(narrow_providers, |col, card_el| col.child(card_el)),
        );

    div()
        .flex_1()
        .min_h_0()
        .p(ui_rem(tk::CONTENT_PAD))
        .w_full()
        .flex()
        .flex_col()
        .gap(ui_rem(12.0))
        .child(render_page_header(i18n.nav_proxies, None, theme))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .when(is_split, |el| el.flex_row().gap(ui_rem(14.0)))
                .when(!is_split, |el| el.flex_col().gap(ui_rem(12.0)))
                .child(group_list_panel)
                .child(nodes_panel),
        )
        .into_any_element()
}

fn toolbar_btn(
    id: impl Into<ElementId>,
    label: &'static str,
    active: bool,
    theme: &ThemeColors,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(ui_rem(tk::CONTROL_H))
        .px(ui_rem(tk::CONTROL_PX))
        .rounded(ui_rem(tk::RADIUS))
        .bg(if active {
            theme.control_selection_bg()
        } else {
            theme.control_bg()
        })
        .hover(|s| s.bg(theme.control_hover_bg()))
        .active(|s| s.opacity(0.84))
        .text_color(if active {
            theme.selection_text()
        } else {
            theme.text_primary
        })
        .text_size(ui_rem(tk::TEXT_BODY))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_click(on_click)
        .child(label)
}
