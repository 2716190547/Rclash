//! Keep the full filtered data, mounting only the visible rows.
use super::{
    shell::{color, tk, Page},
    Client,
};
use rclash_core::{formatting::format_bytes, models::ConnectionStatusFilter, navigation::NavPage};
use rclash_state::ProviderKind;
use rune::{col, row, text, El, GrowthSpec, ScrollSpec, TextStyle};
use std::sync::Arc;

impl Page<'_> {
    pub(super) fn diagnostics(&self) -> El {
        let t = self.strings;
        let s = self.client;
        let p = self.palette;
        let mut body = col().w_full().grow(1.).shrink().gap(tk::GAP_COMPACT);
        let mut toolbar = row().w_full().center_y().gap(tk::GAP_COMPACT);
        let rows = col()
            .key(format!("rows-{:?}", s.page))
            .w_full()
            .growth(GrowthSpec::default());
        let (content, count, empty) = match s.page {
            NavPage::Connections => {
                toolbar = toolbar.child(
                    self.input(
                        &s.connection_query,
                        "connection-filter",
                        t.connections_search_placeholder,
                    )
                    .on_edit(|s: &mut Client| &mut s.connection_query),
                );
                let records = Arc::new(s.data.connections.filter_and_sort(
                    ConnectionStatusFilter::Active,
                    &s.connection_query.text,
                    &[],
                ));
                if let Some(selected) = &s.data.selected_connection {
                    let details = if let Some(entry) = s.data.connections.active_row(selected) {
                        format!(
                            "{}   {}   ↑ {}   ↓ {}   {}",
                            entry.display_host(),
                            entry.record.metadata.network,
                            format_bytes(entry.record.upload),
                            format_bytes(entry.record.download),
                            entry
                                .record
                                .chains
                                .iter()
                                .map(|v| v.as_str())
                                .collect::<Vec<_>>()
                                .join(" → ")
                        )
                    } else {
                        format!("{}   {}", t.connections_closed, selected)
                    };
                    body = body.child(self.line(t.connections_detail_title, details));
                }
                let count = records.len();
                let keys = records.clone();
                let list = rows.virtual_rows(
                    count,
                    tk::TABLE_ROW_H,
                    move |_: &Client, i| keys[i].record.id.clone().into(),
                    move |s: &Client, i| {
                        let record = &records[i];
                        let id = record.record.id.clone();
                        let selected = s.data.selected_connection.as_ref() == Some(&id);
                        let ink = if selected {
                            p.accent.over(p.surface, 0.15)
                        } else {
                            p.surface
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
                            .label(record.display_host().to_owned())
                            .on_press(move |s: &mut Client| {
                                s.data.selected_connection = (!selected).then(|| id.clone())
                            })
                            .child(
                                text(record.display_host().to_owned())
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
                toolbar = toolbar
                    .child(
                        self.input(&s.rules_query, "rule-filter", t.rules_search_placeholder)
                            .on_edit(|s: &mut Client| &mut s.rules_query),
                    )
                    .child(
                        self.action("reload-rules".into(), t.rules_refresh, false, |s| {
                            s.sync_page()
                        }),
                    );
                body = body.child(self.providers(ProviderKind::Rule));
                let indices =
                    rclash_backend::filter_rules_indices(&s.data.rules, &s.rules_query.text);
                let count = indices.len();
                let list = rows.virtual_rows(
                    count,
                    tk::TABLE_ROW_H,
                    |_: &Client, i| format!("rule-{i}").into(),
                    move |s: &Client, i| {
                        let Some(rule) = s.data.rules.get(indices[i]) else {
                            return col();
                        };
                        text(format!(
                            "{}   {}   →   {}",
                            rule.rule_type, rule.payload, rule.proxy
                        ))
                        .h(tk::TABLE_ROW_H)
                        .truncate_fade()
                        .font(TextStyle::new(tk::TEXT_LABEL, 400.))
                        .color(color(p.text_primary))
                    },
                );
                (list, count, t.rules_empty)
            }
            NavPage::Logs => {
                toolbar = toolbar
                    .child(
                        self.input(&s.logs_query, "log-filter", t.logs_search_placeholder)
                            .on_edit(|s: &mut Client| &mut s.logs_query),
                    )
                    .child(self.action("clear-logs".into(), t.logs_clear, false, |s| {
                        s.data.logs.clear()
                    }));
                let entries = s
                    .data
                    .logs
                    .filtered(s.preferences.managed_log_level, &s.logs_query.text);
                let count = entries.len();
                let list = rows.virtual_rows(
                    count,
                    tk::TABLE_ROW_H,
                    |_: &Client, i| format!("log-{i}").into(),
                    move |_: &Client, i| {
                        let entry = &entries[i];
                        text(format!(
                            "{}   {}",
                            entry.level.as_mihomo_str(),
                            entry.payload
                        ))
                        .h(tk::TABLE_ROW_H)
                        .truncate_fade()
                        .font(TextStyle::new(tk::TEXT_BODY, 400.).mono())
                        .color(color(p.text_primary))
                    },
                );
                (list, count, t.logs_empty)
            }
            _ => unreachable!(),
        };
        body = body.child(toolbar);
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
                        stick_bottom: s.page == NavPage::Logs,
                    })
                    .child(content),
            )
        }
    }
}
