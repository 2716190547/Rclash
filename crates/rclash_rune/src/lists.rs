//! Keep the full filtered data, mounting only the visible rows.
use super::{
    shell::{color, tk, Page},
    Client,
};
use crate::ui::{card, label, mono_label, motion, segmented, Palette};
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
                tk::TEXT_SMALL
            } else {
                tk::TEXT_BODY
            },
            if header { 500. } else { 400. },
            ink,
        )
        .truncate_fade()
    };
    let mut row = row()
        .items_center()
        .gap(tk::GAP_COMPACT)
        .w_full()
        .child(mono_label(index, tk::TEXT_SMALL, 400., muted).w(if compact { 36. } else { 42. }))
        .child(field(kind).w(if compact { 104. } else { 120. }));
    let contents = if header {
        field(payload)
    } else {
        mono_label(payload, tk::TEXT_BODY, 400., ink).truncate_fade()
    };
    if width < tk::NARROW_PAGE_W {
        return col()
            .w_full()
            .h(tk::RULE_STACKED_ROW_H)
            .px(tk::GAP_TOOLBAR)
            .justify_center()
            .gap(tk::GAP_INLINE)
            .child(row.child(field(proxy).grow(1.).min_w(0.).shrink()))
            .child(contents.w_full());
    }
    row = row
        .h(tk::TABLE_ROW_H)
        .px(tk::GAP_CARD)
        .child(contents.flex_basis(0.).grow(1.).min_w(0.))
        .child(field(proxy).w(if compact { 108. } else { 136. }));
    if width >= 620. {
        row = row.child(field(size).w(56.));
    }
    row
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
                    .font(TextStyle::new(tk::TEXT_LABEL, 600.))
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
            let id = row.record.id.clone();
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

    pub(super) fn diagnostics(&self, width: f32, height: f32) -> El {
        let t = self.strings;
        let s = self.client;
        let p = self.palette;
        let mut body = col().w_full().gap(tk::GAP_TOOLBAR);
        let narrow = width < tk::NARROW_PAGE_W;
        let table_height = (height - if narrow { 156. } else { 112. }).max(6. * tk::TABLE_ROW_H);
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
                    .min_w(0.)
                    .on_edit(|s: &mut Client| &mut s.connection_query);
                let fields = if narrow {
                    col().w_full()
                } else {
                    row().w_full().items_center()
                };
                toolbar =
                    toolbar.child(fields.gap(tk::GAP_COMPACT).child(filter_tabs).child(search));
                let mut controls = row()
                    .w_full()
                    .flex_wrap()
                    .center_y()
                    .gap(tk::GAP_COMPACT)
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
                    controls = controls.child(
                        text(format!("{} {closed_count}", t.connections_closed))
                            .font(TextStyle::new(tk::TEXT_SMALL, 400.))
                            .color(color(p.text_muted)),
                    );
                }
                toolbar = toolbar.child(controls);
                let mut summary = row()
                    .w_full()
                    .center_y()
                    .gap(tk::GAP_COMPACT)
                    .child(
                        text(format!(
                            "↑ {}   ↓ {}   {} {active_count}",
                            format_bytes(s.data.connections.upload_total),
                            format_bytes(s.data.connections.download_total),
                            t.connections_active,
                        ))
                        .shrink()
                        .truncate_fade()
                        .font(TextStyle::new(tk::TEXT_BODY, 400.).mono())
                        .color(color(p.text_muted)),
                    )
                    .child(el().grow(1.));
                if active_count > 0 && !s.data.closing && !s.data.confirm_close_all {
                    summary = summary.child(self.action(
                        "close-all-connections".into(),
                        t.connections_close_all,
                        false,
                        |s| s.data.confirm_close_all = true,
                    ));
                }
                toolbar = toolbar.child(summary);
                if s.data.confirm_close_all {
                    toolbar = toolbar
                        .child(
                            text(t.connections_close_all_tip)
                                .w_full()
                                .color(color(p.text_muted)),
                        )
                        .child(
                            row()
                                .w_full()
                                .gap(tk::GAP_COMPACT)
                                .child(self.action(
                                    "confirm-close-all".into(),
                                    t.connections_close_all,
                                    true,
                                    |s| s.close_connections(None),
                                ))
                                .child(self.action(
                                    "cancel-close-all".into(),
                                    t.cancel,
                                    false,
                                    |s| s.data.confirm_close_all = false,
                                )),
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
                let records = s.data.connection_rows(&s.connection_query.text);
                let count = records.len();
                let keys = records.clone();
                let list = rows.virtual_rows(
                    count,
                    tk::TABLE_ROW_H,
                    move |_: &Client, i| {
                        let row = &keys[i];
                        format!(
                            "connection-{}-{:?}-{}",
                            row.record.id, row.closed_sequence, row.active
                        )
                        .into()
                    },
                    move |s: &Client, i| {
                        let record = &records[i];
                        let key = record.key();
                        let selected = s.data.selected_connection.as_ref() == Some(&key);
                        let next = (!selected).then(|| key.clone());
                        let ink = if selected {
                            p.selection_bg()
                        } else {
                            p.surface
                        };
                        let label = if record.active {
                            record.display_host().to_owned()
                        } else {
                            format!("{}  [{}]", record.display_host(), t.connections_closed)
                        };
                        row()
                            .w_full()
                            .center_y()
                            .h(tk::TABLE_ROW_H)
                            .px(tk::GAP_COMPACT)
                            .gap(tk::GAP_COMPACT)
                            .fill(color(ink))
                            .hover_fill(if selected { color(ink) } else { p.hover_bg() })
                            .role("button")
                            .focusable(true)
                            .press_on_return()
                            .label(label.clone())
                            .on_press(move |s: &mut Client| {
                                s.data.selected_connection = next.clone()
                            })
                            .child(
                                text(label)
                                    .shrink()
                                    .grow(1.)
                                    .truncate_fade()
                                    .font(TextStyle::new(tk::TEXT_BODY, 500.))
                                    .color(color(p.text_primary)),
                            )
                            .child(
                                text(format!(
                                    "↑ {}   ↓ {}",
                                    format_bytes(record.record.upload),
                                    format_bytes(record.record.download)
                                ))
                                .font(TextStyle::new(tk::TEXT_BODY, 400.).mono())
                                .color(color(p.text_muted)),
                            )
                    },
                );
                (list, count, t.connections_empty)
            }
            NavPage::Rules => {
                toolbar = toolbar.child(
                    row()
                        .w_full()
                        .gap(tk::GAP_COMPACT)
                        .child(
                            self.input(&s.rules_query, "rule-filter", t.rules_search_placeholder)
                                .on_edit(|s: &mut Client| &mut s.rules_query),
                        )
                        .child(
                            self.action("reload-rules".into(), t.rules_refresh, false, |s| {
                                s.sync_page()
                            }),
                        ),
                );
                if !s.data.rule_providers.is_empty() {
                    extra = Some(self.providers(ProviderKind::Rule));
                }
                if !narrow {
                    header = Some(
                        rule_row(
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
                        )
                        .border_sides([0., 0., 1., 0.], p.hairline()),
                    );
                }
                if let Some(rule) = &s.data.selected_rule {
                    detail = Some(self.rule_detail(rule));
                }
                let indices =
                    rclash_backend::filter_rules_indices(&s.data.rules, &s.rules_query.text);
                let count = indices.len();
                let keys = indices.clone();
                let list = rows.virtual_rows(
                    count,
                    if narrow {
                        tk::RULE_STACKED_ROW_H
                    } else {
                        tk::TABLE_ROW_H
                    },
                    move |_: &Client, i| format!("rule-{}", keys[i]).into(),
                    move |s: &Client, i| {
                        let Some(rule) = s.data.rules.get(indices[i]) else {
                            return col();
                        };
                        let rule = rule.clone();
                        let selected = s.data.selected_rule.as_ref() == Some(&rule);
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
                                &(indices[i] + 1).to_string(),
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
                );
                (list, count, t.rules_empty)
            }
            _ => unreachable!(),
        };
        body = body.child(toolbar);
        if let Some(extra) = extra {
            body = body.child(extra);
        }
        let mut table = card(p)
            .h(table_height)
            .clip_rounded(tk::RADIUS_CARD)
            .children(header);
        table = if count == 0 {
            table.child(el().grow(1.).center().child(label(
                empty,
                tk::TEXT_LABEL,
                400.,
                color(p.text_muted),
            )))
        } else {
            table.child(
                col()
                    .key(format!("scroll-{:?}", s.page))
                    .w_full()
                    .flex_basis(0.)
                    .grow(1.)
                    .min_h(0.)
                    .shrink()
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(content),
            )
        };
        if s.page != NavPage::Connections {
            if let Some(panel) = detail {
                body = body.child(
                    panel
                        .key("row-detail")
                        .transition(Transition::opacity().combined(Transition::offset(0., -4.))),
                );
            }
            return body.child(table);
        }
        let mut area = row()
            .w_full()
            .h(table_height)
            .child(table.flex_basis(0.).grow(1.).min_w(0.));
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
                .clip_rounded(tk::RADIUS_CARD)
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
