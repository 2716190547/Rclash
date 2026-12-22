use gpui::prelude::*;
use gpui::*;
use rclash_core::i18n::I18nStrings;
use rclash_core::models::ProxyGroup;

use crate::state::{AppStore, ProxyNodesUpdated};
use crate::theme::{ThemeColors, TooltipColors};
use crate::tokens as tk;
use crate::views::components::{render_delay_label, render_node_label};
use crate::views::{motion, svg_icon, ui_rem, with_tooltip, TooltipView};

pub(super) struct QuickNodes {
    store: Entity<AppStore>,
    group_name: String,
    columns: usize,
    theme: ThemeColors,
    node_hover: Hsla,
    selected_bg: Hsla,
    selection_text: Hsla,
    tooltip_colors: TooltipColors,
    empty_text: Hsla,
    i18n: &'static I18nStrings,
    reduce_motion: bool,
    scroll: UniformListScrollHandle,
}

impl QuickNodes {
    pub(super) fn new(
        store: &Entity<AppStore>,
        group_name: String,
        columns: usize,
        theme: &ThemeColors,
        i18n: &'static I18nStrings,
        reduce_motion: bool,
        scroll: UniformListScrollHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(store, |_, _, _: &ProxyNodesUpdated, cx| cx.notify())
            .detach();
        let node_bg = theme.canvas_bg();
        let selected_bg = theme.control_selection_bg();
        let node_hover = node_bg.blend(theme.hover_bg());
        let delay_bg = [
            node_bg,
            node_hover,
            node_hover.blend(theme.control_bg()),
            selected_bg,
            selected_bg.blend(theme.control_bg()),
        ];
        let node_theme = ThemeColors {
            text_primary: ThemeColors::readable_on(theme.text_primary, [node_bg, node_hover]),
            text_muted: ThemeColors::readable_on(theme.text_muted, delay_bg),
            delay_fast: ThemeColors::readable_on(theme.delay_fast, delay_bg),
            delay_medium: ThemeColors::readable_on(theme.delay_medium, delay_bg),
            delay_slow: ThemeColors::readable_on(theme.delay_slow, delay_bg),
            delay_timeout: ThemeColors::readable_on(theme.delay_timeout, delay_bg),
            ..theme.clone()
        };
        Self {
            store: store.clone(),
            group_name,
            columns,
            theme: node_theme,
            node_hover,
            selected_bg,
            selection_text: theme.selection_text(),
            tooltip_colors: theme.tooltip_colors(),
            empty_text: theme.text_muted,
            i18n,
            reduce_motion,
            scroll,
        }
    }

    fn render_node(&self, store: &AppStore, group: &ProxyGroup, node_name: &str) -> Stateful<Div> {
        let node_theme = &self.theme;
        let node_bg = node_theme.canvas_bg();
        let selection_text = self.selection_text;
        let tooltip_colors = self.tooltip_colors;
        let selected = node_name == group.now;
        let nested = store.proxies.groups.iter().any(|g| g.name == node_name);
        let delay = store.proxies.resolve_node_delay(node_name);
        let node_testing = store.is_node_testing(&group.name, node_name)
            || store.session.selections.pending(&group.name) == Some(node_name);
        let node_gen = store.node_delay_gen.get(node_name).copied().unwrap_or(0);
        let node_type = store
            .proxies
            .nodes
            .get(node_name)
            .map_or("Proxy", |n| n.node_type.as_str());
        let testable = AppStore::is_proxy_delay_testable(node_name);
        let group_name = group.name.clone();
        let target = SharedString::from(node_name.to_owned());
        let test_target = target.clone();
        let select_store = self.store.clone();
        let test_store = self.store.clone();
        let pair_hash = gpui::hash(&(&group.name, node_name));
        let tip = self.i18n.proxies_test_single_tip;
        let card_sub = format!("{node_type} · {}", self.i18n.proxies_click_select_tip);
        with_tooltip(
            div()
                .id(("home-quick-node", pair_hash))
                .group("quick-node")
                .min_w_0()
                .h(ui_rem(tk::QUICK_NODE_H))
                .rounded(ui_rem(tk::RADIUS))
                .border_1()
                .border_color(transparent_black())
                .focusable()
                .tab_stop(true)
                .focus_visible(|s| s.border_color(selection_text))
                .overflow_hidden()
                .flex()
                .items_center()
                .cursor_pointer()
                .bg(if selected { self.selected_bg } else { node_bg })
                .when(!selected, |el| el.hover(|s| s.bg(self.node_hover)))
                .active(|s| s.opacity(0.84))
                .on_click(move |_, _, cx| {
                    select_store.update(cx, |s, cx| {
                        s.select_proxy(group_name.clone(), target.to_string(), cx);
                    });
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(ui_rem(tk::CONTROL_PX))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(ui_rem(6.0))
                        .child(quick_node_label(
                            node_name,
                            nested,
                            selected,
                            node_theme,
                            selection_text,
                        ))
                        .when(selected && !testable, |el| {
                            el.child(svg_icon(
                                "icons/check.svg",
                                tk::TEXT_SECTION,
                                selection_text,
                            ))
                        })
                        .when(testable, |el| {
                            el.child(
                                div()
                                    .id(("home-node-delay-btn", pair_hash))
                                    .w(ui_rem(if delay.is_some() || node_testing {
                                        tk::QUICK_NODE_DELAY_W
                                    } else {
                                        tk::CONTROL_H
                                    }))
                                    .h(ui_rem(tk::CONTROL_H))
                                    .flex_shrink_0()
                                    .px(ui_rem(4.0))
                                    .py(ui_rem(2.0))
                                    .rounded(ui_rem(tk::RADIUS_INNER))
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .hover(|s| s.bg(node_theme.control_bg()))
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| {
                                            TooltipView::new(tip.to_string(), tooltip_colors)
                                        })
                                        .into()
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        test_store.update(cx, |s, cx| {
                                            s.test_single_proxy_delay(test_target.to_string(), cx)
                                        });
                                    })
                                    .child(if node_testing || delay.is_some() {
                                        render_delay_label(
                                            format!("home-node-{pair_hash}"),
                                            delay,
                                            node_testing,
                                            node_gen,
                                            self.reduce_motion,
                                            node_theme.delay_color(delay),
                                            tk::TEXT_BODY,
                                            node_theme.accent,
                                        )
                                    } else {
                                        div()
                                            .relative()
                                            .when(selected, |el| {
                                                el.child(
                                                    div()
                                                        .absolute()
                                                        .inset_0()
                                                        .group_hover("quick-node", |s| {
                                                            s.opacity(0.)
                                                        })
                                                        .child(svg_icon(
                                                            "icons/check.svg",
                                                            tk::TEXT_NAV,
                                                            selection_text,
                                                        )),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .opacity(0.)
                                                    .group_hover("quick-node", |s| s.opacity(1.))
                                                    .child(svg_icon(
                                                        "icons/gauge.svg",
                                                        tk::TEXT_SUBTITLE,
                                                        node_theme.text_muted,
                                                    )),
                                            )
                                            .into_any_element()
                                    }),
                            )
                        }),
                ),
            node_name.to_owned(),
            Some(card_sub),
            tooltip_colors,
        )
    }
}

impl Render for QuickNodes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let Some(active_group) = store
            .proxies
            .groups
            .iter()
            .find(|g| g.name == self.group_name)
        else {
            return div().into_any_element();
        };
        let nodes = store.quick_node_indices(active_group);
        let row_count = nodes.len().div_ceil(self.columns);
        if row_count == 0 {
            return div()
                .h(ui_rem(tk::QUICK_NODE_H))
                .flex()
                .items_center()
                .justify_center()
                .text_size(ui_rem(tk::TEXT_BODY))
                .text_color(self.empty_text)
                .child(self.i18n.home_no_data)
                .into_any_element();
        }

        let g_hash = gpui::hash(&self.group_name);
        // Balance short groups without increasing their number of rows.
        let quick_node_cols = if row_count <= tk::QUICK_NODE_ROWS {
            nodes.len().div_ceil(row_count)
        } else {
            self.columns
        };
        let grid = move || {
            div()
                .w_full()
                .grid()
                .grid_cols(quick_node_cols as u16)
                .gap_x(ui_rem(tk::GAP_TOOLBAR))
        };
        let content = if row_count <= tk::QUICK_NODE_ROWS {
            grid()
                .gap_y(ui_rem(tk::GAP_COMPACT))
                .children(
                    nodes
                        .iter()
                        .map(|&i| self.render_node(store, active_group, &active_group.all[i])),
                )
                .into_any_element()
        } else {
            let scroll = self.scroll.0.borrow().base_handle.clone();
            let view = cx.entity();
            uniform_list(
                ("home-proxy-nodes-scroll", g_hash),
                row_count,
                move |range, _, cx| {
                    let grid_view = view.read(cx);
                    let store = grid_view.store.read(cx);
                    let Some(group) = store
                        .proxies
                        .groups
                        .iter()
                        .find(|g| g.name == grid_view.group_name)
                    else {
                        return Vec::new();
                    };
                    range
                        .map(|row| {
                            let start = row * quick_node_cols;
                            let end = (start + quick_node_cols).min(nodes.len());
                            grid()
                                .h(ui_rem(tk::QUICK_NODE_H + tk::GAP_COMPACT))
                                .pb(ui_rem(tk::GAP_COMPACT))
                                .children(nodes[start..end].iter().filter_map(|&i| {
                                    Some(grid_view.render_node(store, group, group.all.get(i)?))
                                }))
                        })
                        .collect()
                },
            )
            .track_scroll(&self.scroll)
            .w_full()
            .h(ui_rem(tk::QUICK_GRID_H))
            .on_scroll(move |event, window, cx| {
                let dy = event.delta.pixel_delta(window.line_height()).y;
                let offset = scroll.offset().y;
                if (dy < px(0.) && offset > -scroll.max_offset().y)
                    || (dy > px(0.) && offset < px(0.))
                {
                    cx.stop_propagation();
                }
            })
            .into_any_element()
        };
        motion::animated(
            div().w_full().flex_shrink_0().child(content),
            self.reduce_motion,
            format!("home-nodes-grid-{g_hash}"),
            150,
            |el, d| el.opacity(0.45 + 0.55 * d),
        )
    }
}

// Keep location suffixes (e.g. 美国LA) and distinguish otherwise identical protocols.
fn quick_node_parts(name: &str) -> Option<(&str, &str)> {
    let (place, protocol) = name.strip_prefix("自定义-")?.rsplit_once('-')?;
    (!place.trim().is_empty()
        && matches!(
            protocol,
            "HY2" | "Reality" | "VMess" | "VLESS" | "Trojan" | "SS" | "TUIC" | "Hysteria2"
        ))
    .then_some((place, protocol))
}

fn quick_node_label(
    name: &str,
    nested: bool,
    selected: bool,
    theme: &ThemeColors,
    selection_text: Hsla,
) -> Div {
    let color = if selected {
        selection_text
    } else {
        theme.text_primary
    };
    let muted = theme.text_muted;
    let weight = if selected {
        FontWeight::SEMIBOLD
    } else {
        FontWeight::NORMAL
    };
    let row = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(ui_rem(tk::GAP_COMPACT));
    if let Some((place, protocol)) = quick_node_parts(name).filter(|_| !nested) {
        return row
            .child(render_node_label(
                place,
                tk::TEXT_LABEL,
                weight,
                color,
                muted,
            ))
            .child(
                div()
                    .text_size(ui_rem(tk::TEXT_SMALL))
                    .text_color(muted)
                    .flex_shrink_0()
                    .child(protocol.to_owned()),
            );
    }
    row.when(nested || name == "DIRECT", |el| {
        el.child(svg_icon(
            if nested {
                "icons/layers.svg"
            } else {
                "icons/arrow-up-right.svg"
            },
            tk::TEXT_SECTION,
            muted,
        ))
    })
    .child(render_node_label(
        name,
        tk::TEXT_LABEL,
        weight,
        color,
        muted,
    ))
}
