use crate::{
    diagnostics::LogRows,
    icons,
    shell::{tk, Page},
    ui::{
        self, badge, button_base, card, color, icon_button, label, mono_label, motion, press_feel,
        segmented, ButtonKind, Palette,
    },
    Client,
};
use rclash_core::{
    buffers::{redact_secrets_cow, LOG_BUFFER_CAP},
    models::{LogEntry, LogLevel},
    theme::readable,
};
use rune::{col, el, row, El, GrowthSpec, ScrollSpec};
use std::sync::Arc;

impl Page<'_> {
    pub(super) fn logs(&self, width: f32, header_width: f32) -> (El, El) {
        let s = self.client;
        let p = self.palette;
        let t = self.strings;
        let buffer = s.data.paused.as_ref().unwrap_or(&s.data.logs);
        let (entries, rows_version) = s
            .data
            .visible_logs(s.preferences.managed_log_level, &s.logs_query.text);
        let count = mono_label(
            format!("{} / {} ({LOG_BUFFER_CAP})", entries.len(), buffer.len()),
            p.sizes.text_small,
            500.,
            color(p.text_muted),
        );
        let wide = width >= tk::BOTTOM_NAV_BREAKPOINT;
        let mut actions = row().items_center().gap(tk::GAP_COMPACT);
        let mut filters = row().w_full().items_center().gap(tk::GAP_COMPACT);
        let mut body = col()
            .w_full()
            .flex_basis(0.)
            .grow(1.)
            .min_h(0.)
            .gap(tk::GAP_TOOLBAR);
        let levels = [
            ("logs-silent", LogLevel::Silent, t.logs_level_silent),
            ("logs-error", LogLevel::Error, t.logs_level_error),
            ("logs-warning", LogLevel::Warning, t.logs_level_warning),
            ("logs-info", LogLevel::Info, t.logs_level_info),
            ("logs-debug", LogLevel::Debug, t.logs_level_debug),
        ];
        let level = s.preferences.managed_log_level;
        let search = self
            .input(&s.logs_query, "log-filter", t.logs_search_placeholder)
            .on_edit(|s: &mut Client| &mut s.logs_query);
        if wide {
            actions = actions.child(count);
            filters = filters
                .child(
                    segmented("log-level", level, levels, true, p, Client::set_log_level).w(400.),
                )
                .child(search);
        } else {
            let picker = self.picker(
                "log-level",
                t.profiles_log_level,
                level,
                levels.map(|(_, level, title)| (level, title)),
                Client::set_log_level,
            );
            body = body.child(filters.justify_between().child(picker).child(count));
            filters = row().w_full().child(search);
        }
        body = body.child(filters);
        actions = actions
            .child(self.log_actions(entries.clone(), header_width < tk::LOG_ACTION_LABELS_W));
        if let Some(err) = &s.data.error {
            body = body.child(
                label(err, p.sizes.text_body, 500., p.destructive_text())
                    .w_full()
                    .truncate_fade()
                    .help(err.clone()),
            );
        }
        if let Some(entry) = &s.data.selected_log {
            body = body.child(self.log_detail(entry));
        }
        let table = card(p)
            .padding(tk::GAP_COMPACT)
            .clip_rounded(p.sizes.radius_card)
            .flex_basis(0.)
            .grow(1.)
            .min_h(p.sizes.table_row_h * 3.);
        let rows = if entries.is_empty() {
            el().key(format!("logs-empty-{level:?}"))
                .grow(1.)
                .center()
                .child(ui::empty_state(&icons::TERMINAL, t.logs_empty, "", None, p))
        } else {
            let keys = entries.clone();
            let list = col()
                .key("rows-Logs")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows_key_with(
                    entries.len(),
                    p.sizes.table_row_h,
                    move |_: &Client, i, emit| {
                        ui::emit_prefixed_hex_key('l', Arc::as_ptr(&keys[i]) as usize, emit)
                    },
                    move |s: &Client, i| log_row(s, &entries[i], p),
                )
                .virtual_rows_version(rows_version)
                .virtual_overscan(0.5, 0.25);
            col()
                .key(format!("scroll-Logs-{level:?}"))
                .w_full()
                .flex_basis(0.)
                .grow(1.)
                .min_h(0.)
                .shrink()
                .scroll(ScrollSpec {
                    stick_bottom: s.data.paused.is_none(),
                })
                .child(list)
        };
        let table = table.child(ui::tab_body(rows));
        (body.child(table), actions)
    }

    fn log_actions(&self, entries: LogRows, compact: bool) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let paused = s.data.paused.is_some();
        let control = |key, icon, title: &'static str, tip: &'static str, kind, enabled| {
            let base = if compact {
                let style = ui::button_style(p, kind);
                ui::icon_button_base(key, title)
                    .size(p.sizes.control_h, p.sizes.control_h)
                    .radius(p.sizes.radius)
                    .center()
                    .fill(style.bg)
                    .child(ui::icon_el(icon, p.sizes.text_section, style.fg))
            } else {
                button_base(key, Some(icon), title, p.sizes.control_h, kind, p)
            }
            .help(tip);
            if enabled {
                press_feel(base)
            } else {
                base.disabled(true).opacity(0.45)
            }
        };
        let secondary = ButtonKind::Secondary;
        let pause = if paused {
            control(
                "logs-toggle-pause",
                &icons::PLAY,
                t.logs_resume,
                t.logs_resume_tip,
                ButtonKind::Primary,
                true,
            )
        } else {
            control(
                "logs-toggle-pause",
                &icons::PAUSE,
                t.logs_pause,
                t.logs_pause_tip,
                secondary,
                true,
            )
        }
        .on_press(|s: &mut Client| s.data.toggle_log_pause());
        let (icon, title, kind) = match s.data.log_copy_feedback {
            Some((true, _)) => (&icons::CHECK, t.logs_copied, ButtonKind::Tinted),
            Some((false, _)) => (&icons::ALERT_TRIANGLE, t.status_error, ButtonKind::Danger),
            None => (&icons::COPY, t.logs_copy_redacted, secondary),
        };
        let mut copy = control(
            "logs-copy",
            icon,
            title,
            t.logs_copy_redacted_tip,
            kind,
            !entries.is_empty(),
        );
        if !entries.is_empty() {
            copy = copy.on_press(move |_: &mut Client, tx: &mut rune::Tx| {
                tx.copy_then(copy_text(&entries), |s: &mut Client, result, tx| {
                    let until = tx.clock() + 1.5;
                    s.data.log_copy_feedback = Some((result.is_ok(), until));
                    tx.wake_at(until);
                });
            });
        }
        let can_clear =
            !s.data.logs.is_empty() || s.data.paused.as_ref().is_some_and(|logs| !logs.is_empty());
        let mut clear = control(
            "clear-logs",
            &icons::TRASH,
            t.logs_clear,
            t.logs_clear_tip,
            secondary,
            can_clear,
        );
        if can_clear {
            clear = clear.on_press(|s: &mut Client| s.data.clear_logs());
        }
        row()
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(pause)
            .child(copy)
            .child(clear)
    }

    fn log_detail(&self, entry: &LogEntry) -> El {
        let p = self.palette;
        card(p)
            .key("log-detail")
            .transition(ui::content_fade_transition())
            .transition_motion(motion::content_enter(), rune::Curve::Instant)
            .padding(tk::GAP_COMPACT)
            .gap(tk::GAP_INLINE)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(level_badge(entry.level, p))
                    .child(
                        icon_button(
                            "dismiss-log",
                            &icons::CLOSE,
                            self.strings.cancel,
                            p.sizes.control_h,
                            p.sizes.text_nav,
                            color(p.text_muted),
                            p,
                        )
                        .on_press(|s: &mut Client| s.data.selected_log = None),
                    ),
            )
            .child(
                col()
                    .w_full()
                    .max_h(p.sizes.table_row_h * 3.)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(
                        mono_label(
                            &entry.payload,
                            p.sizes.text_body,
                            400.,
                            color(p.text_primary),
                        )
                        .w_full()
                        .wrap(),
                    ),
            )
    }
}

fn copy_text(entries: &LogRows) -> String {
    let capacity = entries
        .iter()
        .map(|e| e.level.as_mihomo_str().len() + e.payload.len() + 4)
        .sum();
    let mut text = String::with_capacity(capacity);
    for entry in entries.iter() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push('[');
        text.extend(entry.level.as_mihomo_str().chars().map(|c| c.to_ascii_uppercase()));
        text.push_str("] ");
        text.push_str(&redact_secrets_cow(&entry.payload));
    }
    text
}

#[test]
fn copy_preserves_order_and_masks_sensitive_text_even_for_raw_entries() {
    let entries = Arc::new(
        [(LogLevel::Info, "节点"), (LogLevel::Warning, "Bearer sample")]
            .map(|(level, payload)| Arc::new(LogEntry {
                level,
                payload: payload.into(),
                ..Default::default()
            }))
            .into(),
    );
    assert_eq!(copy_text(&entries), "[INFO] 节点\n[WARNING] Bearer [REDACTED]");
}

fn level_badge(level: LogLevel, p: Palette) -> El {
    let ink = match level {
        LogLevel::Error => p.colors.health_error,
        LogLevel::Warning => p.colors.health_reconnecting,
        LogLevel::Info => p.accent,
        _ => p.text_muted,
    };
    let bg = ink.over(p.surface, 0.13);
    badge(
        p,
        level.as_mihomo_str().to_uppercase(),
        color(bg),
        color(readable(ink, &[bg], 4.5)),
    )
}

fn log_row(s: &Client, entry: &Arc<LogEntry>, p: Palette) -> El {
    let selected = s
        .data
        .selected_log
        .as_ref()
        .is_some_and(|sel| Arc::ptr_eq(sel, entry));
    let next = (!selected).then(|| entry.clone());
    let bg = color(if selected {
        p.selection_bg()
    } else {
        p.surface
    });
    row()
        .w_full()
        .h(p.sizes.table_row_h)
        .px(tk::GAP_INLINE)
        .items_center()
        .gap(tk::GAP_COMPACT)
        .fill(bg)
        .hover_fill(if selected { bg } else { p.hover_bg() })
        .border_sides([0., 0., 1., 0.], p.hairline())
        .role("button")
        .focusable(true)
        .press_on_return()
        .label(format!(
            "{} · {}",
            entry.level.as_mihomo_str(),
            entry.payload
        ))
        .on_press(move |s: &mut Client| s.data.selected_log = next.clone())
        .child(row().w(tk::LOG_LEVEL_W).child(level_badge(entry.level, p)))
        .child(
            mono_label(
                &entry.payload,
                p.sizes.text_body,
                400.,
                color(p.text_primary),
            )
            .flex_basis(0.)
            .grow(1.)
            .shrink()
            .min_w(0.)
            .truncate_fade(),
        )
}
