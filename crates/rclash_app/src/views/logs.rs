use gpui::prelude::*;
use gpui::*;
use gpui_component::input::{Input, InputState};
use rclash_core::buffers::LOG_BUFFER_CAP;
use rclash_core::i18n::I18nStrings;
use rclash_core::models::LogLevel;
use std::ops::Range;
use std::sync::Arc;

use crate::platform;
use crate::state::AppStore;
use crate::theme::ThemeColors;
use crate::tokens as tk;
use crate::views::components::{
    render_empty_state, render_page_header, render_primary_button, render_secondary_button,
    render_segment, render_segmented,
};
use crate::views::{card, motion, pill, ui_rem, with_tooltip};

pub fn render_logs(
    store_entity: &Entity<AppStore>,
    search_input: &Entity<InputState>,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    cx: &App,
) -> AnyElement {
    let store = store_entity.read(cx);
    let active_level = store.log_level;
    let reduce_motion = store.preferences.reduce_motion;
    let paused = store.log_paused;
    let copied = store.logs_copied_feedback;
    let entries = Arc::new(store.visible_logs());
    let total_buffered = store.log_buffer.len();
    let count = entries.len();
    let theme_clone = theme.clone();

    let store_pause = store_entity.clone();
    let store_clear = store_entity.clone();
    let store_copy = store_entity.clone();

    let level_idx = match active_level {
        LogLevel::Silent => 0,
        LogLevel::Error => 1,
        LogLevel::Warning => 2,
        LogLevel::Info => 3,
        LogLevel::Debug => 4,
    };

    div()
        .flex_1()
        .min_h_0()
        .p(ui_rem(tk::CONTENT_PAD))
        .flex()
        .flex_col()
        .gap(ui_rem(12.0))
        .child(render_page_header(i18n.nav_logs, None, theme))
        // Top toolbar
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(ui_rem(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(ui_rem(220.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(10.0))
                        // Level segmented control
                        .child(
                            render_segmented(
                                "seg-log-level",
                                Some(level_idx),
                                5,
                                reduce_motion,
                                theme,
                            )
                            .children(
                                [
                                    (LogLevel::Silent, i18n.logs_level_silent),
                                    (LogLevel::Error, i18n.logs_level_error),
                                    (LogLevel::Warning, i18n.logs_level_warning),
                                    (LogLevel::Info, i18n.logs_level_info),
                                    (LogLevel::Debug, i18n.logs_level_debug),
                                ]
                                .into_iter()
                                .map(|(lvl, label)| {
                                    let active = active_level == lvl;
                                    let s_c = store_entity.clone();
                                    render_segment(
                                        format!("log-level-{}", lvl as usize),
                                        label,
                                        active,
                                        theme,
                                        move |_, _, cx| {
                                            s_c.update(cx, |s, cx| s.set_log_level(lvl, cx));
                                        },
                                    )
                                }),
                            ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(ui_rem(140.0))
                                .max_w(ui_rem(240.0))
                                .child(Input::new(search_input)),
                        ),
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
                                .text_size(ui_rem(tk::TEXT_SMALL))
                                .text_color(theme.text_muted)
                                .child(format!("{count} / {total_buffered} ({LOG_BUFFER_CAP})")),
                        )
                        .child(if paused {
                            with_tooltip(
                                render_primary_button(
                                    "logs-pause-btn",
                                    i18n.logs_resume,
                                    theme,
                                    move |_, _, cx| {
                                        store_pause.update(cx, |s, cx| s.toggle_log_pause(cx));
                                    },
                                ),
                                i18n.logs_resume_tip,
                                None,
                                theme.tooltip_colors(),
                            )
                            .into_any_element()
                        } else {
                            with_tooltip(
                                render_secondary_button(
                                    "logs-pause-btn",
                                    i18n.logs_pause,
                                    theme,
                                    move |_, _, cx| {
                                        store_pause.update(cx, |s, cx| s.toggle_log_pause(cx));
                                    },
                                ),
                                i18n.logs_pause_tip,
                                None,
                                theme.tooltip_colors(),
                            )
                            .into_any_element()
                        })
                        .child(if copied {
                            motion::fade_in_value(
                                div().child(render_secondary_button(
                                    "logs-copy-btn",
                                    i18n.logs_copied,
                                    theme,
                                    move |_, _, _| {},
                                )),
                                "logs-copied-anim",
                                reduce_motion,
                            )
                        } else {
                            with_tooltip(
                                render_secondary_button(
                                    "logs-copy-btn",
                                    i18n.logs_copy_redacted,
                                    theme,
                                    move |_, _, cx| {
                                        let text = store_copy.update(cx, |s, cx| {
                                            s.logs_copied_feedback = true;
                                            cx.notify();
                                            s.redacted_visible_logs()
                                        });
                                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                                    },
                                ),
                                i18n.logs_copy_redacted_tip,
                                None,
                                theme.tooltip_colors(),
                            )
                            .into_any_element()
                        })
                        .child(with_tooltip(
                            render_secondary_button(
                                "logs-clear-btn",
                                i18n.logs_clear,
                                theme,
                                move |_, _, cx| {
                                    store_clear.update(cx, |s, cx| s.clear_logs(cx));
                                },
                            ),
                            i18n.logs_clear_tip,
                            None,
                            theme.tooltip_colors(),
                        )),
                ),
        )
        // Log stream
        .child(
            card(theme)
                .w_full()
                .flex_1()
                .min_h_0()
                .p(ui_rem(0.0))
                .overflow_hidden()
                .child(if count == 0 {
                    render_empty_state("icons/terminal.svg", i18n.logs_empty, theme)
                        .into_any_element()
                } else {
                    let entries_c = entries.clone();
                    uniform_list(
                        "logs-virtual-list",
                        count,
                        move |range: Range<usize>, _window, _cx| {
                            range
                                .map(|ix| {
                                    let entry = &entries_c[ix];
                                    let (l_bg, l_fg) = match entry.level {
                                        LogLevel::Error => (
                                            theme_clone.health_error.opacity(0.15),
                                            theme_clone.health_error,
                                        ),
                                        LogLevel::Warning => (
                                            theme_clone.health_reconnecting.opacity(0.15),
                                            theme_clone.health_reconnecting,
                                        ),
                                        LogLevel::Info => (
                                            theme_clone.control_selection_bg(),
                                            theme_clone.accent,
                                        ),
                                        _ => (theme_clone.control_bg(), theme_clone.text_muted),
                                    };
                                    div()
                                        .w_full()
                                        .h(ui_rem(28.0))
                                        .px(ui_rem(12.0))
                                        .border_b_1()
                                        .border_color(theme_clone.hairline())
                                        .flex()
                                        .items_center()
                                        .gap(ui_rem(10.0))
                                        .child(pill(
                                            l_bg,
                                            l_fg,
                                            entry.level.as_mihomo_str().to_uppercase(),
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .font_family(platform::DEFAULT_MONO_FONT)
                                                .text_size(ui_rem(tk::TEXT_BODY))
                                                .text_color(theme_clone.text_primary)
                                                .truncate()
                                                .child(entry.payload.clone()),
                                        )
                                        .into_any_element()
                                })
                                .collect()
                        },
                    )
                    .size_full()
                    .into_any_element()
                }),
        )
        .into_any_element()
}
