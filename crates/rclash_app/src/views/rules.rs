use gpui::prelude::*;
use gpui::*;
use gpui_component::input::{Input, InputState};
use rclash_core::i18n::I18nStrings;
use std::ops::Range;

use crate::platform;
use crate::state::AppStore;
use crate::theme::ThemeColors;
use crate::tokens as tk;
use crate::views::components::{
    render_empty_state, render_loading_secondary_button, render_page_header,
};
use crate::views::{card, motion, pill, svg_icon, ui_rem, with_tooltip};

pub fn render_rules(
    store_entity: &Entity<AppStore>,
    search_input: &Entity<InputState>,
    layout: super::PageLayout,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    cx: &App,
) -> AnyElement {
    let store = store_entity.read(cx);
    let rules = store.rules.clone();
    let indices = store.filtered_rule_indices.clone();
    let total_count = rules.len();
    let matched_count = indices.as_ref().map_or(total_count, |rows| rows.len());
    let providers = &store.rule_providers;
    let refreshing = &store.refreshing_rule_providers;
    let refreshing_rules = store.refreshing_rules();
    let providers_expanded = store.rules_providers_expanded;
    let reduce_motion = store.preferences.reduce_motion;
    let layout_w = layout.width;
    let compact = layout_w < 640.0;
    let show_size_col = layout_w >= 620.0;
    let col_idx_w = if compact { 36.0 } else { 42.0 };
    let col_type_w = if compact { 104.0 } else { 120.0 };
    let col_proxy_w = if compact { 108.0 } else { 136.0 };
    let store_refresh = store_entity.clone();
    let store_toggle_prov = store_entity.clone();
    let theme_clone = theme.clone();

    let rules_list = card(theme)
        .w_full()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .p(ui_rem(0.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        // Stacked rows carry their own metadata.
        .children((!layout.narrow).then(|| {
            div()
                .w_full()
                .h(ui_rem(tk::TABLE_ROW_H))
                .px(ui_rem(14.0))
                .border_b_1()
                .border_color(theme.hairline())
                .flex()
                .items_center()
                .gap(ui_rem(tk::GAP_COMPACT))
                .text_size(ui_rem(tk::TEXT_SMALL))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_muted)
                .child(div().w(ui_rem(col_idx_w)).flex_shrink_0().child("#"))
                .child(
                    div()
                        .w(ui_rem(col_type_w))
                        .flex_shrink_0()
                        .child(i18n.rules_col_type),
                )
                .child(div().flex_1().min_w_0().child(i18n.rules_col_payload))
                .child(
                    div()
                        .w(ui_rem(col_proxy_w))
                        .flex_shrink_0()
                        .child(i18n.rules_col_proxy),
                )
                .when(show_size_col, |el| {
                    el.child(
                        div()
                            .w(ui_rem(56.0))
                            .flex_shrink_0()
                            .text_right()
                            .child(i18n.rules_col_size),
                    )
                })
        }))
        .child(if matched_count == 0 {
            render_empty_state("icons/list-filter.svg", i18n.rules_empty, theme).into_any_element()
        } else {
            uniform_list(
                "rules-virtual-list",
                matched_count,
                move |range: Range<usize>, _window, _cx| {
                    range
                        .filter_map(|row_ix| {
                            let orig_ix = match &indices {
                                Some(rows) => *rows.get(row_ix)?,
                                None => row_ix,
                            };
                            let rule = rules.get(orig_ix)?;
                            let (p_bg, p_fg) = if rule.proxy.eq_ignore_ascii_case("DIRECT") {
                                (
                                    theme_clone.route_direct.opacity(0.14),
                                    theme_clone.route_direct,
                                )
                            } else if rule.proxy.eq_ignore_ascii_case("REJECT") {
                                (
                                    theme_clone.route_reject.opacity(0.14),
                                    theme_clone.route_reject,
                                )
                            } else {
                                (theme_clone.control_selection_bg(), theme_clone.route_proxy)
                            };
                            let index = div()
                                .flex_shrink_0()
                                .font_family(platform::DEFAULT_MONO_FONT)
                                .text_size(ui_rem(tk::TEXT_SMALL))
                                .text_color(theme_clone.text_muted)
                                .child((orig_ix + 1).to_string());
                            let kind = pill(
                                theme_clone.control_bg(),
                                theme_clone.text_primary,
                                rule.rule_type.as_str(),
                            )
                            .max_w_full()
                            .truncate();
                            let proxy = pill(p_bg, p_fg, rule.proxy.as_str())
                                .max_w_full()
                                .truncate();
                            let payload = div()
                                .min_w_0()
                                .font_family(platform::DEFAULT_MONO_FONT)
                                .text_size(ui_rem(tk::TEXT_BODY))
                                .text_color(theme_clone.text_primary)
                                .truncate()
                                .child(SharedString::from(rule.payload.as_str()));
                            let row = div()
                                .w_full()
                                .border_b_1()
                                .border_color(theme_clone.hairline())
                                .flex();
                            if layout.narrow {
                                let meta = div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(ui_rem(tk::GAP_COMPACT))
                                    .child(index)
                                    .child(kind.max_w(relative(0.45)))
                                    .child(
                                        div().flex_1().min_w_0().flex().justify_end().child(proxy),
                                    );
                                return Some(
                                    with_tooltip(
                                        row.id(("rule-detail", orig_ix))
                                            .h(ui_rem(tk::RULE_STACKED_ROW_H))
                                            .px(ui_rem(layout.card_px))
                                            .flex_col()
                                            .justify_center()
                                            .gap(ui_rem(tk::GAP_INLINE))
                                            .child(meta)
                                            .child(payload.w_full()),
                                        rule.payload.as_str(),
                                        Some(format!("{} → {}", rule.rule_type, rule.proxy)),
                                        theme_clone.tooltip_colors(),
                                    )
                                    .into_any_element(),
                                );
                            }
                            Some(
                                row.h(ui_rem(tk::TABLE_ROW_H))
                                    .px(ui_rem(14.0))
                                    .items_center()
                                    .gap(ui_rem(tk::GAP_COMPACT))
                                    .child(index.w(ui_rem(col_idx_w)))
                                    .child(
                                        div()
                                            .w(ui_rem(col_type_w))
                                            .flex_shrink_0()
                                            .flex()
                                            .child(kind),
                                    )
                                    .child(payload.flex_1())
                                    .child(
                                        div()
                                            .w(ui_rem(col_proxy_w))
                                            .flex_shrink_0()
                                            .flex()
                                            .child(proxy),
                                    )
                                    .when(show_size_col, |el| {
                                        el.child(
                                            div()
                                                .w(ui_rem(56.0))
                                                .flex_shrink_0()
                                                .text_right()
                                                .font_family(platform::DEFAULT_MONO_FONT)
                                                .text_size(ui_rem(tk::TEXT_SMALL))
                                                .text_color(theme_clone.text_muted)
                                                .child(
                                                    rule.size
                                                        .filter(|&s| s >= 0)
                                                        .map(|s| s.to_string())
                                                        .unwrap_or_else(|| "—".into()),
                                                ),
                                        )
                                    })
                                    .into_any_element(),
                            )
                        })
                        .collect()
                },
            )
            .flex_1()
            .w_full()
            .into_any_element()
        });

    let prov_count = providers.len();
    let prov_cols = if layout_w >= 960.0 {
        4
    } else if layout_w >= 720.0 {
        3
    } else if layout_w >= 460.0 {
        2
    } else {
        1
    };
    let providers_strip = if !providers.is_empty() {
        Some(
            card(theme)
                .w_full()
                .p(ui_rem(10.0))
                .child(motion::smooth_height(
                    "rules-providers-grid-h",
                    layout.content_w,
                    2.0 * (layout.pad + 10.0),
                    reduce_motion,
                    div()
                        .w_full()
                        .grid()
                        .grid_cols(prov_cols)
                        .gap(ui_rem(8.0))
                        .children(providers.iter().map(|prov| {
                            let is_ref = refreshing.contains_key(&prov.name);
                            let p_name = prov.name.clone();
                            let s_c = store_entity.clone();
                            div()
                                .min_w_0()
                                .px(ui_rem(10.0))
                                .py(ui_rem(7.0))
                                .rounded(ui_rem(tk::RADIUS))
                                .bg(theme.bg)
                                .border_1()
                                .border_color(theme.hairline())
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
                                        .gap(ui_rem(2.0))
                                        .child(
                                            div()
                                                .text_size(ui_rem(tk::TEXT_BODY))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text_primary)
                                                .truncate()
                                                .child(prov.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(ui_rem(6.0))
                                                .font_family(platform::DEFAULT_MONO_FONT)
                                                .text_size(ui_rem(tk::TEXT_SMALL))
                                                .text_color(theme.text_muted)
                                                .truncate()
                                                .child(format!(
                                                    "{} · {} · {}",
                                                    prov.behavior,
                                                    prov.vehicle_type,
                                                    prov.rule_count
                                                )),
                                        ),
                                )
                                .child(with_tooltip(
                                    div()
                                        .id(("refresh-rule-prov", gpui::hash(&p_name)))
                                        .size(ui_rem(24.0))
                                        .rounded(ui_rem(tk::RADIUS_INNER))
                                        .bg(theme.control_bg())
                                        .hover(|s| s.bg(theme.control_hover_bg()))
                                        .active(|s| s.opacity(0.80))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            s_c.update(cx, |s, cx| {
                                                s.refresh_rule_provider(p_name.clone(), cx);
                                            });
                                        })
                                        .child(if is_ref {
                                            motion::spinning_icon(
                                                format!(
                                                    "rule-prov-spin-{}",
                                                    gpui::hash(&prov.name)
                                                ),
                                                "icons/refresh-cw.svg",
                                                12.5,
                                                theme.accent,
                                                reduce_motion,
                                            )
                                        } else {
                                            svg_icon("icons/refresh-cw.svg", 12.5, theme.text_muted)
                                                .into_any_element()
                                        }),
                                    i18n.rules_provider_refresh_tip,
                                    None,
                                    theme.tooltip_colors(),
                                ))
                        })),
                ))
                .into_any_element(),
        )
    } else {
        None
    };

    div()
        .flex_1()
        .min_h_0()
        .p(ui_rem(layout.pad))
        .flex()
        .flex_col()
        .child(render_page_header(i18n.nav_rules, None, theme))
        // Top Toolbar
        .child(
            div()
                .mt(ui_rem(tk::GAP_TOOLBAR))
                .mb(ui_rem(tk::GAP_TOOLBAR))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(ui_rem(tk::GAP_COMPACT))
                .child(
                    div()
                        .flex_1()
                        .min_w(ui_rem(160.0))
                        .max_w(ui_rem(380.0))
                        .child(Input::new(search_input)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(8.0))
                        .child(
                            div()
                                .font_family(platform::DEFAULT_MONO_FONT)
                                .text_size(ui_rem(tk::TEXT_BODY))
                                .text_color(theme.text_muted)
                                .child(format!("{matched_count} / {total_count}")),
                        )
                        .when(prov_count > 0, |el| {
                            el.child(with_tooltip(
                                div()
                                    .id("toggle-rule-providers-btn")
                                    .h(ui_rem(tk::CONTROL_H))
                                    .px(ui_rem(10.0))
                                    .rounded(ui_rem(tk::RADIUS))
                                    .bg(if providers_expanded {
                                        theme.control_selection_bg()
                                    } else {
                                        theme.control_bg()
                                    })
                                    .hover(|s| s.bg(theme.control_hover_bg()))
                                    .active(|s| s.opacity(0.84))
                                    .flex()
                                    .items_center()
                                    .gap(ui_rem(5.0))
                                    .cursor_pointer()
                                    .text_size(ui_rem(tk::TEXT_BODY))
                                    .text_color(if providers_expanded {
                                        theme.selection_text()
                                    } else {
                                        theme.text_primary
                                    })
                                    .on_click(move |_, _, cx| {
                                        store_toggle_prov.update(cx, |s, cx| {
                                            s.toggle_rules_providers_expanded(cx);
                                        });
                                    })
                                    .child(format!("{} ({prov_count})", i18n.rules_providers_title))
                                    .child(svg_icon(
                                        if providers_expanded {
                                            "icons/chevron-up.svg"
                                        } else {
                                            "icons/chevron-down.svg"
                                        },
                                        13.0,
                                        if providers_expanded {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        },
                                    )),
                                i18n.rules_toggle_providers_tip,
                                None,
                                theme.tooltip_colors(),
                            ))
                        })
                        .child(with_tooltip(
                            render_loading_secondary_button(
                                "refresh-rules-btn",
                                "icons/refresh-cw.svg",
                                if refreshing_rules {
                                    i18n.rules_refreshing
                                } else {
                                    i18n.rules_refresh
                                },
                                refreshing_rules,
                                reduce_motion,
                                theme,
                                move |_, _, cx| {
                                    store_refresh.update(cx, |s, cx| {
                                        s.refresh_rules_and_providers(cx);
                                    });
                                },
                            ),
                            i18n.rules_refresh_tip,
                            None,
                            theme.tooltip_colors(),
                        )),
                ),
        )
        // Collapsible Horizontal Rule Providers Strip
        .child(
            motion::collapsible(
                "rules-providers-strip-collapse",
                prov_count > 0 && providers_expanded,
                layout.content_w,
                2.0 * layout.pad,
                reduce_motion,
                providers_strip,
            )
            .gap_bottom(tk::GAP_TOOLBAR),
        )
        // Full-width Rules Table
        .child(rules_list)
        .into_any_element()
}
