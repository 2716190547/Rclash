use gpui::prelude::*;
use gpui::*;
use rclash_core::formatting::{
    format_bytes, format_bytes_compact, format_uptime, is_info_pseudo_node, split_speed_parts,
};
use rclash_core::i18n::I18nStrings;
use rclash_core::models::{EndpointHealth, RoutingMode};

use crate::platform;
use crate::state::{AppStore, NavPage, ServiceProbeEntry, ServiceProbeStatus};
use crate::theme::ThemeColors;
use crate::tokens as tk;
use crate::views::components::{
    proxy_group_grip, render_delay_value, render_header_refresh_button, render_hero_action_button,
    render_icon_segment, render_loading_primary_button, render_loading_secondary_button,
    render_node_label, render_page_header, render_pending_toggle, render_secondary_button,
    render_segmented, render_selection_bar, render_test_icon_button, render_text_button,
    reorderable_proxy_group, HeroActionTone,
};
use crate::views::traffic_chart::{TrafficChart, TrafficSamplePoint};
use crate::views::{card, motion, pill, svg_icon, ui_rem, with_tooltip, TooltipView};

pub fn render_home(
    store_entity: &Entity<AppStore>,
    content_w: f32,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let collapsed = window.use_keyed_state("home-groups-collapsed", cx, |_, _| false);
    let group_key = gpui::hash(&store_entity.read(cx).selected_proxy_group);
    let grid_scroll =
        window.use_keyed_state(("quick-scroll", group_key), cx, |_, _| ScrollHandle::new());
    let grid_scroll = grid_scroll.read(cx).clone();
    let store = store_entity.read(cx);
    let reduce_motion = store.preferences.reduce_motion;
    let zoom = store.preferences.clamped_zoom();
    let caps = store.capabilities;
    let mode = store.core_config.mode;
    let tun_enabled = store.effective_tun_enabled();
    let sysproxy_enabled = store.sysproxy_enabled;
    let sysproxy_busy = store.sysproxy_busy;
    let tun_busy = store.tun_busy;
    let service_busy = store.service_busy;
    let is_connected = matches!(store.health, EndpointHealth::Connected);
    let is_starting = store.managed_core_status.as_deref() == Some("Starting...")
        || matches!(store.health, EndpointHealth::Reconnecting);
    let has_profiles = !store.profile_index.profiles.is_empty();
    let tun_guidance = store.tun_guidance.clone();
    let tooltip_colors = theme.tooltip_colors();

    let endpoint_name = store
        .active_endpoint
        .as_ref()
        .map(|e| e.short_label())
        .unwrap_or_else(|| i18n.status_disconnected.to_string());

    // Build 60s dual-series traffic points
    let mut points: Vec<TrafficSamplePoint> = store
        .traffic_history
        .samples()
        .enumerate()
        .map(|(idx, s)| TrafficSamplePoint {
            label: format!("{}s", idx + 1).into(),
            up_bps: s.up,
            down_bps: s.down,
        })
        .collect();
    if points.len() < 2 {
        points = vec![
            TrafficSamplePoint {
                label: "0s".into(),
                up_bps: 0,
                down_bps: 0,
            },
            TrafficSamplePoint {
                label: "1s".into(),
                up_bps: store.latest_traffic.up,
                down_bps: store.latest_traffic.down,
            },
        ];
    }

    let download_color = ThemeColors::readable_on(theme.chart_download, [theme.card_bg()]);
    let grid_color = theme
        .text_primary
        .opacity(if theme.is_dark { 0.07 } else { 0.05 });
    let baseline_color = theme.border.opacity(0.65);
    let chart_label_color = ThemeColors::readable_on(theme.text_muted, [theme.card_bg()]);
    let traffic_chart = TrafficChart::new(
        "home-dual-traffic-chart",
        points,
        download_color,
        theme.chart_upload,
        grid_color,
        baseline_color,
        chart_label_color,
        theme.card_bg(),
        i18n.home_download,
        i18n.home_upload,
        theme.is_dark,
        zoom,
    );

    let (up_val, up_unit) = split_speed_parts(store.latest_traffic.up);
    let (down_val, down_unit) = split_speed_parts(store.latest_traffic.down);
    let up_peak = format_bytes(store.peak_up_bps);
    let down_peak = format_bytes(store.peak_down_bps);
    let up_total = format_bytes(store.connection_summary.upload_total);
    let down_total = format_bytes(store.connection_summary.download_total);

    let app_mem = store.app_memory_bytes;
    let core_mem = store.latest_memory.inuse;
    let total_mem = app_mem.saturating_add(core_mem);
    let total_mem_str = format_bytes_compact(total_mem);
    let mem_tooltip = format!(
        "{}: {} / {}: {}",
        i18n.home_memory_app,
        format_bytes(app_mem),
        i18n.home_memory_core,
        format_bytes(core_mem)
    );

    let uptime_opt = store
        .connected_since
        .map(|t| format_uptime(t.elapsed().as_secs()));

    let active_conns_count = store.connections_active_count;
    let service_probes = store.service_probes.clone();
    let any_probing = service_probes
        .iter()
        .any(|p| p.status == ServiceProbeStatus::Probing);
    let exit_ip_loading = store.exit_ip_loading;
    let is_refreshing = store.refreshing_snapshot || exit_ip_loading;
    let exit_ip_tip = i18n.home_exit_ip_refresh_tip;
    let single_test_tip = i18n.proxies_test_single_tip.to_string();

    // Compact Strategy Group & Node Switcher candidates
    let mut selector_groups: Vec<_> = store
        .ordered_proxy_groups()
        .into_iter()
        .filter(|group| group.is_selector())
        .collect();
    if let Some(global) = selector_groups
        .iter()
        .position(|group| group.name == "GLOBAL")
    {
        if mode == RoutingMode::Global {
            selector_groups.rotate_right(1);
        } else if selector_groups.len() > 1 {
            selector_groups.remove(global);
        }
    }
    let can_reorder = selector_groups
        .iter()
        .filter(|group| group.name != "GLOBAL")
        .count()
        > 1;
    let active_selector_group = store
        .selected_proxy_group
        .as_ref()
        .and_then(|sel| selector_groups.iter().find(|g| &g.name == sel))
        .or_else(|| selector_groups.first())
        .copied();

    let store_hdr_refresh = store_entity.clone();
    let store_power = store_entity.clone();
    let store_ip = store_entity.clone();
    let store_mode = store_entity.clone();
    let store_sysproxy = store_entity.clone();
    let store_tun = store_entity.clone();
    let store_probes = store_entity.clone();
    let store_conns_nav = store_entity.clone();

    let power_btn = if is_connected {
        let (icon_path, label, tip) = if caps.is_managed {
            (
                "icons/square.svg",
                i18n.home_action_stop,
                i18n.home_stop_proxy_tip,
            )
        } else {
            (
                "icons/unplug.svg",
                i18n.home_action_disconnect,
                i18n.home_disconnect_ext_tip,
            )
        };
        with_tooltip(
            render_hero_action_button(
                "home-hero-power-btn",
                icon_path,
                label,
                HeroActionTone::Neutral,
                false,
                reduce_motion,
                theme,
                move |_, _, cx| {
                    store_power.update(cx, |s, cx| s.toggle_proxy_power(cx));
                },
            ),
            tip,
            None,
            tooltip_colors,
        )
        .into_any_element()
    } else if is_starting {
        let label =
            if store.preferences.managed_mode_enabled || !store.profile_index.profiles.is_empty() {
                i18n.home_action_starting
            } else {
                i18n.home_action_connecting
            };
        render_hero_action_button(
            "home-hero-power-btn",
            "icons/loader-circle.svg",
            label,
            HeroActionTone::Primary,
            true,
            reduce_motion,
            theme,
            |_, _, _| {},
        )
        .into_any_element()
    } else {
        let (label, tip) =
            if store.preferences.managed_mode_enabled || !store.profile_index.profiles.is_empty() {
                (i18n.home_action_start, i18n.home_start_proxy_tip)
            } else {
                (i18n.home_action_connect, i18n.home_connect_ext_tip)
            };
        with_tooltip(
            render_hero_action_button(
                "home-hero-power-btn",
                "icons/play.svg",
                label,
                HeroActionTone::Primary,
                false,
                reduce_motion,
                theme,
                move |_, _, cx| {
                    store_power.update(cx, |s, cx| s.toggle_proxy_power(cx));
                },
            ),
            tip,
            None,
            tooltip_colors,
        )
        .into_any_element()
    };

    let header_action = div()
        .flex()
        .items_center()
        .gap(ui_rem(10.0))
        .child(render_header_refresh_button(
            "home-header-status-btn",
            i18n.home_refresh_tip,
            is_refreshing,
            reduce_motion,
            theme,
            move |_, _, cx| {
                store_hdr_refresh.update(cx, |s, cx| {
                    s.refresh_all_snapshot(cx);
                    s.refresh_exit_ip(cx);
                    s.probe_service_statuses(cx);
                });
            },
        ))
        .child(power_btn)
        .into_any_element();

    let mode_idx = match mode {
        RoutingMode::Rule => 0,
        RoutingMode::Global => 1,
        RoutingMode::Direct => 2,
    };

    let layout_w = content_w / zoom;
    let card_inner_w = (layout_w - 2.0 * (tk::CONTENT_PAD + tk::CARD_PX)).max(240.0);
    let quick_node_cols = ((card_inner_w + tk::GAP_COMPACT)
        / (tk::QUICK_NODE_MIN_W + tk::GAP_COMPACT))
        .floor()
        .clamp(1.0, 4.0) as u16;
    let can_control_any = caps.can_control_sysproxy || caps.can_control_tun;

    let tun_guidance_card = tun_guidance.map(|guidance| {
        let s_inst = store_entity.clone();
        let s_dismiss = store_entity.clone();
        card(theme)
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(ui_rem(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(ui_rem(4.0))
                    .child(
                        div()
                            .text_size(ui_rem(tk::TEXT_LABEL))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.accent)
                            .child(i18n.home_tun_guidance_title),
                    )
                    .child(
                        div()
                            .text_size(ui_rem(tk::TEXT_SMALL))
                            .text_color(theme.text_muted)
                            .child(guidance),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui_rem(8.0))
                    .child(render_loading_primary_button(
                        "home-tun-install-service",
                        "icons/shield-check.svg",
                        if service_busy {
                            i18n.settings_service_installing
                        } else if store.service_running {
                            i18n.home_tun_update_service
                        } else {
                            i18n.home_tun_install_service
                        },
                        service_busy,
                        reduce_motion,
                        theme,
                        move |_, _, cx| {
                            s_inst.update(cx, |s, cx| {
                                s.install_rclash_service_and_enable_tun(cx);
                            });
                        },
                    ))
                    .child(render_secondary_button(
                        "home-tun-guidance-dismiss",
                        i18n.home_collision_dismiss,
                        theme,
                        move |_, _, cx| {
                            s_dismiss.update(cx, |s, cx| s.dismiss_tun_guidance(cx));
                        },
                    )),
            )
            .into_any_element()
    });

    let surface = theme.card_bg();
    let accent_text = ThemeColors::readable_on(theme.accent, [surface]);
    let selection_text = theme.selection_text();
    let quiet_bg = surface.blend(theme.hover_bg());
    let quiet_text = ThemeColors::readable_on(theme.text_muted, [quiet_bg]);
    let connected_bg =
        surface.blend(
            theme
                .health_connected
                .opacity(if theme.is_dark { 0.12 } else { 0.07 }),
        );
    let status_info = if is_connected {
        // The controller label and selected group are not the observed exit address.
        let exit = store.exit_ip.as_ref();
        let hero_ip_text = exit
            .map(|info| info.ip.trim())
            .filter(|ip| !ip.is_empty())
            .unwrap_or(if exit_ip_loading || !store.exit_ip_failed {
                i18n.home_exit_loading
            } else {
                i18n.home_exit_retry
            })
            .to_owned();
        let country = exit
            .map(|info| info.country_code.trim())
            .filter(|cc| !cc.is_empty() && *cc != "--");
        let org = exit
            .map(|info| info.org.trim())
            .filter(|org| !org.is_empty() && *org != "—" && *org != hero_ip_text);
        let kind = exit.and_then(|info| info.is_datacenter).map(|dc| {
            if dc {
                i18n.home_ip_datacenter
            } else {
                i18n.home_ip_residential
            }
        });
        let ip_row = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(ui_rem(tk::GAP_COMPACT))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .text_color(theme.text_muted)
                    .child(i18n.home_exit_ip),
            )
            .child(with_tooltip(
                div()
                    .id("home-exit-ip")
                    .min_w_0()
                    .truncate()
                    .when(exit.is_some(), |el| {
                        el.font_family(platform::DEFAULT_MONO_FONT)
                    })
                    .text_size(ui_rem(if exit.is_some() {
                        tk::TEXT_METRIC_HERO
                    } else {
                        tk::TEXT_SUBTITLE
                    }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .when(exit_ip_loading, |el| el.opacity(0.6))
                    .cursor_pointer()
                    .hover(|s| s.text_color(accent_text))
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        store_ip.update(cx, |s, cx| s.refresh_exit_ip(cx));
                    })
                    .child(hero_ip_text.clone()),
                hero_ip_text.clone(),
                Some(exit_ip_tip.into()),
                tooltip_colors,
            ))
            .when(exit_ip_loading, |el| {
                el.child(motion::spinning_icon(
                    "home-exit-ip-spin",
                    "icons/loader-circle.svg",
                    tk::TEXT_LABEL,
                    theme.accent,
                    reduce_motion,
                ))
            });
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(ui_rem(tk::TRACK_INSET))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(ui_rem(tk::GAP_COMPACT))
                    .child(pill(
                        connected_bg,
                        ThemeColors::readable_on(theme.health_connected, [connected_bg]),
                        i18n.home_running,
                    ))
                    .when_some(uptime_opt, |el, uptime| {
                        el.child(
                            div()
                                .font_family(platform::DEFAULT_MONO_FONT)
                                .text_size(ui_rem(tk::TEXT_SMALL))
                                .text_color(theme.text_muted)
                                .child(uptime),
                        )
                    }),
            )
            .child(motion::fade_in_value(
                ip_row,
                format!("home-ip-{}-{hero_ip_text}", store.telemetry_epoch),
                reduce_motion,
            ))
            .when(country.is_some() || org.is_some() || kind.is_some(), |el| {
                el.child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(ui_rem(tk::GAP_COMPACT))
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .text_color(theme.text_muted)
                        .when_some(country, |row, cc| {
                            row.child(div().flex_shrink_0().child(cc.to_owned()))
                        })
                        .when_some(org, |row, org| {
                            row.child(with_tooltip(
                                div()
                                    .id("home-exit-org")
                                    .min_w_0()
                                    .truncate()
                                    .child(org.to_owned()),
                                org.to_owned(),
                                None,
                                tooltip_colors,
                            ))
                        })
                        .when_some(kind, |row, tag| row.child(div().flex_shrink_0().child(tag))),
                )
            })
            .into_any_element()
    } else if is_starting {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(ui_rem(8.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui_rem(8.0))
                    .child(
                        div()
                            .px(ui_rem(8.0))
                            .py(ui_rem(2.0))
                            .rounded(ui_rem(tk::RADIUS_INNER))
                            .bg(theme.control_selection_bg())
                            .flex()
                            .items_center()
                            .gap(ui_rem(5.0))
                            .child(motion::spinning_icon(
                                "home-starting-pill-spin",
                                "icons/loader-circle.svg",
                                11.5,
                                theme.accent,
                                reduce_motion,
                            ))
                            .child(
                                div()
                                    .text_size(ui_rem(tk::TEXT_SMALL))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(selection_text)
                                    .child(i18n.home_action_starting),
                            ),
                    )
                    .child(
                        div()
                            .text_size(ui_rem(tk::TEXT_BODY))
                            .text_color(theme.text_muted)
                            .child(i18n.home_status_starting),
                    ),
            )
            .child(motion::pulsing_bar(
                "home-starting-ip-skeleton",
                148.0,
                16.0,
                theme.control_hover_bg(),
                reduce_motion,
            ))
            .into_any_element()
    } else {
        let (title, hint, hint_color) = match &store.health {
            EndpointHealth::Disconnected => (
                i18n.status_disconnected,
                i18n.home_no_endpoint.to_string(),
                theme.text_muted,
            ),
            EndpointHealth::Reconnecting => (
                i18n.status_reconnecting,
                endpoint_name.clone(),
                theme.text_muted,
            ),
            EndpointHealth::RequiresSecret => (
                i18n.status_requires_secret,
                i18n.profiles_secret_required_hint.to_string(),
                theme.text_muted,
            ),
            EndpointHealth::Error(msg) => (i18n.status_error, msg.clone(), theme.health_error),
            EndpointHealth::Connected => (i18n.home_running, String::new(), theme.text_muted),
        };
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(ui_rem(4.0))
            .child(
                div()
                    .text_size(ui_rem(tk::TEXT_METRIC_HERO))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(title),
            )
            .when(!hint.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .text_color(hint_color)
                        .truncate()
                        .child(hint),
                )
            })
            .into_any_element()
    };

    let block_b_card = if is_connected {
        active_selector_group.map(|active_group| {
            let active_group_name = active_group.name.clone();
            let g_hash = gpui::hash(&active_group_name);
            let now = active_group.now.clone();

            let mut nodes: Vec<String> = active_group
                .all
                .iter()
                .filter(|name| !is_info_pseudo_node(name))
                .cloned()
                .collect();
            if nodes.is_empty() {
                nodes = active_group.all.clone();
            }

            let store_nav = store_entity.clone();
            let g_nav = active_group_name.clone();

            // Keep latency colors readable on nested hover and selection backgrounds.
            let selected_bg = theme.control_selection_bg();
            let delay_bg = [
                surface,
                quiet_bg,
                quiet_bg.blend(theme.control_bg()),
                selected_bg,
                selected_bg.blend(theme.control_bg()),
            ];
            let delay_theme = ThemeColors {
                delay_fast: ThemeColors::readable_on(theme.delay_fast, delay_bg),
                delay_medium: ThemeColors::readable_on(theme.delay_medium, delay_bg),
                delay_slow: ThemeColors::readable_on(theme.delay_slow, delay_bg),
                delay_timeout: ThemeColors::readable_on(theme.delay_timeout, delay_bg),
                ..theme.clone()
            };
            let mut nodes_body = (!*collapsed.read(cx)).then(|| {
                let row_count = nodes.len().div_ceil(quick_node_cols as usize);
                let animated_grid = motion::animated(
                    div().w_full().flex_shrink_0().child(
                        div()
                            .w_full()
                            .grid()
                            .grid_cols(quick_node_cols)
                            .gap(ui_rem(tk::GAP_COMPACT))
                            .children(nodes.into_iter().map(|node_name| {
                                let selected = node_name == now;
                                let nested =
                                    store.proxies.groups.iter().any(|g| g.name == node_name);
                                let delay = store.proxies.resolve_node_delay(&node_name);
                                let node_testing =
                                    store.is_node_testing(&active_group_name, &node_name);
                                let node_gen =
                                    store.node_delay_gen.get(&node_name).copied().unwrap_or(0);
                                let node_type = store
                                    .proxies
                                    .nodes
                                    .get(&node_name)
                                    .map(|n| n.node_type.clone())
                                    .unwrap_or_else(|| "Proxy".into());
                                let testable = AppStore::is_proxy_delay_testable(&node_name);
                                let g = active_group_name.clone();
                                let n = node_name.clone();
                                let n_test = node_name.clone();
                                let s_c = store_entity.clone();
                                let s_node_test = store_entity.clone();
                                let pair_hash = gpui::hash(&(g.clone(), n.clone()));
                                let tip = single_test_tip.clone();
                                let card_sub =
                                    format!("{node_type} · {}", i18n.proxies_click_select_tip);
                                with_tooltip(
                                    div()
                                        .id(("home-quick-node", pair_hash))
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
                                        .bg(if selected {
                                            theme.control_selection_bg()
                                        } else {
                                            transparent_black()
                                        })
                                        .when(!selected, |el| el.hover(|s| s.bg(quiet_bg)))
                                        .active(|s| s.opacity(0.84))
                                        .on_click(move |_, _, cx| {
                                            s_c.update(cx, |s, cx| {
                                                s.select_proxy(g.clone(), n.clone(), cx);
                                            });
                                        })
                                        .when(selected, |el| {
                                            el.child(render_selection_bar(18.0, theme))
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .px(ui_rem(10.0))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(ui_rem(6.0))
                                                .when(nested, |el| {
                                                    el.child(svg_icon(
                                                        "icons/layers.svg",
                                                        tk::TEXT_LABEL,
                                                        theme.text_muted,
                                                    ))
                                                })
                                                .child(
                                                    render_node_label(
                                                        &node_name,
                                                        tk::TEXT_LABEL,
                                                        if selected {
                                                            FontWeight::MEDIUM
                                                        } else {
                                                            FontWeight::NORMAL
                                                        },
                                                        if selected {
                                                            selection_text
                                                        } else {
                                                            theme.text_primary
                                                        },
                                                        if selected {
                                                            theme.accent
                                                        } else {
                                                            theme.text_muted
                                                        },
                                                    )
                                                    .flex_1(),
                                                )
                                                .when(selected, |el| {
                                                    el.child(svg_icon(
                                                        "icons/check.svg",
                                                        tk::TEXT_LABEL,
                                                        selection_text,
                                                    ))
                                                })
                                                .when(testable, |el| {
                                                    el.child(
                                                        div()
                                                            .id(("home-node-delay-btn", pair_hash))
                                                            .w(ui_rem(tk::QUICK_NODE_DELAY_W))
                                                            .flex_shrink_0()
                                                            .px(ui_rem(4.0))
                                                            .py(ui_rem(2.0))
                                                            .rounded(ui_rem(tk::RADIUS_INNER))
                                                            .flex()
                                                            .items_center()
                                                            .justify_end()
                                                            .hover(|s| s.bg(theme.control_bg()))
                                                            .tooltip(move |_w, cx| {
                                                                let t = tip.clone();
                                                                cx.new(|_| {
                                                                    TooltipView::new(
                                                                        t,
                                                                        tooltip_colors,
                                                                    )
                                                                })
                                                                .into()
                                                            })
                                                            .on_mouse_down(
                                                                MouseButton::Left,
                                                                |_, _, cx| {
                                                                    cx.stop_propagation();
                                                                },
                                                            )
                                                            .on_click(move |_, _, cx| {
                                                                cx.stop_propagation();
                                                                s_node_test.update(cx, |s, cx| {
                                                                    s.test_single_proxy_delay(
                                                                        n_test.clone(),
                                                                        cx,
                                                                    );
                                                                });
                                                            })
                                                            .child(render_delay_value(
                                                                format!("home-node-{pair_hash}"),
                                                                delay,
                                                                node_testing,
                                                                node_gen,
                                                                reduce_motion,
                                                                &delay_theme,
                                                            )),
                                                    )
                                                }),
                                        ),
                                    node_name.clone(),
                                    Some(card_sub),
                                    tooltip_colors,
                                )
                            })),
                    ),
                    reduce_motion,
                    format!("home-nodes-grid-{g_hash}"),
                    150,
                    |el, d| el.opacity(0.45 + 0.55 * d),
                );
                if row_count == 0 {
                    div()
                        .h(ui_rem(tk::QUICK_NODE_H))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .text_color(theme.text_muted)
                        .child(i18n.home_no_data)
                        .into_any_element()
                } else if row_count > tk::QUICK_NODE_ROWS {
                    let offset = grid_scroll.offset().y;
                    div()
                        .id(("home-proxy-nodes-scroll", g_hash))
                        .w_full()
                        .h(ui_rem(tk::QUICK_GRID_H))
                        .overflow_y_scroll()
                        .track_scroll(&grid_scroll)
                        // Let the page take over only at the edge of the list.
                        .on_scroll(move |event, window, cx| {
                            let dy = event.delta.pixel_delta(window.line_height()).y;
                            if (dy < px(0.) && offset > -grid_scroll.max_offset().y)
                                || (dy > px(0.) && offset < px(0.))
                            {
                                cx.stop_propagation();
                            }
                        })
                        .flex()
                        .flex_col()
                        .child(animated_grid)
                        .into_any_element()
                } else {
                    div().w_full().child(animated_grid).into_any_element()
                }
            });

            let mut groups = div().w_full().flex().flex_col();
            for (index, grp) in selector_groups.into_iter().enumerate() {
                let name = &grp.name;
                let hash = gpui::hash(name);
                let expanded = name == &active_group_name && nodes_body.is_some();
                let draggable = can_reorder && name != "GLOBAL";
                let group_store = store_entity.clone();
                let click_name = name.clone();
                let collapse = collapsed.clone();
                let testing = store.testing_groups.contains(name);
                let test_store = store_entity.clone();
                let test_name = name.clone();
                let chain = store.proxies.resolve_group_chain(name);
                let current = chain[1..]
                    .iter()
                    .filter(|node| !is_info_pseudo_node(node))
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(" › ");
                let delay = store.proxies.resolve_node_delay(name).or(grp.delay);
                let hover_group: SharedString = format!("home-group-{hash}").into();
                let header = div()
                    .id(("home-group", hash))
                    .group(hover_group.clone())
                    .flex_1()
                    .min_w_0()
                    .h(ui_rem(tk::PROXY_ROW_H))
                    .flex()
                    .items_center()
                    .gap(ui_rem(tk::GAP_COMPACT))
                    .rounded(ui_rem(tk::RADIUS))
                    .cursor_pointer()
                    .border_1()
                    .border_color(transparent_black())
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(|s| s.border_color(selection_text))
                    .hover(|s| s.bg(quiet_bg))
                    .on_click(move |_, _, cx| {
                        collapse.update(cx, |state, cx| {
                            *state = expanded;
                            cx.notify();
                        });
                        if !expanded {
                            group_store
                                .update(cx, |s, cx| s.select_proxy_group(click_name.clone(), cx));
                        }
                    })
                    .child(svg_icon(
                        if expanded {
                            "icons/chevron-up.svg"
                        } else {
                            "icons/chevron-down.svg"
                        },
                        tk::TEXT_NAV,
                        if expanded {
                            theme.accent
                        } else {
                            theme.text_muted
                        },
                    ))
                    .child(render_node_label(
                        name,
                        tk::TEXT_LABEL,
                        FontWeight::SEMIBOLD,
                        theme.text_primary,
                        theme.accent,
                    ))
                    .when(draggable, |el| {
                        reorderable_proxy_group(el, name, store_entity, theme, true).child(
                            div()
                                .flex()
                                .opacity(0.)
                                .group_hover(hover_group, |s| s.opacity(1.))
                                .child(proxy_group_grip(theme)),
                        )
                    })
                    .child(div().flex_1())
                    .child(render_node_label(
                        &current,
                        tk::TEXT_BODY,
                        FontWeight::MEDIUM,
                        theme.text_muted,
                        theme.text_muted,
                    ))
                    .when(delay.is_some() || testing, |el| {
                        el.child(render_delay_value(
                            format!("home-group-delay-{hash}"),
                            delay,
                            store.is_group_delay_testing(name),
                            store.group_delay_generation(name),
                            reduce_motion,
                            &delay_theme,
                        ))
                    });
                groups = groups.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(ui_rem(tk::GAP_COMPACT))
                        .when(index > 0, |row| {
                            row.border_t_1().border_color(theme.hairline())
                        })
                        .child(with_tooltip(
                            header,
                            format!("{name} · {current}"),
                            draggable.then(|| i18n.proxies_group_drag_tip.to_owned()),
                            tooltip_colors,
                        ))
                        .child(render_test_icon_button(
                            format!("home-test-group-{hash}"),
                            if testing {
                                i18n.proxies_testing
                            } else {
                                i18n.proxies_test_delay
                            },
                            testing,
                            reduce_motion,
                            theme,
                            move |_, _, cx| {
                                test_store
                                    .update(cx, |s, cx| s.test_group_delay(test_name.clone(), cx));
                            },
                        )),
                );
                if name == &active_group_name {
                    if let Some(body) = nodes_body.take() {
                        groups = groups.child(div().w_full().py(ui_rem(tk::TITLE_GAP)).child(body));
                    }
                }
            }
            card(theme)
                .w_full()
                .flex()
                .flex_col()
                .gap(ui_rem(tk::TITLE_GAP))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(ui_rem(tk::TEXT_SECTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(i18n.home_quick_proxies),
                        )
                        .child(with_tooltip(
                            render_text_button(
                                "home-all-proxies-btn",
                                format!("{} →", i18n.home_all_proxies),
                                theme,
                                move |_, _, cx| {
                                    store_nav
                                        .update(cx, |s, cx| s.open_proxy_group(g_nav.clone(), cx));
                                },
                            ),
                            i18n.home_all_proxies_tip,
                            None,
                            tooltip_colors,
                        )),
                )
                .child(motion::smooth_height(
                    "home-quick-proxies-body-h",
                    content_w,
                    2.0 * (tk::CONTENT_PAD + tk::CARD_PX),
                    reduce_motion,
                    groups,
                ))
                .into_any_element()
        })
    } else {
        None
    };

    let block_d_card = if is_connected {
        let retest_tip = i18n.home_service_test_retest_tip.to_string();
        let probe_row = |entries: Vec<ServiceProbeEntry>, cols| {
            div()
                .w_full()
                .grid()
                .grid_cols(cols)
                .gap(ui_rem(tk::GAP_COMPACT))
                .children(entries.into_iter().map(|entry| {
                    render_service_probe_tile(
                        entry,
                        store_entity,
                        &retest_tip,
                        reduce_motion,
                        theme,
                        i18n,
                    )
                }))
        };
        let probes_grid = if card_inner_w >= 780.0 {
            probe_row(service_probes, 5)
        } else if card_inner_w >= 460.0 && service_probes.len() == 5 {
            let mut first = service_probes;
            let second = first.split_off(3);
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(ui_rem(tk::GAP_COMPACT))
                .child(probe_row(first, 3))
                .child(probe_row(second, 2))
        } else {
            probe_row(service_probes, if card_inner_w >= 300.0 { 2 } else { 1 })
        };

        Some(
            card(theme)
                .w_full()
                .flex()
                .flex_col()
                .gap(ui_rem(10.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(ui_rem(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(ui_rem(8.0))
                                .child(svg_icon("icons/radar.svg", 14.5, theme.accent))
                                .child(
                                    div()
                                        .text_size(ui_rem(tk::TEXT_SECTION))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child(i18n.home_service_test),
                                )
                                .child(
                                    div()
                                        .text_size(ui_rem(tk::TEXT_SMALL))
                                        .text_color(theme.text_muted)
                                        .child(i18n.home_service_test_via_rules),
                                ),
                        )
                        .child(with_tooltip(
                            render_loading_secondary_button(
                                "home-service-test-all",
                                "icons/refresh-cw.svg",
                                if any_probing {
                                    i18n.home_probe_testing
                                } else {
                                    i18n.home_service_test_action
                                },
                                any_probing,
                                reduce_motion,
                                theme,
                                move |_, _, cx| {
                                    store_probes.update(cx, |s, cx| s.probe_service_statuses(cx));
                                },
                            ),
                            i18n.home_service_test_all_tip,
                            None,
                            tooltip_colors,
                        )),
                )
                .child(motion::smooth_height(
                    "home-service-probes-h",
                    content_w,
                    2.0 * (tk::CONTENT_PAD + tk::CARD_PX),
                    reduce_motion,
                    probes_grid,
                ))
                .into_any_element(),
        )
    } else {
        None
    };

    let side_by_side = card_inner_w >= 640.0;
    let inline_summary = card_inner_w >= 660.0;
    let controls = div()
        .flex()
        .flex_wrap()
        .gap(ui_rem(tk::ROW_PY))
        .when(side_by_side, |el| {
            el.flex_col()
                .items_end()
                .flex_shrink_0()
                .max_w(ui_rem(360.0))
        })
        .when(!side_by_side, |el| {
            el.w_full().items_center().justify_between()
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(ui_rem(10.0))
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .text_color(theme.text_muted)
                        .child(i18n.home_outbound),
                )
                .child(
                    render_segmented("home-mode-seg", Some(mode_idx), 3, reduce_motion, theme)
                        .w(ui_rem(252.0))
                        .max_w_full()
                        .child(with_tooltip(
                            render_icon_segment(
                                "home-mode-rule",
                                "icons/route.svg",
                                i18n.mode_rule,
                                mode == RoutingMode::Rule,
                                theme,
                                {
                                    let s = store_mode.clone();
                                    move |_, _, cx| {
                                        s.update(cx, |st, cx| {
                                            st.set_routing_mode(RoutingMode::Rule, cx);
                                        });
                                    }
                                },
                            ),
                            i18n.home_mode_rule_tip,
                            None,
                            tooltip_colors,
                        ))
                        .child(with_tooltip(
                            render_icon_segment(
                                "home-mode-global",
                                "icons/globe.svg",
                                i18n.mode_global,
                                mode == RoutingMode::Global,
                                theme,
                                {
                                    let s = store_mode.clone();
                                    move |_, _, cx| {
                                        s.update(cx, |st, cx| {
                                            st.set_routing_mode(RoutingMode::Global, cx);
                                        });
                                    }
                                },
                            ),
                            i18n.home_mode_global_tip,
                            None,
                            tooltip_colors,
                        ))
                        .child(with_tooltip(
                            render_icon_segment(
                                "home-mode-direct",
                                "icons/compass.svg",
                                i18n.mode_direct,
                                mode == RoutingMode::Direct,
                                theme,
                                move |_, _, cx| {
                                    store_mode.update(cx, |st, cx| {
                                        st.set_routing_mode(RoutingMode::Direct, cx);
                                    });
                                },
                            ),
                            i18n.home_mode_direct_tip,
                            None,
                            tooltip_colors,
                        )),
                ),
        )
        .child(if can_control_any {
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(ui_rem(16.0))
                .when(caps.can_control_sysproxy, |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(ui_rem(8.0))
                            .child(
                                div()
                                    .text_size(ui_rem(tk::TEXT_BODY))
                                    .text_color(theme.text_primary)
                                    .child(i18n.home_system_proxy),
                            )
                            .child(with_tooltip(
                                render_pending_toggle(
                                    "home-sysproxy-toggle",
                                    sysproxy_enabled,
                                    sysproxy_busy,
                                    reduce_motion,
                                    theme,
                                    move |_, _, cx| {
                                        store_sysproxy.update(cx, |s, cx| {
                                            s.toggle_system_proxy(cx);
                                        });
                                    },
                                ),
                                i18n.home_sysproxy_tip,
                                Some(format!(
                                    "127.0.0.1:{}",
                                    if store.core_config.mixed_port > 0 {
                                        store.core_config.mixed_port
                                    } else {
                                        store.preferences.managed_mixed_port
                                    }
                                )),
                                tooltip_colors,
                            )),
                    )
                })
                .when(caps.can_control_tun, |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(ui_rem(8.0))
                            .child(
                                div()
                                    .text_size(ui_rem(tk::TEXT_BODY))
                                    .text_color(theme.text_primary)
                                    .child(i18n.home_virtual_nic),
                            )
                            .child(with_tooltip(
                                render_pending_toggle(
                                    "home-tun-toggle",
                                    tun_enabled,
                                    tun_busy,
                                    reduce_motion,
                                    theme,
                                    move |_, _, cx| {
                                        store_tun.update(cx, |s, cx| {
                                            s.toggle_tun(cx);
                                        });
                                    },
                                ),
                                i18n.home_tun_tip,
                                None,
                                tooltip_colors,
                            )),
                    )
                })
                .into_any_element()
        } else if is_connected {
            let tip = i18n.home_managed_externally.to_string();
            let s_switch_mgd = store_entity.clone();
            let container = div()
                .id("home-external-mode-pill")
                .flex()
                .items_center()
                .flex_wrap()
                .gap(ui_rem(8.0))
                .tooltip(move |_w, cx| {
                    let t = tip.clone();
                    cx.new(|_| TooltipView::new(t, tooltip_colors)).into()
                });
            let pills = if tun_enabled {
                container
                    .child(pill(quiet_bg, quiet_text, i18n.home_managed_externally))
                    .child(pill(theme.control_selection_bg(), selection_text, "TUN"))
            } else {
                container.child(pill(quiet_bg, quiet_text, i18n.home_external_managed))
            };
            let action_btn = if has_profiles {
                render_secondary_button(
                    "home-switch-to-managed",
                    i18n.home_switch_to_managed,
                    theme,
                    move |_, _, cx| {
                        s_switch_mgd.update(cx, |s, cx| s.start_managed_core(cx));
                    },
                )
                .into_any_element()
            } else {
                render_secondary_button(
                    "home-setup-managed",
                    i18n.home_setup_managed,
                    theme,
                    move |_, _, cx| {
                        s_switch_mgd.update(cx, |s, cx| s.open_managed_profiles(cx));
                    },
                )
                .into_any_element()
            };
            pills.child(action_btn).into_any_element()
        } else {
            div().into_any_element()
        });
    let status_body = div()
        .w_full()
        .flex()
        .gap(ui_rem(tk::CARD_PX))
        .when(side_by_side, |el| el.items_center())
        .when(!side_by_side, |el| el.flex_col())
        .child(
            div()
                .min_w_0()
                .when(side_by_side, |el| el.flex_1())
                .child(status_info),
        )
        .child(controls);

    div()
        .p(ui_rem(tk::CONTENT_PAD))
        .flex()
        .flex_col()
        .w_full()
        // Page Header
        .child(render_page_header(
            i18n.home_dashboard_title,
            Some(header_action),
            theme,
        ))
        // TUN service installation guidance card (animated collapse)
        .child(
            motion::collapsible(
                "home-tun-guidance-collapse",
                tun_guidance_card.is_some(),
                content_w,
                2.0 * tk::CONTENT_PAD,
                reduce_motion,
                tun_guidance_card,
            )
            .gap_top(tk::GAP_CARD),
        )
        .child(
            card(theme)
                .w_full()
                .mt(ui_rem(tk::GAP_CARD))
                .child(motion::smooth_height(
                    "home-status-h",
                    content_w,
                    2.0 * (tk::CONTENT_PAD + tk::CARD_PX),
                    reduce_motion,
                    status_body,
                )),
        )
        // BLOCK B: Unified Compact Strategy Group & Node Switcher Card (animated collapse)
        .child(
            motion::collapsible(
                "home-quick-proxies-collapse",
                block_b_card.is_some(),
                content_w,
                2.0 * tk::CONTENT_PAD,
                reduce_motion,
                block_b_card,
            )
            .gap_top(tk::GAP_CARD),
        )
        // Keep the speed columns independent of changing units and summary lengths.
        .child(
            card(theme)
                .w_full()
                .mt(ui_rem(tk::GAP_CARD))
                .flex()
                .flex_col()
                .gap(ui_rem(tk::GAP_COMPACT))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .gap(ui_rem(tk::CARD_PX))
                        .when(!inline_summary, |el| el.flex_col())
                        .child(
                            div()
                                .min_w_0()
                                .grid()
                                .when(inline_summary, |el| el.flex_1())
                                .grid_cols(if card_inner_w >= 400.0 { 2 } else { 1 })
                                .gap(ui_rem(tk::CARD_PX))
                                .child(traffic_metric_block(
                                    "icons/arrow-down.svg",
                                    download_color,
                                    i18n.home_download,
                                    down_val,
                                    down_unit,
                                    format!("{} {down_peak}/s", i18n.home_peak_prefix),
                                    format!("{} {down_total}", i18n.home_total_prefix),
                                    theme,
                                ))
                                .child(traffic_metric_block(
                                    "icons/arrow-up.svg",
                                    theme.chart_upload,
                                    i18n.home_upload,
                                    up_val,
                                    up_unit,
                                    format!("{} {up_peak}/s", i18n.home_peak_prefix),
                                    format!("{} {up_total}", i18n.home_total_prefix),
                                    theme,
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(ui_rem(tk::GAP_COMPACT))
                                .when(inline_summary, |el| {
                                    el.w(ui_rem(tk::TRAFFIC_SUMMARY_W))
                                        .flex_col()
                                        .items_end()
                                        .justify_center()
                                })
                                .when(!inline_summary, |el| el.flex_wrap().justify_between())
                                .text_size(ui_rem(tk::TEXT_SMALL))
                                .text_color(theme.text_muted)
                                .font_family(platform::DEFAULT_MONO_FONT)
                                .child(with_tooltip(
                                    div()
                                        .id("home-summary-conns")
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(theme.text_primary))
                                        .on_click(move |_, _, cx| {
                                            store_conns_nav.update(cx, |s, cx| {
                                                s.set_nav_page(NavPage::Connections, cx);
                                            });
                                        })
                                        .font_family(platform::DEFAULT_MONO_FONT)
                                        .child(format!(
                                            "{} {active_conns_count}",
                                            i18n.home_active_connections
                                        )),
                                    i18n.home_conns_tip,
                                    None,
                                    tooltip_colors,
                                ))
                                .child(
                                    div()
                                        .id("home-summary-memory")
                                        .font_family(platform::DEFAULT_MONO_FONT)
                                        .tooltip(move |_w, cx| {
                                            let t = mem_tooltip.clone();
                                            cx.new(|_| TooltipView::new(t, tooltip_colors)).into()
                                        })
                                        .child(format!(
                                            "{} {total_mem_str}",
                                            i18n.home_memory_info
                                        )),
                                )
                                .child("60s"),
                        ),
                )
                .child(
                    div()
                        .h(ui_rem(tk::TRAFFIC_CHART_H))
                        .w_full()
                        .child(traffic_chart),
                ),
        )
        // BLOCK B2: Standalone Service Test Compact Card (animated collapse)
        .child(
            motion::collapsible(
                "home-service-test-collapse",
                block_d_card.is_some(),
                content_w,
                2.0 * tk::CONTENT_PAD,
                reduce_motion,
                block_d_card,
            )
            .gap_top(tk::GAP_CARD),
        )
        .into_any_element()
}

fn render_service_probe_tile(
    entry: ServiceProbeEntry,
    store_entity: &Entity<AppStore>,
    retest_tip: &str,
    reduce_motion: bool,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
) -> Stateful<Div> {
    let s_tile = store_entity.clone();
    let entry_id = entry.id;
    let tip = retest_tip.to_string();
    let tooltip_colors = theme.tooltip_colors();
    let tile_bg = theme.card_bg();
    let hover_bg = theme.card_bg().blend(theme.control_bg());
    let tile_bgs = [tile_bg, hover_bg];
    let status_el = match entry.status {
        ServiceProbeStatus::Probing => motion::pulsing_bar(
            format!("probe-pulse-{entry_id}"),
            36.0,
            10.0,
            theme.accent.opacity(0.45),
            reduce_motion,
        ),
        ServiceProbeStatus::Ok(ms) => {
            let label = div()
                .font_family(platform::DEFAULT_MONO_FONT)
                .font_weight(FontWeight::MEDIUM)
                .text_size(ui_rem(tk::TEXT_SMALL))
                .text_color(ThemeColors::readable_on(
                    theme.delay_color(Some(ms)),
                    tile_bgs,
                ))
                .child(format!("{ms}ms"));
            if entry.generation > 0 {
                motion::fade_in_value(
                    label,
                    format!("probe-val-{entry_id}-g{}", entry.generation),
                    reduce_motion,
                )
            } else {
                label.into_any_element()
            }
        }
        ServiceProbeStatus::Failed => div()
            .text_size(ui_rem(tk::TEXT_SMALL))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ThemeColors::readable_on(theme.health_error, tile_bgs))
            .child(i18n.home_probe_failed)
            .into_any_element(),
        ServiceProbeStatus::Idle => div()
            .text_size(ui_rem(tk::TEXT_SMALL))
            .text_color(ThemeColors::readable_on(theme.text_muted, tile_bgs))
            .child(i18n.home_probe_idle)
            .into_any_element(),
    };

    div()
        .id(("home-service-tile", gpui::hash(&entry_id)))
        .min_w_0()
        .overflow_hidden()
        .px(ui_rem(10.0))
        .py(ui_rem(8.0))
        .rounded(ui_rem(tk::RADIUS))
        .bg(tile_bg)
        .border_1()
        .border_color(transparent_black())
        .focusable()
        .tab_stop(true)
        .focus_visible(|s| s.border_color(theme.selection_text()))
        .cursor_pointer()
        .hover(|s| s.bg(hover_bg))
        .active(|s| s.opacity(0.84))
        .tooltip(move |_w, cx| {
            let t = tip.clone();
            cx.new(|_| TooltipView::new(t, tooltip_colors)).into()
        })
        .on_click(move |_, _, cx| {
            s_tile.update(cx, |s, cx| s.probe_single_service(entry_id, cx));
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(ui_rem(6.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(ui_rem(tk::TEXT_BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_primary)
                .truncate()
                .child(entry.name),
        )
        .child(status_el)
}

#[allow(clippy::too_many_arguments)]
fn traffic_metric_block(
    icon_path: &'static str,
    series_color: Hsla,
    label: &'static str,
    val: String,
    unit: &'static str,
    peak_text: String,
    total_text: String,
    theme: &ThemeColors,
) -> Div {
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(ui_rem(2.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(ui_rem(5.0))
                .child(svg_icon(icon_path, 13.0, series_color))
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .text_color(theme.text_muted)
                        .child(label),
                ),
        )
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(ui_rem(4.0))
                .font_family(platform::DEFAULT_MONO_FONT)
                .child(
                    div()
                        .text_size(ui_rem(tk::TEXT_TRAFFIC_RATE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(val),
                )
                .child(
                    div()
                        .text_size(ui_rem(12.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(theme.text_muted)
                        .child(unit),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(ui_rem(10.0))
                .gap_y(ui_rem(2.0))
                .font_family(platform::DEFAULT_MONO_FONT)
                .text_size(ui_rem(tk::TEXT_SMALL))
                .text_color(theme.text_muted)
                .child(div().font_weight(FontWeight::MEDIUM).child(peak_text))
                .child(total_text),
        )
}
