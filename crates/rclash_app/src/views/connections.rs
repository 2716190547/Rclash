use gpui::prelude::*;
use gpui::*;
use gpui_component::input::{Input, InputState};
use gpui_component::table::{Column, ColumnSort, DataTable, TableDelegate, TableState};
use rclash_core::formatting::{format_bytes, format_speed};
use rclash_core::i18n::I18nStrings;
use rclash_core::models::{
    ConnectionRow, ConnectionSortColumn, ConnectionStatusFilter, SortDirection,
};

use crate::platform;
use crate::state::AppStore;
use crate::theme::ThemeColors;
use crate::tokens as tk;
use crate::views::components::{
    render_destructive_button, render_empty_state, render_page_header, render_segment,
    render_segmented,
};
use crate::views::{card, motion, pill, svg_icon, ui_rem, with_tooltip};

pub struct ConnectionsTableDelegate {
    locale: &'static I18nStrings,
    pub columns: Vec<Column>,
    pub theme: ThemeColors,
    pub store: Entity<AppStore>,
}

impl ConnectionsTableDelegate {
    pub fn new(store: Entity<AppStore>, theme: ThemeColors, i18n: &'static I18nStrings) -> Self {
        Self {
            locale: i18n,
            columns: Self::build_columns(i18n),
            theme,
            store,
        }
    }

    pub fn build_columns(i18n: &'static I18nStrings) -> Vec<Column> {
        vec![
            Column::new("host", i18n.connections_col_host)
                .width(220.0)
                .sortable(),
            Column::new("network", i18n.connections_col_network)
                .width(74.0)
                .sortable(),
            Column::new("chain", i18n.connections_col_chain)
                .width(170.0)
                .sortable(),
            Column::new("rule", i18n.connections_col_rule)
                .width(160.0)
                .sortable(),
            Column::new("upload", i18n.connections_col_upload)
                .width(88.0)
                .text_right()
                .sortable(),
            Column::new("download", i18n.connections_col_download)
                .width(88.0)
                .text_right()
                .sortable(),
            Column::new("speed", i18n.connections_col_speed)
                .width(112.0)
                .text_right()
                .sortable(),
            Column::new("start", i18n.connections_col_start)
                .width(96.0)
                .text_right()
                .sortable(),
        ]
    }

    pub fn sync_from_store(&mut self, theme: ThemeColors, i18n: &'static I18nStrings) {
        self.theme = theme;
        if std::ptr::eq(self.locale, i18n) {
            return;
        }
        self.locale = i18n;
        let updated = Self::build_columns(i18n);
        for (col, next) in self.columns.iter_mut().zip(updated.into_iter()) {
            col.name = next.name;
        }
    }

    fn key_to_sort_col(key: &str) -> Option<ConnectionSortColumn> {
        match key {
            "host" => Some(ConnectionSortColumn::Host),
            "network" => Some(ConnectionSortColumn::Network),
            "chain" => Some(ConnectionSortColumn::Chain),
            "rule" => Some(ConnectionSortColumn::Rule),
            "upload" => Some(ConnectionSortColumn::Upload),
            "download" => Some(ConnectionSortColumn::Download),
            "speed" => Some(ConnectionSortColumn::Speed),
            "start" => Some(ConnectionSortColumn::Start),
            _ => None,
        }
    }

    fn to_sort_dir(sort: ColumnSort) -> Option<SortDirection> {
        match sort {
            ColumnSort::Ascending => Some(SortDirection::Ascending),
            ColumnSort::Descending => Some(SortDirection::Descending),
            ColumnSort::Default => None,
        }
    }
}

impl TableDelegate for ConnectionsTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, cx: &App) -> usize {
        self.store.read(cx).connections_rows.len()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> Column {
        self.columns[col_ix].clone()
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        if let Some(col) = self.columns.get(col_ix) {
            if let Some(sort_col) = Self::key_to_sort_col(col.key.as_ref()) {
                let specs = Self::to_sort_dir(sort)
                    .map(|d| vec![(sort_col, d)])
                    .unwrap_or_default();
                let store = self.store.clone();
                store.update(cx, |s, cx| {
                    s.set_connections_sort(specs, cx);
                });
            }
        }
    }

    fn perform_multi_sort(
        &mut self,
        columns: &[(SharedString, ColumnSort)],
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        let specs: Vec<(ConnectionSortColumn, SortDirection)> = columns
            .iter()
            .filter_map(|(k, s)| {
                let col = Self::key_to_sort_col(k.as_ref())?;
                let dir = Self::to_sort_dir(*s)?;
                Some((col, dir))
            })
            .collect();
        let store = self.store.clone();
        store.update(cx, |s, cx| {
            s.set_connections_sort(specs, cx);
        });
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(row) = self.store.read(cx).connections_rows.get(row_ix) else {
            return div().into_any_element();
        };
        let theme = &self.theme;
        match col_ix {
            0 => {
                let host = row.display_host();
                let proc_name = row.record.metadata.process.as_str();
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(ui_rem(tk::TITLE_GAP))
                    .overflow_hidden()
                    .child(with_tooltip(
                        div()
                            .id(("connection-host", row_ix))
                            .min_w_0()
                            .text_size(ui_rem(tk::TEXT_BODY))
                            .text_color(theme.text_primary)
                            .truncate()
                            .child(SharedString::from(host)),
                        host,
                        None,
                        theme.tooltip_colors(),
                    ))
                    .when(!proc_name.is_empty(), |el| {
                        el.child(with_tooltip(
                            pill(theme.control_bg(), theme.text_muted, proc_name)
                                .id(("connection-process", row_ix))
                                .flex_shrink_0()
                                .max_w(relative(0.40))
                                .truncate(),
                            proc_name,
                            None,
                            theme.tooltip_colors(),
                        ))
                    })
                    .into_any_element()
            }
            1 => div()
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .child(pill(
                    theme.control_bg(),
                    theme.text_muted,
                    row.record.metadata.network.to_ascii_uppercase(),
                ))
                .into_any_element(),
            2 => {
                let mut chain = String::new();
                for (index, name) in row.record.chains.iter().rev().enumerate() {
                    if index > 0 {
                        chain.push_str(" → ");
                    }
                    chain.push_str(name);
                }
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .text_color(theme.text_primary)
                    .truncate()
                    .child(chain)
                    .into_any_element()
            }
            3 => {
                let rule_label = if row.record.rule_payload.is_empty() {
                    SharedString::from(row.record.rule.as_str())
                } else {
                    SharedString::from(format!("{}({})", row.record.rule, row.record.rule_payload))
                };
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .text_color(theme.text_muted)
                    .truncate()
                    .child(rule_label)
                    .into_any_element()
            }
            4 => mono_right(theme.text_primary, format_bytes(row.record.upload)),
            5 => mono_right(theme.text_primary, format_bytes(row.record.download)),
            6 => mono_right(
                if row.total_speed() > 0 {
                    theme.accent
                } else {
                    theme.text_muted
                },
                format_speed(row.total_speed()),
            ),
            7 => {
                let start_short = short_timestamp(&row.record.start);
                mono_right(theme.text_muted, start_short)
            }
            _ => div().into_any_element(),
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, cx: &App) -> Option<SharedString> {
        let row = self.store.read(cx).connections_rows.get(row_ix)?;
        Some(match col_ix {
            0 => row.display_host().into(),
            1 => row.record.metadata.network.as_str().into(),
            2 => row.record.chains.join(" -> ").into(),
            3 => row.record.rule.as_str().into(),
            4 => format_bytes(row.record.upload).into(),
            5 => format_bytes(row.record.download).into(),
            6 => format_speed(row.total_speed()).into(),
            7 => short_timestamp(&row.record.start).into(),
            _ => SharedString::default(),
        })
    }
}

fn mono_right(color: Hsla, text: String) -> AnyElement {
    div()
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_end()
        .font_family(platform::DEFAULT_MONO_FONT)
        .text_size(ui_rem(tk::TEXT_BODY))
        .text_color(color)
        .child(text)
        .into_any_element()
}

fn short_timestamp(ts: &str) -> String {
    if let Some((_, time_part)) = ts.split_once('T') {
        time_part.chars().take(8).collect()
    } else {
        ts.chars().take(8).collect()
    }
}

pub fn render_connections(
    store_entity: &Entity<AppStore>,
    search_input: &Entity<InputState>,
    table_state: &Entity<TableState<ConnectionsTableDelegate>>,
    layout: super::PageLayout,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    cx: &mut App,
) -> AnyElement {
    let store = store_entity.read(cx);
    let filter = store.connections_status_filter;
    let reduce_motion = store.preferences.reduce_motion;
    let layout_w = layout.width;
    let inline_drawer = layout_w >= 760.0;
    let drawer_w = if inline_drawer {
        (layout_w * 0.34).clamp(260.0, 320.0)
    } else {
        ((layout_w - 2.0 * (layout.pad + tk::GAP_COMPACT)) * store.preferences.clamped_zoom())
            .min(320.0)
    };
    let active_count = store.connections_tracker.active_count();
    let closed_count = store.connections_tracker.closed_count();
    let total_up = store.connections_tracker.upload_total;
    let total_down = store.connections_tracker.download_total;
    let selected_row = store.selected_connection_id.as_ref().and_then(|id| {
        store
            .connections_rows
            .iter()
            .find(|r| &r.record.id == id)
            .cloned()
    });
    let is_empty = store.connections_rows.is_empty();

    table_state.update(cx, |ts, cx| {
        ts.delegate_mut().sync_from_store(theme.clone(), i18n);
        ts.refresh(cx);
    });

    let store_close_all = store_entity.clone();

    let filter_idx = match filter {
        ConnectionStatusFilter::Active => 0,
        ConnectionStatusFilter::Closed => 1,
        ConnectionStatusFilter::All => 2,
    };

    div()
        .flex_1()
        .min_h_0()
        .p(ui_rem(layout.pad))
        .flex()
        .flex_col()
        .gap(ui_rem(tk::GAP_TOOLBAR))
        .child(render_page_header(i18n.nav_connections, None, theme))
        // Top Toolbar
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(ui_rem(tk::GAP_COMPACT))
                .child(
                    div()
                        .flex_1()
                        .min_w(ui_rem(220.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(tk::GAP_COMPACT))
                        // Segmented status filter
                        .child(
                            render_segmented(
                                "seg-conn-filter",
                                Some(filter_idx),
                                3,
                                reduce_motion,
                                theme,
                            )
                            .when(layout.narrow, |el| el.w_full())
                            .children(
                                [
                                    (
                                        ConnectionStatusFilter::Active,
                                        format!("{} ({active_count})", i18n.connections_active),
                                    ),
                                    (
                                        ConnectionStatusFilter::Closed,
                                        format!("{} ({closed_count})", i18n.connections_closed),
                                    ),
                                    (
                                        ConnectionStatusFilter::All,
                                        i18n.connections_all.to_string(),
                                    ),
                                ]
                                .into_iter()
                                .map(|(f, label)| {
                                    let active = filter == f;
                                    let s_c = store_entity.clone();
                                    let segment = render_segment(
                                        format!("conn-filter-{}", f as usize),
                                        label.clone(),
                                        active,
                                        theme,
                                        move |_, _, cx| {
                                            s_c.update(cx, |s, cx| {
                                                s.set_connections_filter(f, cx);
                                            });
                                        },
                                    );
                                    layout.fit_segment(segment, label, theme)
                                }),
                            ),
                        )
                        // Search input
                        .child(
                            div()
                                .flex_1()
                                .min_w(ui_rem(140.0))
                                .when(!layout.narrow, |el| el.max_w(ui_rem(280.0)))
                                .child(Input::new(search_input)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(ui_rem(tk::GAP_COMPACT))
                        .child(
                            div()
                                .font_family(platform::DEFAULT_MONO_FONT)
                                .text_size(ui_rem(tk::TEXT_BODY))
                                .text_color(theme.text_muted)
                                .child(format!(
                                    "↑ {}   ↓ {}",
                                    format_bytes(total_up),
                                    format_bytes(total_down)
                                )),
                        )
                        .child(with_tooltip(
                            render_destructive_button(
                                "close-all-connections",
                                i18n.connections_close_all,
                                theme,
                                move |_, _, cx| {
                                    store_close_all.update(cx, |s, cx| s.close_all_connections(cx));
                                },
                            ),
                            i18n.connections_close_all_tip,
                            None,
                            theme.tooltip_colors(),
                        )),
                ),
        )
        // Table + Responsive Detail Drawer (inline on wide, overlay on compact)
        .child({
            let drawer = selected_row.as_ref().map(|row| {
                render_detail_drawer(store_entity, row, layout, theme, i18n).into_any_element()
            });
            let table_card = card(theme)
                .flex_1()
                .min_w_0()
                .h_full()
                .p(ui_rem(0.0))
                .overflow_hidden()
                .child(if is_empty {
                    render_empty_state("icons/activity.svg", i18n.connections_empty, theme)
                        .into_any_element()
                } else {
                    DataTable::new(table_state)
                        .stripe(true)
                        .bordered(false)
                        .into_any_element()
                });

            if inline_drawer {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(table_card)
                    .child(motion::smooth_width(
                        "conn-detail-drawer",
                        drawer.is_some(),
                        drawer_w,
                        12.0,
                        reduce_motion,
                        drawer,
                    ))
                    .into_any_element()
            } else {
                let s_backdrop = store_entity.clone();
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(table_card)
                    .when_some(drawer, |el, drawer_el| {
                        el.child(
                            div()
                                .id("conn-drawer-backdrop")
                                .absolute()
                                .inset_0()
                                .bg(black().opacity(0.18))
                                .flex()
                                .justify_end()
                                .p(ui_rem(tk::GAP_COMPACT))
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    s_backdrop.update(cx, |s, cx| {
                                        s.select_connection(None, cx);
                                    });
                                })
                                .child(
                                    div()
                                        .w(px(drawer_w))
                                        .h_full()
                                        .shadow_lg()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation();
                                        })
                                        .child(drawer_el),
                                ),
                        )
                    })
                    .into_any_element()
            }
        })
        .into_any_element()
}

fn render_detail_drawer(
    store_entity: &Entity<AppStore>,
    row: &ConnectionRow,
    layout: super::PageLayout,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
) -> Div {
    let store_close_drawer = store_entity.clone();
    let store_close_conn = store_entity.clone();
    let conn_id = row.record.id.clone();

    let source = if row.record.metadata.source_ip.is_empty() {
        "—".to_string()
    } else {
        format!(
            "{}:{}",
            row.record.metadata.source_ip, row.record.metadata.source_port
        )
    };
    let dest = if row.record.metadata.destination_ip.is_empty() {
        row.record.metadata.remote_destination.to_string()
    } else {
        format!(
            "{}:{}",
            row.record.metadata.destination_ip, row.record.metadata.destination_port
        )
    };
    let process = if row.record.metadata.process_path.is_empty() {
        row.record.metadata.process.to_string()
    } else {
        format!(
            "{} ({})",
            row.record.metadata.process, row.record.metadata.process_path
        )
    };

    layout
        .card(theme)
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .justify_between()
        .gap(ui_rem(12.0))
        .child(
            div()
                .id("conn-drawer-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(ui_rem(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(ui_rem(tk::TEXT_LABEL))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child(i18n.connections_detail_title),
                        )
                        .child(with_tooltip(
                            div()
                                .id("close-conn-drawer")
                                .size(ui_rem(24.0))
                                .rounded(ui_rem(tk::RADIUS))
                                .hover(|s| s.bg(theme.hover_bg()))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    store_close_drawer.update(cx, |s, cx| {
                                        s.select_connection(None, cx);
                                    });
                                })
                                .child(svg_icon("icons/x.svg", 13.0, theme.text_muted)),
                            i18n.connections_close_drawer_tip,
                            None,
                            theme.tooltip_colors(),
                        )),
                )
                .child(detail_field(
                    theme,
                    i18n.connections_col_host,
                    row.display_host().to_string(),
                ))
                .child(detail_field(
                    theme,
                    i18n.connections_detail_process,
                    if process.is_empty() {
                        "—".into()
                    } else {
                        process
                    },
                ))
                .child(detail_field(theme, i18n.connections_detail_source, source))
                .child(detail_field(
                    theme,
                    i18n.connections_detail_destination,
                    if dest.is_empty() { "—".into() } else { dest },
                ))
                .child(detail_field(
                    theme,
                    i18n.connections_detail_rule_payload,
                    format!("{} {}", row.record.rule, row.record.rule_payload),
                ))
                .child(detail_field(
                    theme,
                    i18n.connections_detail_chain,
                    row.record.chains.join(" ← "),
                ))
                .child(detail_field(
                    theme,
                    i18n.connections_col_upload,
                    format!(
                        "{} ({})",
                        format_bytes(row.record.upload),
                        format_speed(row.upload_speed)
                    ),
                ))
                .child(detail_field(
                    theme,
                    i18n.connections_col_download,
                    format!(
                        "{} ({})",
                        format_bytes(row.record.download),
                        format_speed(row.download_speed)
                    ),
                )),
        )
        .when(row.active, |el| {
            el.child(with_tooltip(
                div()
                    .id("close-single-connection")
                    .h(ui_rem(tk::CONTROL_H))
                    .w_full()
                    .rounded(ui_rem(tk::RADIUS))
                    .bg(theme.route_reject)
                    .text_color(white())
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .font_weight(FontWeight::MEDIUM)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        store_close_conn.update(cx, |s, cx| {
                            s.close_connection(conn_id.clone(), cx);
                        });
                    })
                    .child(i18n.connections_close_one),
                i18n.connections_close_one_tip,
                None,
                theme.tooltip_colors(),
            ))
        })
}

fn detail_field(theme: &ThemeColors, label: &'static str, value: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(ui_rem(2.0))
        .child(
            div()
                .text_size(ui_rem(tk::TEXT_SMALL))
                .text_color(theme.text_muted)
                .child(label),
        )
        .child(
            div()
                .font_family(platform::DEFAULT_MONO_FONT)
                .text_size(ui_rem(tk::TEXT_BODY))
                .text_color(theme.text_primary)
                .child(value),
        )
}
