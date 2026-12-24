use gpui::prelude::*;
use gpui::*;
use gpui_component::input::{Input, InputState};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};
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
use crate::views::{motion, pill, ui_rem, with_tooltip};

mod chains;

pub fn render_proxies(
    store_entity: &Entity<AppStore>,
    search_input: &Entity<InputState>,
    layout: super::PageLayout,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    cx: &App,
) -> AnyElement {
    let store = store_entity.read(cx);
    let groups = store.ordered_proxy_groups();

    let reduce_motion = store.preferences.reduce_motion;
    if groups.is_empty() {
        return div()
            .p(ui_rem(layout.pad))
            .flex()
            .flex_col()
            .gap(ui_rem(layout.section_gap))
            .w_full()
            .child(render_page_header(
                i18n.nav_proxies,
                Some(chains::manager(store_entity, theme, cx)),
                theme,
            ))
            .child(layout.card(theme).child(render_empty_state(
                "icons/globe.svg",
                i18n.proxies_empty,
                theme,
            )))
            .into_any_element();
    }

    let active_group_idx = store
        .selected_proxy_group
        .as_ref()
        .and_then(|name| groups.iter().position(|g| &g.name == name))
        .unwrap_or(0);
    let active_group = groups[active_group_idx];

    let query = search_input.read(cx).value();
    let hide_unavailable = store.preferences.hide_unavailable_proxies;
    let sort_mode = store.preferences.proxy_sort_mode;
    let view_mode = store.preferences.proxy_view_mode;
    let is_testing = store.testing_groups.contains_key(&active_group.name);
    let tooltip_colors = theme.tooltip_colors();
    let group_test_tip = i18n.proxies_test_active_node_tip.to_string();
    let delay_cfg_sub = format!(
        "{} · {}ms",
        store.preferences.delay_test_url, store.preferences.delay_test_timeout_ms
    );

    let resolver = store.proxies.batch_resolver();
    let indices = store.proxy_list_indices(active_group, &query, &resolver);
    let node_count = indices
        .as_ref()
        .map_or(active_group.all.len(), |list| list.len());
    let layout_w = layout.width;
    let is_split = layout_w >= tk::PROXIES_SPLIT_BREAKPOINT;
    let can_reorder = groups.iter().filter(|group| group.name != "GLOBAL").count() > 1;

    let mut providers_card: Option<AnyElement> = if !store.proxy_providers.is_empty() {
        let providers = &store.proxy_providers;
        let refreshing_provs = &store.refreshing_proxy_providers;
        let store_prov = store_entity.clone();
        let prov_count = providers.len();
        Some(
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
                        .child(i18n.proxies_providers),
                )
                .children(providers.iter().enumerate().map(|(i, prov)| {
                    let p_name = prov.name.clone();
                    let p_hash = gpui::hash(&p_name);
                    let is_ref = refreshing_provs.contains_key(&p_name);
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
                                .when(is_split, |el| el.flex_col().gap(ui_rem(tk::GAP_INLINE)))
                                .when(!is_split, |el| {
                                    el.items_center().flex_wrap().gap(ui_rem(tk::GAP_COMPACT))
                                })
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
                                            "{} {} · {}",
                                            prov.proxy_count, i18n.proxies_nodes, prov.vehicle_type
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
            .gap(ui_rem(tk::GAP_CARD))
            .child(
                layout.card(theme).w_full().p(ui_rem(6.0)).child(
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
                            let resolved = resolver.resolve(&group.name);
                            let chain = resolved.chain();
                            let group_now_label = if chain.len() > 2 {
                                format!("{} › {}", chain[1], resolved.leaf())
                            } else {
                                group.now.clone()
                            };
                            let group_delay = resolved.delay.or(group.delay);
                            let (group_testing, group_gen) = store.group_delay_state(chain);
                            let testable = AppStore::is_proxy_delay_testable(&group.now);
                            let grp_tip_sub = if can_reorder && group.name != "GLOBAL" {
                                format!(
                                    "{} · {} · {}",
                                    group.group_type, group_now_label, i18n.proxies_group_drag_tip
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
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(ui_rem(tk::TEXT_SMALL))
                                                    .text_color(theme.text_muted)
                                                    .child(group_now_label),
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
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation();
                                                })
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
            .when_some(providers_card.take(), |col, card_el| col.child(card_el))
            .into_any_element()
    } else {
        div()
            .id("proxy-groups-scroll")
            .w_full()
            .flex_shrink_0()
            .max_h(relative(0.25))
            .overflow_y_scroll()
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
                let resolved = resolver.resolve(&group.name);
                let group_delay = resolved.delay.or(group.delay);
                let (group_testing, group_gen) = store.group_delay_state(resolved.chain());
                let testable = AppStore::is_proxy_delay_testable(&group.now);
                let g_tip = group_test_tip.clone();
                let tab_sub = format!("{} · {}", group.group_type, group.now);
                with_tooltip(
                    div()
                        .id(("proxy-group", g_hash))
                        .max_w_full()
                        .flex_shrink_0()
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
        layout_w - tk::PROXIES_GROUP_COL_W - tk::GAP_CARD - 2.0 * layout.pad
    } else {
        layout_w - 2.0 * layout.pad
    };
    let grid_cols = if layout.narrow {
        1
    } else if nodes_w >= 860.0 {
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
    let group_name = active_group_name.clone();
    let grid = view_mode == ProxyViewMode::Grid;
    let columns: usize = if grid { grid_cols } else { 1 };
    let gap = if grid {
        tk::GAP_COMPACT
    } else {
        tk::GAP_INLINE
    };
    let height = if grid {
        tk::PROXY_CARD_H
    } else {
        tk::PROXY_ROW_H
    };
    let node_theme = theme.clone();
    let rows = node_count.div_ceil(columns);
    let node_list = uniform_list(
        ("proxies-nodes-scroll", gpui::hash(&group_name)),
        rows,
        move |range, _, cx| {
            let store = store_nodes.read(cx);
            let Some(group) = store.proxies.groups.iter().find(|g| g.name == group_name) else {
                return Vec::new();
            };
            let theme = &node_theme;
            range
                .map(|row| {
                    let start = row * columns;
                    let end = (start + columns).min(node_count);
                    div()
                        .w_full()
                        .h(ui_rem(height + gap))
                        .pb(ui_rem(gap))
                        .grid()
                        .grid_cols(columns as u16)
                        .gap(ui_rem(gap))
                        .children((start..end).filter_map(|position| {
                            let index = indices.as_ref().map_or(position, |list| list[position]);
                            let name = group.all.get(index)?;
                            let delay = store.proxies.resolve_node_delay(name);
                            let node = store.proxies.nodes.get(name);
                            let kind = node.map_or("Proxy", |n| n.node_type.as_str());
                            let udp = if node.is_some_and(|n| n.udp) {
                                " · UDP"
                            } else {
                                ""
                            };
                            let selected = name == &group.now;
                            let key = gpui::hash(&(&group_name, name));
                            let selector = store_nodes.clone();
                            let g = group_name.clone();
                            let n = name.clone();
                            let value = render_delay_value(
                                format!("proxy-delay-{key}"),
                                delay,
                                store.is_node_testing(&group_name, name)
                                    || store.session.selections.pending(&group_name)
                                        == Some(name.as_str()),
                                store.node_delay_gen.get(name).copied().unwrap_or(0),
                                reduce_motion,
                                theme,
                            );
                            let value = if AppStore::is_proxy_delay_testable(name) {
                                let tester = store_nodes.clone();
                                let target = name.clone();
                                with_tooltip(
                                    div()
                                        .id(("proxy-delay-test", key))
                                        .min_w(ui_rem(if grid { 42.0 } else { 56.0 }))
                                        .px(ui_rem(6.0))
                                        .py(ui_rem(2.0))
                                        .rounded(ui_rem(tk::RADIUS_INNER))
                                        .flex()
                                        .items_center()
                                        .justify_end()
                                        .hover(|s| s.bg(theme.control_bg()))
                                        .cursor_pointer()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            tester.update(cx, |s, cx| {
                                                s.test_single_proxy_delay(target.clone(), cx)
                                            });
                                        })
                                        .child(value),
                                    i18n.proxies_test_single_tip,
                                    None,
                                    tooltip_colors,
                                )
                                .into_any_element()
                            } else {
                                value
                            };
                            let label = render_node_label(
                                name,
                                tk::TEXT_LABEL,
                                if !selected {
                                    FontWeight::NORMAL
                                } else if grid {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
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
                            );
                            let upstream =
                                store.chain_profile().and_then(|p| p.proxy_chains.get(name));
                            let details = div()
                                .flex()
                                .items_center()
                                .when(grid, |el| el.justify_between())
                                .when(!grid, |el| el.gap(ui_rem(tk::GAP_COMPACT)))
                                .child(if upstream.is_some() {
                                    pill(
                                        theme.control_selection_bg(),
                                        theme.selection_text(),
                                        format!("↗ {kind}"),
                                    )
                                } else {
                                    pill(theme.control_bg(), theme.text_muted, kind.to_owned())
                                })
                                .child(value);
                            let body = div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .justify_between()
                                .when(grid, |el| {
                                    el.h_full().px(ui_rem(10.0)).py(ui_rem(7.0)).flex_col()
                                })
                                .when(!grid, |el| {
                                    el.px(ui_rem(tk::CONTROL_PX))
                                        .items_center()
                                        .gap(ui_rem(10.0))
                                })
                                .child(label)
                                .child(details);
                            let tile = div()
                                .id((if grid { "proxy-card" } else { "proxy-row" }, key))
                                .min_w_0()
                                .h(ui_rem(height))
                                .rounded(ui_rem(if grid { tk::RADIUS_CARD } else { tk::RADIUS }))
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
                                .active(|s| s.opacity(0.84))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .on_click(move |_, _, cx| {
                                    selector.update(cx, |s, cx| {
                                        s.select_proxy(g.clone(), n.clone(), cx)
                                    });
                                })
                                .when(selected, |el| {
                                    el.child(render_selection_bar(
                                        if grid { 30.0 } else { 18.0 },
                                        theme,
                                    ))
                                })
                                .child(body);
                            let tile = with_tooltip(
                                tile,
                                name.clone(),
                                Some(upstream.map_or_else(
                                    || format!("{kind}{udp} · {}", i18n.proxies_click_select_tip),
                                    |via| format!("{via} → {name}"),
                                )),
                                tooltip_colors,
                            );
                            let tile = if let Some(profile) = store.chain_profile() {
                                let supports_node = kind.eq_ignore_ascii_case("socks5");
                                let removable = profile.proxy_chains.contains_key(name);
                                chains::node_menu(
                                    tile,
                                    &store_nodes,
                                    &profile.id,
                                    name,
                                    removable,
                                    supports_node,
                                    theme,
                                )
                            } else {
                                tile.into_any_element()
                            };
                            Some(tile)
                        }))
                })
                .collect()
        },
    )
    .w_full()
    .h_full();

    let nodes_panel = div()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .h_full()
        .flex()
        .flex_col()
        .gap(ui_rem(tk::GAP_TOOLBAR))
        // Toolbar
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(ui_rem(tk::GAP_TOOLBAR))
                .child(
                    div()
                        .flex_1()
                        .min_w(ui_rem(180.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(tk::GAP_COMPACT))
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
                        .gap(ui_rem(tk::GAP_COMPACT))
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
        .child(motion::animated(
            div().flex_1().min_h_0().w_full().child(node_list),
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
        .when_some(providers_card, |col, card| {
            col.child(
                div()
                    .id("proxy-providers-scroll")
                    .max_h(relative(0.4))
                    .overflow_y_scroll()
                    .child(card),
            )
        });

    div()
        .flex_1()
        .min_h_0()
        .p(ui_rem(layout.pad))
        .w_full()
        .flex()
        .flex_col()
        .gap(ui_rem(tk::GAP_TOOLBAR))
        .child(render_page_header(
            i18n.nav_proxies,
            Some(chains::manager(store_entity, theme, cx)),
            theme,
        ))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .when(is_split, |el| el.flex_row().gap(ui_rem(tk::GAP_CARD)))
                .when(!is_split, |el| el.flex_col().gap(ui_rem(tk::GAP_TOOLBAR)))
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
