//! Keep the full filtered data, mounting only the visible rows.
use super::{
    shell::{color, tk, Page},
    Client,
};
use rclash_core::{
    formatting::{format_bytes, format_speed},
    models::{
        ConnectionKey, ConnectionRow, ConnectionSortColumn, ConnectionStatusFilter, LogEntry,
        LogLevel, RuleEntry, SortDirection,
    },
    navigation::NavPage,
};
use rclash_state::ProviderKind;
use rune::{col, el, row, text, El, GrowthSpec, ScrollSpec, TextStyle};
use std::sync::Arc;

impl Page<'_> {
    fn detail_panel(&self) -> El {
        col()
            .w_full()
            .padding(tk::GAP_COMPACT)
            .gap(tk::GAP_INLINE)
            .radius(tk::RADIUS_CARD)
            .fill(color(self.palette.surface))
            .border(1., color(self.palette.border))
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
        panel.h(tk::TABLE_ROW_H * 6.).scroll(ScrollSpec {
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

    fn log_detail(&self, entry: &Arc<LogEntry>) -> El {
        let t = self.strings;
        let level = entry.level.as_mihomo_str().to_uppercase();
        self.detail_panel()
            .child(
                self.detail_header(format!("log-{}", entry.timestamp_secs), level, |s| {
                    s.data.selected_log = None
                }),
            )
            .child(
                text(entry.payload.clone())
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(tk::TEXT_BODY, 400.).mono())
                    .color(color(self.palette.text_primary)),
            )
            .child(
                self.action("close-log-detail".into(), t.cancel, false, |s| {
                    s.data.selected_log = None
                }),
            )
            .h(tk::TABLE_ROW_H * 4.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
    }
}

impl Page<'_> {
    pub(super) fn diagnostics(&self) -> El {
        let t = self.strings;
        let s = self.client;
        let p = self.palette;
        let mut body = col().w_full().grow(1.).shrink().gap(tk::GAP_COMPACT);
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
                let mut controls = row()
                    .w_full()
                    .center_y()
                    .gap(tk::GAP_COMPACT)
                    .child(self.action(
                        "connections-filter-active".into(),
                        t.connections_active,
                        filter == ConnectionStatusFilter::Active,
                        |s| s.data.set_filter(ConnectionStatusFilter::Active),
                    ))
                    .child(self.action(
                        "connections-filter-closed".into(),
                        t.connections_closed,
                        filter == ConnectionStatusFilter::Closed,
                        |s| s.data.set_filter(ConnectionStatusFilter::Closed),
                    ))
                    .child(self.action(
                        "connections-filter-all".into(),
                        t.connections_all,
                        filter == ConnectionStatusFilter::All,
                        |s| s.data.set_filter(ConnectionStatusFilter::All),
                    ))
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
                toolbar = toolbar
                    .child(
                        row().w_full().gap(tk::GAP_COMPACT).child(
                            self.input(
                                &s.connection_query,
                                "connection-filter",
                                t.connections_search_placeholder,
                            )
                            .on_edit(|s: &mut Client| &mut s.connection_query),
                        ),
                    )
                    .child(controls);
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
                            p.accent.over(p.surface, 0.15)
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
                extra = Some(self.providers(ProviderKind::Rule));
                if let Some(rule) = &s.data.selected_rule {
                    detail = Some(self.rule_detail(rule));
                }
                let indices =
                    rclash_backend::filter_rules_indices(&s.data.rules, &s.rules_query.text);
                let count = indices.len();
                let keys = indices.clone();
                let list = rows.virtual_rows(
                    count,
                    tk::TABLE_ROW_H,
                    move |_: &Client, i| format!("rule-{}", keys[i]).into(),
                    move |s: &Client, i| {
                        let Some(rule) = s.data.rules.get(indices[i]) else {
                            return col();
                        };
                        let rule = rule.clone();
                        let selected = s.data.selected_rule.as_ref() == Some(&rule);
                        let next = (!selected).then(|| rule.clone());
                        let ink = if selected {
                            p.accent.over(p.surface, 0.15)
                        } else {
                            p.surface
                        };
                        let label =
                            format!("{}   {}   →   {}", rule.rule_type, rule.payload, rule.proxy);
                        row()
                            .w_full()
                            .center_y()
                            .h(tk::TABLE_ROW_H)
                            .px(tk::GAP_COMPACT)
                            .fill(color(ink))
                            .role("button")
                            .focusable(true)
                            .press_on_return()
                            .label(label.clone())
                            .on_press(move |s: &mut Client| s.data.selected_rule = next.clone())
                            .child(
                                text(label)
                                    .w_full()
                                    .truncate_fade()
                                    .font(TextStyle::new(tk::TEXT_LABEL, 400.))
                                    .color(color(p.text_primary)),
                            )
                    },
                );
                (list, count, t.rules_empty)
            }
            NavPage::Logs => {
                let paused = s.data.paused.is_some();
                let level_label = match s.preferences.managed_log_level {
                    LogLevel::Silent => t.logs_level_silent,
                    LogLevel::Error => t.logs_level_error,
                    LogLevel::Warning => t.logs_level_warning,
                    LogLevel::Info => t.logs_level_info,
                    LogLevel::Debug => t.logs_level_debug,
                };
                toolbar = toolbar
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(tk::GAP_COMPACT)
                            .child(
                                text(t.profiles_log_level)
                                    .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                                    .color(color(p.text_muted)),
                            )
                            .child(self.action(
                                "log-level".into(),
                                level_label,
                                s.preferences.managed_log_level != LogLevel::Info,
                                |s| s.cycle_log_level(),
                            )),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(tk::GAP_COMPACT)
                            .child(
                                self.input(&s.logs_query, "log-filter", t.logs_search_placeholder)
                                    .on_edit(|s: &mut Client| &mut s.logs_query),
                            )
                            .child(self.action(
                                "logs-toggle-pause".into(),
                                if paused { t.logs_resume } else { t.logs_pause },
                                paused,
                                |s| {
                                    let level = s.preferences.managed_log_level;
                                    s.data.toggle_log_pause(level);
                                },
                            ))
                            .child(self.action("clear-logs".into(), t.logs_clear, false, |s| {
                                s.data.clear_logs()
                            })),
                    );
                let entries = s
                    .data
                    .paused
                    .as_ref()
                    .unwrap_or(&s.data.logs)
                    .filtered(s.preferences.managed_log_level, &s.logs_query.text);
                if let Some(entry) = &s.data.selected_log {
                    detail = Some(self.log_detail(entry));
                }
                let count = entries.len();
                let records = entries.clone();
                let keys = entries;
                let list = rows.virtual_rows(
                    count,
                    tk::TABLE_ROW_H,
                    move |_: &Client, i| format!("log-{:p}", Arc::as_ptr(&keys[i])).into(),
                    move |s: &Client, i| {
                        let entry = records[i].clone();
                        let selected = s
                            .data
                            .selected_log
                            .as_ref()
                            .is_some_and(|selected| Arc::ptr_eq(selected, &entry));
                        let next = (!selected).then(|| entry.clone());
                        let ink = if selected {
                            p.accent.over(p.surface, 0.15)
                        } else {
                            p.surface
                        };
                        let label = format!("{}   {}", entry.level.as_mihomo_str(), entry.payload);
                        row()
                            .w_full()
                            .center_y()
                            .h(tk::TABLE_ROW_H)
                            .px(tk::GAP_COMPACT)
                            .fill(color(ink))
                            .role("button")
                            .focusable(true)
                            .press_on_return()
                            .label(entry.payload.to_string())
                            .on_press(move |s: &mut Client| s.data.selected_log = next.clone())
                            .child(
                                text(label)
                                    .w_full()
                                    .truncate_fade()
                                    .font(TextStyle::new(tk::TEXT_BODY, 400.).mono())
                                    .color(color(p.text_primary)),
                            )
                    },
                );
                (list, count, t.logs_empty)
            }
            _ => unreachable!(),
        };
        body = body.child(toolbar);
        if let Some(extra) = extra {
            body = body.child(extra);
        }
        if let Some(detail) = detail {
            body = body.child(detail);
        }
        if count == 0 {
            body.child(text(empty).color(color(p.text_muted)))
        } else {
            body.child(
                col()
                    .key(format!("scroll-{:?}", s.page))
                    .w_full()
                    .grow(1.)
                    .shrink()
                    .scroll(ScrollSpec {
                        stick_bottom: s.page == NavPage::Logs && s.data.paused.is_none(),
                    })
                    .child(content),
            )
        }
    }
}
