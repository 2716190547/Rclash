//! Keep the full filtered data, mounting only the visible rows.
use super::{
    shell::{color, tk, Page},
    Client,
};
use crate::{
    icons,
    ui::{
        alpha, badge, button, card, emit_connection_row_key, emit_prefixed_hex_key, icon_button,
        icon_el, label, loading_button, mono_label, motion, press_feel, segmented, ButtonKind,
        Palette,
    },
};
use rclash_core::{
    formatting::{format_bytes, format_speed},
    models::{
        ConnectionKey, ConnectionRow, ConnectionSortColumn, ConnectionStatusFilter, RuleEntry,
        SortDirection,
    },
    navigation::NavPage,
};
use rclash_state::ProviderKind;
use rune::{
    col, el, row, text, Color, Curve, Easing, El, GrowthSpec, ScrollSpec, TextStyle, Transition,
};

fn rule_row(p: Palette, width: f32, fields: [&str; 5], header: bool) -> El {
    let [index, kind, payload, proxy, size] = fields;
    let compact = width < tk::BOTTOM_NAV_BREAKPOINT;
    let muted = color(p.text_muted);
    let ink = if header { muted } else { color(p.text_primary) };
    let field = |value: &str| {
        label(
            value,
            if header {
                p.sizes.text_small
            } else {
                p.sizes.text_body
            },
            if header { 500. } else { 400. },
            ink,
        )
        .truncate_fade()
    };
    let kind_cell = if header {
        field(kind)
    } else {
        badge(p, kind, p.control_bg(), color(p.text_primary))
    };
    let proxy_cell = if header {
        field(proxy)
    } else {
        let (bg, fg) = if proxy.eq_ignore_ascii_case("DIRECT") {
            (
                alpha(p.colors.route_direct, 0.14),
                color(p.colors.route_direct),
            )
        } else if proxy.eq_ignore_ascii_case("REJECT") {
            (
                alpha(p.colors.route_reject, 0.14),
                color(p.colors.route_reject),
            )
        } else {
            (color(p.selection_bg()), color(p.colors.route_proxy))
        };
        badge(p, proxy, bg, fg)
    };
    let contents = if header {
        field(payload)
    } else {
        mono_label(payload, p.sizes.text_body, 400., ink).truncate_fade()
    };
    if width < tk::NARROW_PAGE_W {
        return col()
            .w_full()
            .h(tk::RULE_STACKED_ROW_H)
            .px(tk::GAP_TOOLBAR)
            .justify_center()
            .gap(tk::GAP_INLINE)
            .border_sides([0., 0., 1., 0.], p.hairline())
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(tk::GAP_COMPACT)
                    .child(mono_label(index, p.sizes.text_small, 400., muted))
                    .child(kind_cell)
                    .child(el().flex_basis(0.).grow(1.))
                    .child(proxy_cell),
            )
            .child(contents.w_full());
    }
    let mut line = row()
        .items_center()
        .gap(tk::GAP_COMPACT)
        .w_full()
        .h(p.sizes.table_row_h)
        .px(tk::GAP_CARD)
        .border_sides([0., 0., 1., 0.], p.hairline())
        .child(
            mono_label(index, p.sizes.text_small, 400., muted).w(if compact { 36. } else { 42. }),
        )
        .child(
            row()
                .w(if compact { 104. } else { 120. })
                .clip_x()
                .items_center()
                .child(kind_cell),
        )
        .child(contents.flex_basis(0.).grow(1.).min_w(0.))
        .child(
            row()
                .w(if compact { 108. } else { 136. })
                .clip_x()
                .items_center()
                .child(proxy_cell),
        );
    if width >= 620. {
        line = line.child(
            row()
                .w(56.)
                .justify_end()
                .child(mono_label(size, p.sizes.text_small, 400., muted).truncate_fade()),
        );
    }
    line
}

impl Page<'_> {
    fn detail_panel(&self) -> El {
        card(self.palette)
            .padding(tk::GAP_COMPACT)
            .gap(tk::GAP_INLINE)
    }

    fn detail_header(
        &self,
        key: String,
        title: impl Into<String>,
        dismiss: impl Fn(&mut Client) + 'static,
    ) -> El {
        row()
            .w_full()
            .center_y()
            .gap(tk::GAP_COMPACT)
            .child(
                text(title.into())
                    .shrink()
                    .truncate_fade()
                    .font(TextStyle::new(self.palette.sizes.text_label, 600.))
                    .color(color(self.palette.text_primary)),
            )
            .child(el().grow(1.))
            .child(self.action(
                format!("dismiss-{key}"),
                self.strings.cancel,
                false,
                dismiss,
            ))
    }

    fn connection_detail(&self, row: &ConnectionRow) -> El {
        let t = self.strings;
        let key = row.key();
        let title = if row.active {
            t.connections_detail_title
        } else {
            t.connections_closed
        };
        let mut panel = self
            .detail_panel()
            .child(
                self.detail_header(format!("connection-{}", key.id), title, |s| {
                    s.data.selected_connection = None
                }),
            )
            .child(self.line(t.connections_col_host, row.display_host()));
        let process = row.process_label();
        if !process.is_empty() {
            panel = panel.child(self.line(t.connections_detail_process, process));
        }
        let source = row.source_label();
        if !source.is_empty() {
            panel = panel.child(self.line(t.connections_detail_source, source));
        }
        let destination = row.destination_label();
        if !destination.is_empty() {
            panel = panel.child(self.line(t.connections_detail_destination, destination));
        }
        let rule = if row.record.rule_payload.is_empty() {
            row.record.rule.to_string()
        } else {
            format!("{} ({})", row.record.rule, row.record.rule_payload)
        };
        if !rule.is_empty() {
            panel = panel.child(self.line(t.connections_detail_rule_payload, rule));
        }
        if !row.record.chains.is_empty() {
            let chain = row
                .record
                .chains
                .iter()
                .rev()
                .map(|name| name.as_str())
                .collect::<Vec<_>>()
                .join(" → ");
            panel = panel.child(self.line(t.connections_detail_chain, chain));
        }
        panel = panel.child(self.line(
            format!(
                "{} / {}",
                t.connections_col_upload, t.connections_col_download
            ),
            format!(
                "↑ {} ({})   ↓ {} ({})",
                format_bytes(row.record.upload),
                format_speed(row.upload_speed),
                format_bytes(row.record.download),
                format_speed(row.download_speed)
            ),
        ));
        if row.active && !self.client.data.closing {
            let id = row.record.id.to_string();
            panel = panel.child(self.action(
                format!("close-connection-{}", row.record.id),
                t.connections_close_one,
                false,
                move |s| s.close_connections(Some(id.clone())),
            ));
        }
        panel.h_full().scroll(ScrollSpec {
            stick_bottom: false,
        })
    }

    fn missing_connection_detail(&self, key: &ConnectionKey) -> El {
        let t = self.strings;
        self.detail_panel()
            .child(self.detail_header(
                format!("connection-{}", key.id),
                t.connections_closed,
                |s| s.data.selected_connection = None,
            ))
            .child(
                text(format!("{}  {}", t.connections_closed, key.id))
                    .w_full()
                    .truncate_fade()
                    .color(color(self.palette.text_muted)),
            )
    }

    fn rule_detail(&self, rule: &RuleEntry) -> El {
        let t = self.strings;
        let mut panel = self
            .detail_panel()
            .child(self.detail_header(
                format!("rule-{}-{}", rule.rule_type, rule.proxy),
                rule.rule_type.to_string(),
                |s| s.data.selected_rule = None,
            ))
            .child(self.line(t.rules_col_type, rule.rule_type.to_string()))
            .child(self.line(t.rules_col_payload, rule.payload.to_string()))
            .child(self.line(t.rules_col_proxy, rule.proxy.to_string()));
        if let Some(size) = rule.size.filter(|size| *size >= 0) {
            panel = panel.child(self.line(t.rules_col_size, size.to_string()));
        }
        panel
    }

    fn rule_providers_strip(&self, width: f32, height: f32) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let providers = &s.data.rule_providers;
        if providers.is_empty() || !s.data.rules_expanded {
            return el();
        }
        let cols = if width >= 960.0 {
            4
        } else if width >= 720.0 {
            3
        } else if width >= 460.0 {
            2
        } else {
            1
        };
        let mut grid = el().w_full().equal_columns(cols).gap(8.0);
        for prov in providers {
            let busy = s
                .data
                .refreshing
                .contains(&(ProviderKind::Rule, prov.name.clone()));
            let target = prov.name.clone();
            let refresh = if busy {
                el().size(24.0, 24.0)
                    .radius(p.sizes.radius)
                    .continuous_corners()
                    .fill(p.control_bg())
                    .center()
                    .child(crate::ui::spinning_icon(
                        format!("rule-prov-spin-{}", prov.name),
                        &icons::REFRESH,
                        12.5,
                        color(p.accent),
                    ))
            } else {
                icon_button(
                    format!("refresh-rule-prov-{}", prov.name),
                    &icons::REFRESH,
                    t.rules_provider_refresh_tip,
                    24.0,
                    12.5,
                    color(p.text_primary),
                    p,
                )
                .fill(p.control_bg())
                .on_press(move |s: &mut Client| {
                    s.refresh_provider(ProviderKind::Rule, target.clone())
                })
            };
            let name = prov.name.clone();
            grid = grid.child(
                row()
                    .min_w(0.0)
                    .px(10.0)
                    .py(7.0)
                    .items_center()
                    .justify_between()
                    .gap(8.0)
                    .radius(p.sizes.radius)
                    .continuous_corners()
                    .fill(color(p.bg))
                    .border(1.0, p.hairline())
                    .child(
                        col()
                            .key(format!("inspect-rule-provider-{name}"))
                            .role("button")
                            .label(name.clone())
                            .focusable(true)
                            .press_on_return()
                            .hover_fill(p.control_hover_bg())
                            .on_press(move |s: &mut Client| s.open_rule_provider(name.clone()))
                            .flex_basis(0.0)
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                label(
                                    prov.name.clone(),
                                    p.sizes.text_body,
                                    500.0,
                                    color(p.text_primary),
                                )
                                .truncate_fade(),
                            )
                            .child(
                                mono_label(
                                    format!(
                                        "{} · {} · {}",
                                        prov.behavior, prov.vehicle_type, prov.rule_count
                                    ),
                                    p.sizes.text_small,
                                    400.0,
                                    color(p.text_muted),
                                )
                                .truncate_fade(),
                            ),
                    )
                    .child(refresh),
            );
        }
        card(p)
            .key("rules-providers-scroll")
            .w_full()
            .max_h((height * 0.4).max(tk::RULE_STACKED_ROW_H + tk::GAP_TOOLBAR))
            .shrink()
            .min_h(0.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(col().w_full().padding(tk::GAP_COMPACT).child(grid))
    }

    pub(super) fn diagnostics(&self, width: f32, height: f32) -> El {
        let t = self.strings;
        let s = self.client;
        let p = self.palette;
        let mut body = col()
            .w_full()
            .flex_basis(0.0)
            .grow(1.0)
            .min_h(0.0)
            .gap(tk::GAP_TOOLBAR);
        let narrow = width < tk::NARROW_PAGE_W;
        let wide_conn = width >= 720.0;
        let mut header = None;
        let mut toolbar = col().w_full().gap(tk::GAP_COMPACT);
        let mut extra = None;
        let mut detail = None;
        let rows = col()
            .key(format!("rows-{:?}", s.page))
            .w_full()
            .growth(GrowthSpec::default());
        let (content, count, empty) = match s.page {
            NavPage::Connections => {
                let filter = s.data.filter;
                let active_count = s.data.connections.active_count();
                let closed_count = s.data.connections.closed_count();
                let sort_column = s
                    .data
                    .sort
                    .map(|(column, _)| column)
                    .unwrap_or(ConnectionSortColumn::Start);
                let sort_label = match sort_column {
                    ConnectionSortColumn::Host => t.connections_col_host,
                    ConnectionSortColumn::Network => t.connections_col_network,
                    ConnectionSortColumn::Chain => t.connections_col_chain,
                    ConnectionSortColumn::Rule => t.connections_col_rule,
                    ConnectionSortColumn::Upload => t.connections_col_upload,
                    ConnectionSortColumn::Download => t.connections_col_download,
                    ConnectionSortColumn::Speed => t.connections_col_speed,
                    ConnectionSortColumn::Start => t.connections_col_start,
                };
                let descending = !matches!(s.data.sort, Some((_, SortDirection::Ascending)));
                let filter_tabs = segmented::<Client, ConnectionStatusFilter>(
                    "connection-filters",
                    filter,
                    [
                        (
                            "connections-filter-active",
                            ConnectionStatusFilter::Active,
                            t.connections_active,
                        ),
                        (
                            "connections-filter-closed",
                            ConnectionStatusFilter::Closed,
                            t.connections_closed,
                        ),
                        (
                            "connections-filter-all",
                            ConnectionStatusFilter::All,
                            t.connections_all,
                        ),
                    ],
                    narrow,
                    p,
                    |s, filter| s.data.set_filter(filter),
                );
                let search = self
                    .input(
                        &s.connection_query,
                        "connection-filter",
                        t.connections_search_placeholder,
                    )
                    .min_w(140.0)
                    .on_edit(|s: &mut Client| &mut s.connection_query);
                let search = if narrow { search } else { search.max_w(280.0) };
                let left_bar = if narrow {
                    col().w_full().gap(tk::GAP_COMPACT)
                } else {
                    row()
                        .flex_basis(0.0)
                        .grow(1.0)
                        .min_w(220.0)
                        .flex_wrap()
                        .items_center()
                        .gap(tk::GAP_COMPACT)
                }
                .child(filter_tabs)
                .child(search);
                let mut right_bar = row()
                    .flex_wrap()
                    .items_center()
                    .gap(tk::GAP_COMPACT)
                    .child(
                        mono_label(
                            format!(
                                "↑ {}   ↓ {}   {} {active_count}",
                                format_bytes(s.data.connections.upload_total),
                                format_bytes(s.data.connections.download_total),
                                t.connections_active,
                            ),
                            p.sizes.text_body,
                            400.,
                            color(p.text_muted),
                        )
                        .truncate_fade(),
                    )
                    .child(self.action(
                        "connections-sort-column".into(),
                        sort_label,
                        s.data.sort.is_some(),
                        |s| s.data.cycle_sort_column(),
                    ))
                    .child(self.action(
                        "connections-sort-direction".into(),
                        if descending { "↓" } else { "↑" },
                        s.data.sort.is_some(),
                        |s| s.data.toggle_sort_direction(),
                    ));
                if closed_count > 0 {
                    right_bar = right_bar.child(label(
                        format!("{} {closed_count}", t.connections_closed),
                        p.sizes.text_small,
                        400.,
                        color(p.text_muted),
                    ));
                }
                if active_count > 0 && !s.data.closing && !s.data.confirm_close_all {
                    right_bar = right_bar.child(
                        button::<Client>(
                            "close-all-connections",
                            None,
                            t.connections_close_all,
                            p.sizes.control_h,
                            ButtonKind::Danger,
                            p,
                            |s| s.data.confirm_close_all = true,
                        )
                        .help(t.connections_close_all_tip),
                    );
                }
                toolbar = toolbar.child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(tk::GAP_COMPACT)
                        .child(left_bar)
                        .child(right_bar),
                );
                if s.data.confirm_close_all {
                    toolbar = toolbar.child(
                        row()
                            .w_full()
                            .flex_wrap()
                            .items_center()
                            .gap(tk::GAP_COMPACT)
                            .child(
                                label(
                                    t.connections_close_all_tip,
                                    p.sizes.text_body,
                                    400.,
                                    color(p.text_muted),
                                )
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap(),
                            )
                            .child(self.action(
                                "confirm-close-all".into(),
                                t.connections_close_all,
                                true,
                                |s| s.close_connections(None),
                            ))
                            .child(
                                self.action("cancel-close-all".into(), t.cancel, false, |s| {
                                    s.data.confirm_close_all = false
                                }),
                            ),
                    );
                }
                if wide_conn {
                    header = Some(
                        row()
                            .w_full()
                            .h(p.sizes.table_row_h)
                            .px(tk::GAP_CARD)
                            .items_center()
                            .gap(tk::GAP_COMPACT)
                            .border_sides([0., 0., 1., 0.], p.hairline())
                            .child(
                                label(
                                    t.connections_col_host,
                                    p.sizes.text_small,
                                    500.,
                                    color(p.text_muted),
                                )
                                .flex_basis(0.)
                                .grow(1.)
                                .min_w(0.),
                            )
                            .child(
                                label(
                                    t.connections_col_network,
                                    p.sizes.text_small,
                                    500.,
                                    color(p.text_muted),
                                )
                                .w(56.),
                            )
                            .child(
                                label(
                                    t.connections_col_chain,
                                    p.sizes.text_small,
                                    500.,
                                    color(p.text_muted),
                                )
                                .w(136.),
                            )
                            .child(
                                label(
                                    t.connections_col_upload,
                                    p.sizes.text_small,
                                    500.,
                                    color(p.text_muted),
                                )
                                .w(76.),
                            )
                            .child(
                                label(
                                    t.connections_col_download,
                                    p.sizes.text_small,
                                    500.,
                                    color(p.text_muted),
                                )
                                .w(76.),
                            )
                            .child(
                                label(
                                    t.connections_col_speed,
                                    p.sizes.text_small,
                                    500.,
                                    color(p.text_muted),
                                )
                                .w(88.),
                            ),
                    );
                }
                if let Some(selected) = &s.data.selected_connection {
                    detail = Some(
                        s.data
                            .connections
                            .selected_row(selected)
                            .map(|row| self.connection_detail(row))
                            .unwrap_or_else(|| self.missing_connection_detail(selected)),
                    );
                }
                let (keys, rows_version) = s.data.connection_keys(&s.connection_query.text);
                let count = keys.len();
                let row_keys = keys.clone();
                let list = rows
                    .virtual_rows_key_with(
                        count,
                        p.sizes.table_row_h,
                        move |_: &Client, i, emit| emit_connection_row_key(&row_keys[i], emit),
                        move |s: &Client, i| {
                            let key = &keys[i];
                            let Some(record) = s.data.connections.row_for_key(key) else {
                                return el();
                            };
                            let selected = s.data.selected_connection.as_ref() == Some(key);
                            let next = (!selected).then(|| key.clone());
                            let ink = if selected {
                                p.selection_bg()
                            } else {
                                p.surface
                            };
                            let host = if record.active {
                                record.display_host().to_owned()
                            } else {
                                format!("{}  [{}]", record.display_host(), t.connections_closed)
                            };
                            let mut line = row()
                                .w_full()
                                .center_y()
                                .h(p.sizes.table_row_h)
                                .px(if wide_conn {
                                    tk::GAP_CARD
                                } else {
                                    tk::GAP_COMPACT
                                })
                                .gap(tk::GAP_COMPACT)
                                .fill(color(ink))
                                .hover_fill(if selected { color(ink) } else { p.hover_bg() })
                                .border_sides([0., 0., 1., 0.], p.hairline())
                                .role("button")
                                .focusable(true)
                                .press_on_return()
                                .label(host.clone())
                                .on_press(move |s: &mut Client| {
                                    s.data.selected_connection = next.clone()
                                });
                            if wide_conn {
                                let proc_name = record.record.metadata.process.as_str();
                                let mut host_cell = row()
                                    .flex_basis(0.)
                                    .grow(1.)
                                    .min_w(0.)
                                    .clip_x()
                                    .items_center()
                                    .gap(tk::TITLE_GAP)
                                    .child(
                                        label(host, p.sizes.text_body, 400., color(p.text_primary))
                                            .shrink()
                                            .truncate_fade(),
                                    );
                                if !proc_name.is_empty() {
                                    host_cell = host_cell.child(badge(
                                        p,
                                        proc_name,
                                        p.control_bg(),
                                        color(p.text_muted),
                                    ));
                                }
                                let chain = record
                                    .record
                                    .chains
                                    .iter()
                                    .rev()
                                    .map(|name| name.as_str())
                                    .collect::<Vec<_>>()
                                    .join(" → ");
                                let total_speed = record.total_speed();
                                line = line
                                    .child(host_cell)
                                    .child(row().w(56.).items_center().child(badge(
                                        p,
                                        record.record.metadata.network.to_ascii_uppercase(),
                                        p.control_bg(),
                                        color(p.text_muted),
                                    )))
                                    .child(
                                        label(
                                            chain,
                                            p.sizes.text_body,
                                            400.,
                                            color(p.text_primary),
                                        )
                                        .w(136.)
                                        .truncate_fade(),
                                    )
                                    .child(
                                        mono_label(
                                            format_bytes(record.record.upload),
                                            p.sizes.text_body,
                                            400.,
                                            color(p.text_primary),
                                        )
                                        .w(76.),
                                    )
                                    .child(
                                        mono_label(
                                            format_bytes(record.record.download),
                                            p.sizes.text_body,
                                            400.,
                                            color(p.text_primary),
                                        )
                                        .w(76.),
                                    )
                                    .child(
                                        mono_label(
                                            format_speed(total_speed),
                                            p.sizes.text_body,
                                            400.,
                                            if total_speed > 0 {
                                                color(p.accent)
                                            } else {
                                                color(p.text_muted)
                                            },
                                        )
                                        .w(88.),
                                    );
                            } else {
                                line = line
                                    .child(
                                        label(host, p.sizes.text_body, 500., color(p.text_primary))
                                            .shrink()
                                            .grow(1.)
                                            .truncate_fade(),
                                    )
                                    .child(mono_label(
                                        format!(
                                            "↑ {}   ↓ {}",
                                            format_bytes(record.record.upload),
                                            format_bytes(record.record.download)
                                        ),
                                        p.sizes.text_body,
                                        400.,
                                        color(p.text_muted),
                                    ));
                            }
                            line
                        },
                    )
                    .virtual_rows_version(rows_version)
                    .virtual_overscan(0.5, 0.25);
                (list, count, t.connections_empty)
            }
            NavPage::Rules => {
                let (indices, rows_version) = s.data.rule_indices(&s.rules_query.text);
                let count = indices.count();
                let total_count = s.data.visible_rules().len();
                let prov_count = s.data.rule_providers.len();
                let mut right_bar = row().flex_wrap().items_center().gap(8.0).child(mono_label(
                    format!("{count} / {total_count}"),
                    p.sizes.text_body,
                    400.,
                    color(p.text_muted),
                ));
                if prov_count > 0 {
                    let expanded = s.data.rules_expanded;
                    right_bar = right_bar.child(
                        press_feel(
                            row()
                                .key("toggle-rule-providers-btn")
                                .role("button")
                                .focusable(true)
                                .label(format!("{} ({prov_count})", t.rules_providers_title))
                                .help(t.rules_toggle_providers_tip)
                                .h(p.sizes.control_h)
                                .px(10.0)
                                .gap(5.0)
                                .items_center()
                                .radius(p.sizes.radius)
                                .continuous_corners()
                                .fill(if expanded {
                                    color(p.selection_bg())
                                } else {
                                    p.control_bg()
                                })
                                .hover_fill(p.control_hover_bg())
                                .child(label(
                                    format!("{} ({prov_count})", t.rules_providers_title),
                                    p.sizes.text_body,
                                    500.,
                                    if expanded {
                                        p.selection_text()
                                    } else {
                                        color(p.text_primary)
                                    },
                                ))
                                .child(icon_el(
                                    if expanded {
                                        &icons::CHEVRON_UP
                                    } else {
                                        &icons::CHEVRON_DOWN
                                    },
                                    13.0,
                                    if expanded {
                                        color(p.accent)
                                    } else {
                                        color(p.text_muted)
                                    },
                                )),
                        )
                        .on_press(|s: &mut Client| {
                            s.close_rule_provider();
                            s.data.rules_expanded = !s.data.rules_expanded;
                        }),
                    );
                }
                let refreshing_rules = s.data.rules_refreshing;
                right_bar = right_bar.child(
                    loading_button::<Client>(
                        "reload-rules",
                        &icons::REFRESH,
                        &icons::REFRESH,
                        if refreshing_rules {
                            t.rules_refreshing
                        } else {
                            t.rules_refresh
                        },
                        p.sizes.control_h,
                        ButtonKind::Secondary,
                        refreshing_rules,
                        p,
                        Client::sync_page,
                    )
                    .help(t.rules_refresh_tip),
                );
                toolbar = toolbar.child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(tk::GAP_COMPACT)
                        .child(
                            self.input(&s.rules_query, "rule-filter", t.rules_search_placeholder)
                                .min_w(160.0)
                                .max_w(380.0)
                                .on_edit(|s: &mut Client| &mut s.rules_query),
                        )
                        .child(right_bar),
                );
                if let Some(view) = &s.data.provider_view {
                    let title = if view.loading {
                        format!("{} · {}", view.name, t.home_exit_loading)
                    } else {
                        view.name.clone()
                    };
                    toolbar = toolbar.child(self.detail_header(
                        "provider".into(),
                        title,
                        Client::close_rule_provider,
                    ));
                    if view.references_only && !view.loading {
                        toolbar = toolbar.child(
                            label(
                                t.rules_references_only,
                                p.sizes.text_small,
                                400.,
                                color(p.text_muted),
                            )
                            .w_full()
                            .wrap(),
                        );
                    }
                } else if prov_count > 0 && s.data.rules_expanded {
                    extra = Some(self.rule_providers_strip(width, height));
                }
                if !narrow {
                    header = Some(rule_row(
                        p,
                        width,
                        [
                            "#",
                            t.rules_col_type,
                            t.rules_col_payload,
                            t.rules_col_proxy,
                            t.rules_col_size,
                        ],
                        true,
                    ));
                }
                if let Some(rule) = &s.data.selected_rule {
                    detail = Some(self.rule_detail(rule));
                }
                let keys = indices.clone();
                let list = rows
                    .virtual_rows_key_with(
                        count,
                        if narrow {
                            tk::RULE_STACKED_ROW_H
                        } else {
                            p.sizes.table_row_h
                        },
                        move |_: &Client, index, emit| {
                            emit_prefixed_hex_key('r', keys.source(index), emit)
                        },
                        move |s: &Client, i| {
                            let source = indices.source(i);
                            let Some(rule) = s.data.visible_rules().get(source) else {
                                return col();
                            };
                            let selected = s.data.selected_rule.as_ref() == Some(rule);
                            let next = (!selected).then(|| rule.clone());
                            let ink = if selected {
                                p.selection_bg()
                            } else {
                                p.surface
                            };
                            let size = rule
                                .size
                                .filter(|n| *n > 0)
                                .map_or_else(|| "—".to_owned(), |n| n.to_string());
                            let description =
                                format!("{} · {} → {}", rule.rule_type, rule.payload, rule.proxy);
                            rule_row(
                                p,
                                width,
                                [
                                    &(source + 1).to_string(),
                                    rule.rule_type.as_str(),
                                    rule.payload.as_str(),
                                    rule.proxy.as_str(),
                                    &size,
                                ],
                                false,
                            )
                            .fill(color(ink))
                            .hover_fill(if selected { color(ink) } else { p.hover_bg() })
                            .role("button")
                            .focusable(true)
                            .press_on_return()
                            .label(description.clone())
                            .help(description)
                            .on_press(move |s: &mut Client| s.data.selected_rule = next.clone())
                        },
                    )
                    .virtual_rows_version(rows_version)
                    .virtual_overscan(0.5, 0.25);
                (
                    list,
                    count,
                    if s.data.provider_view.as_ref().is_some_and(|v| v.loading) {
                        t.home_exit_loading
                    } else {
                        t.rules_empty
                    },
                )
            }
            _ => unreachable!(),
        };
        body = body.child(toolbar);
        if let Some(extra) = extra {
            body = body.child(extra);
        }
        let table = card(p)
            .flex_basis(0.0)
            .grow(1.0)
            .min_h(0.0)
            .clip_rounded(p.sizes.radius_card)
            .children(header);
        let rows = if count == 0 {
            el().key(if s.page == NavPage::Connections {
                format!("empty-Connections-{:?}", s.data.filter)
            } else {
                format!("empty-{:?}", s.page)
            })
            .grow(1.)
            .center()
            .child(label(empty, p.sizes.text_label, 400., color(p.text_muted)))
        } else {
            col()
                .key(if s.page == NavPage::Connections {
                    format!("scroll-Connections-{:?}", s.data.filter)
                } else if let Some(view) = &s.data.provider_view {
                    format!("scroll-provider-{}", view.name)
                } else {
                    format!("scroll-{:?}", s.page)
                })
                .w_full()
                .flex_basis(0.)
                .grow(1.)
                .min_h(0.)
                .shrink()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(content)
        };
        let table = table.child(crate::ui::tab_body(rows));
        if s.page != NavPage::Connections {
            if let Some(panel) = detail {
                body = body.child(panel.key("row-detail").transition(Transition::asymmetric(
                    Transition::opacity().combined(Transition::offset(0., -4.)),
                    Transition::none(),
                )));
            }
            return body.child(table);
        }
        let mut area = row()
            .w_full()
            .flex_basis(0.0)
            .grow(1.0)
            .min_h(0.0)
            .child(table.flex_basis(0.).grow(1.).min_w(0.).h_full());
        if width >= tk::CONNECTION_DRAWER_INLINE_W {
            let open = detail.is_some();
            let size = tk::connection_drawer_width(width);
            let drawer = col()
                .key("connection-drawer")
                .h_full()
                .clip_x()
                .animated_width(
                    if open { size + tk::GAP_TOOLBAR } else { 0. },
                    motion::REFLOW,
                )
                .children(detail.map(|panel| {
                    col()
                        .w(size + tk::GAP_TOOLBAR)
                        .pl(tk::GAP_TOOLBAR)
                        .h_full()
                        .child(panel)
                        .transition(Transition::opacity())
                }));
            area = area.child(drawer);
        } else if let Some(panel) = detail {
            let overlay = row()
                .key("connection-overlay")
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .clip_rounded(p.sizes.radius_card)
                .fill(Color::srgba_u8(0, 0, 0, 46))
                .transition(Transition::opacity())
                .child(
                    el().grow(1.)
                        .h_full()
                        .on_press(|s: &mut Client| s.data.selected_connection = None),
                )
                .child(
                    col()
                        .w(tk::CONNECTION_DRAWER_MAX_W)
                        .shrink()
                        .h_full()
                        .padding(tk::GAP_COMPACT)
                        .transition(Transition::offset(24., 0.).combined(Transition::opacity()))
                        .transition_motion(motion::slide(), Curve::tween(0.15, Easing::EASE_IN))
                        .child(panel),
                );
            area = area.child(overlay);
        }
        body.child(area)
    }
}
