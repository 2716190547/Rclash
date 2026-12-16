use gpui::prelude::*;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::Sizable;
use rclash_core::formatting::{
    format_bytes, format_bytes_compact, format_uptime, split_speed_parts,
};
use rclash_core::i18n::I18nStrings;
use rclash_core::models::{EndpointHealth, RoutingMode};

use crate::platform;
use crate::state::{AppStore, NavPage, ServiceProbeEntry, ServiceProbeStatus};
use crate::theme::ThemeColors;
use crate::tokens as tk;
use crate::views::components::{
    render_delay_label, render_header_refresh_button, render_icon_button_sized, render_install_update_button,
    render_ios_toggle,
    render_loading_primary_button, render_loading_secondary_button, render_node_label,
    render_page_header_sized, render_pending_toggle, render_play_pause_button,
    render_secondary_button, render_segment, render_segmented, render_text_button,
};
use crate::views::connection_mark::ConnectionMark;
use crate::views::connection_orbit::{ConnectionOrbit, Phase};
use crate::views::traffic_chart::TrafficChart;
use crate::views::{card, motion, pill, svg_icon, ui_px, ui_rem, with_tooltip, TooltipView};

pub fn render_home(
    store_entity: &Entity<AppStore>,
    content_w: f32,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let group_key = gpui::hash(&store_entity.read(cx).selected_proxy_group);
    let grid_scroll =
        window.use_keyed_state(("quick-scroll", group_key), cx, |_, _| UniformListScrollHandle::new());
    let grid_scroll = grid_scroll.read(cx).clone();
    let orbit = window.use_keyed_state("home-connection-orbit", cx, |_, cx| {
        ConnectionOrbit::new(cx.background_executor().now())
    });
    let power_morph = window.use_keyed_state("home-power-morph", cx, |_, _| {
        (motion::Morph::default(), motion::Morph::default())
    });
    let mark = window.use_keyed_state("home-connection-mark", cx, |_, _| ConnectionMark::default());
    let store = store_entity.read(cx);
    let region = store
        .exit_ip
        .as_ref()
        .filter(|_| matches!(store.health, EndpointHealth::Connected))
        .map(|ip| ip.country_code.trim())
        .filter(|cc| !cc.is_empty() && *cc != "--")
        .map(str::to_ascii_uppercase);
    #[cfg(target_os = "macos")]
    let country = region.as_deref().map(|code| {
        let locale = store_entity.read(cx).preferences.effective_locale();
        let name =
            window.use_keyed_state(("home-country", gpui::hash(&(code, locale))), cx, |_, _| {
                use objc2_foundation::{NSLocale, NSString};
                use rclash_core::config::SupportedLocale::*;
                let tag = match locale {
                    En => "en",
                    ZhCn => "zh-Hans",
                    Ja => "ja",
                    Ko => "ko",
                    De => "de",
                    Es => "es",
                    Fr => "fr",
                    Id => "id",
                    It => "it",
                    Pt => "pt",
                    Ru => "ru",
                    Vi => "vi",
                };
                NSLocale::localeWithLocaleIdentifier(&NSString::from_str(tag))
                    .localizedStringForCountryCode(&NSString::from_str(code))
                    .map(|name| name.to_string())
                    .unwrap_or_else(|| code.to_owned())
            });
        name.read(cx).clone()
    });
    #[cfg(not(target_os = "macos"))]
    let country = &region;
    let store = store_entity.read(cx);
    let reduce_motion = store.preferences.reduce_motion || cx.reduce_motion();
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

    let download_color = ThemeColors::readable_on(theme.chart_download, [theme.card_bg()]);
    let (up_val, up_unit) = split_speed_parts(store.latest_traffic.up);
    let (down_val, down_unit) = split_speed_parts(store.latest_traffic.down);
    let up_total = format_bytes(store.connections_tracker.upload_total);
    let down_total = format_bytes(store.connections_tracker.download_total);

    let app_mem = store.app_memory_bytes;
    let core_mem = store.latest_memory.inuse;
    let uptime_opt = store
        .connected_since
        .map(|t| format_uptime(t.elapsed().as_secs()));

    let active_conns_count = store.connections_tracker.active_count();
    let service_probes = store.service_probes.clone();
    let any_probing = service_probes
        .iter()
        .any(|p| p.status == ServiceProbeStatus::Probing);
    let exit_ip_loading = store.exit_ip_loading;
    let is_refreshing = store.refreshing_snapshot || exit_ip_loading;
    let exit_ip_tip = i18n.home_exit_ip_refresh_tip;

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
    let active_selector_group = store
        .selected_proxy_group
        .as_ref()
        .and_then(|sel| selector_groups.iter().find(|g| &g.name == sel))
        .or_else(|| selector_groups.first())
        .copied();

    let store_hdr_refresh = store_entity.clone();
    let store_power = store_entity.clone();
    let store_ip = store_entity.clone();
    let store_probes = store_entity.clone();
    let store_conns_nav = store_entity.clone();

    let managed_start = store.preferences.managed_mode_enabled || has_profiles;
    let power_tip = match (is_connected, is_starting) {
        (true, _) if caps.is_managed => i18n.home_stop_proxy_tip,
        (true, _) => i18n.home_disconnect_ext_tip,
        (_, true) if managed_start => i18n.home_action_starting,
        (_, true) => i18n.home_action_connecting,
        _ if managed_start => i18n.home_start_proxy_tip,
        _ => i18n.home_connect_ext_tip,
    };
    let refresh_button = render_header_refresh_button(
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
    );
    let layout_w = content_w / zoom;
    let show_imports = !has_profiles && !store.import_sources.is_empty();
    let header_action = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(ui_rem(tk::GAP_COMPACT))
        .when(show_imports, |row| {
            row.child(super::profiles::render_import_actions(store_entity, false, theme, i18n, cx))
        })
        .when_some(store.app_update.ready_version(), |row, version| {
            let compact = show_imports || layout_w < tk::HOME_CONTROLS_INLINE_W;
            row.child(render_install_update_button(store_entity, version, compact, theme, i18n))
        })
        // Closing without a tray would quit the app instead of keeping the proxy running.
        .when(store.tray_available, |row| {
            row.child(render_icon_button_sized(
                "home-header-lightweight-btn",
                "icons/feather.svg",
                16.0,
                i18n.home_lightweight_tip,
                false,
                theme,
                |_, window, cx| {
                    window.remove_window();
                    crate::state::handle_main_window_closed(cx);
                },
            ))
        })
        .child(refresh_button)
        .into_any_element();

    let mode_idx = match mode {
        RoutingMode::Rule => 0,
        RoutingMode::Global => 1,
        RoutingMode::Direct => 2,
    };

    let card_inner_w = (layout_w - 2.0 * (tk::CONTENT_PAD + tk::CARD_PX)).max(240.0);
    let split = card_inner_w >= tk::HOME_SPLIT_W;
    let lower_split = card_inner_w
        >= tk::HOME_STATUS_W + tk::GAP_CARD + 2. * tk::QUICK_NODE_MIN_W + tk::GAP_COMPACT + 2.;
    let detail_w = if lower_split {
        card_inner_w - tk::HOME_STATUS_W - tk::GAP_CARD - 2.
    } else {
        card_inner_w
    };
    let max_node_cols = ((detail_w + tk::GAP_COMPACT) / (tk::QUICK_NODE_MIN_W + tk::GAP_COMPACT))
        .floor()
        .clamp(1.0, 2.0) as usize;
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
    let side_by_side = card_inner_w >= tk::HOME_HERO_INLINE_W;
    let horizontal_controls = !side_by_side
        && card_inner_w >= tk::HOME_CONTROLS_INLINE_W
        && (!is_connected || can_control_any);
    let compact_mark = card_inner_w < tk::HOME_MARK_COMPACT_BELOW;
    let mark_w = if compact_mark {
        tk::HOME_MARK_COMPACT_W
    } else {
        tk::HOME_MARK_W
    };
    let hero_gap = if compact_mark {
        tk::GAP_TOOLBAR
    } else {
        tk::CONTENT_PAD
    };
    let compact = card_inner_w < 475. || (side_by_side && card_inner_w < 810.);
    let status_stack = || {
        div()
            .w_full()
            .min_w_0()
            .h(ui_rem(tk::HOME_HERO_H))
            .flex()
            .flex_col()
            .justify_between()
    };
    let status_line = |label: &'static str, bg: Hsla, fg: Hsla, note: Option<String>| {
        div()
            .flex()
            .items_center()
            .min_w_0()
            .gap(ui_rem(tk::GAP_COMPACT))
            .when(compact_mark && is_connected, |el| {
                el.flex_col().items_start()
            })
            .child(
                pill(bg, fg, label)
                    .when(is_connected, |el| {
                        el.bg(transparent_black())
                            .p_0()
                            .text_size(ui_rem(tk::TEXT_LABEL))
                            .font_weight(FontWeight::NORMAL)
                    })
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(ui_rem(tk::GAP_INLINE))
                    .flex_row_reverse()
                    .child(div().size(ui_rem(tk::TITLE_GAP)).rounded_full().bg(fg)),
            )
            .when_some(note, |el, note| {
                el.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(is_connected, |el| {
                            el.font_family(platform::DEFAULT_MONO_FONT)
                        })
                        .text_size(ui_rem(tk::TEXT_BODY))
                        .text_color(theme.text_muted)
                        .child(note),
                )
            })
    };
    let core_note = || {
        format!(
            "{} · {}",
            i18n.home_local_core,
            store.preferences.core_engine.display_name()
        )
    };
    let idle_profile = if matches!(store.health, EndpointHealth::Disconnected) && !is_starting {
        store.profile_index.active_profile_or_first()
    } else {
        None
    };
    let mut compact_exit = None;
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
        let details = [country.as_deref(), org, kind]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let ip_label = if exit.is_some() {
            metric_digits()
        } else {
            div().font_weight(FontWeight::SEMIBOLD)
        };
        let ip_row = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(ui_rem(tk::GAP_COMPACT))
            .child(with_tooltip(
                ip_label
                    .id("home-exit-ip")
                    .min_w_0()
                    .truncate()
                    .text_size(ui_rem(if exit.is_some() {
                        if hero_ip_text.len() > 15 || compact_mark {
                            tk::TEXT_SECTION
                        } else if compact {
                            tk::TEXT_TITLE
                        } else {
                            tk::HOME_IP_SIZE
                        }
                    } else {
                        tk::TEXT_SUBTITLE
                    }))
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
        let running = status_line(
            i18n.home_running,
            connected_bg,
            ThemeColors::readable_on(theme.health_connected, [connected_bg]),
            active_selector_group
                .and_then(|group| store.proxies.resolve_node_delay(&group.name))
                .filter(|ms| *ms > 0 && *ms < 65535)
                .map(|ms| format!("{ms} ms")),
        );
        let ip = motion::fade_in_value(
            ip_row,
            format!("home-ip-{}-{hero_ip_text}", store.telemetry_epoch),
            reduce_motion,
        );
        let summary = if compact_mark && org.is_some() {
            [org, kind]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
        } else {
            details.clone()
        };
        let org_label = with_tooltip(
            div()
                .id("home-exit-org")
                .when(compact_mark, |el| el.flex_1().min_w_0().text_right())
                .when(!compact_mark, |el| el.w_full())
                .truncate()
                .text_size(ui_rem(tk::TEXT_LABEL))
                .text_color(theme.text_muted)
                .child(summary),
            details,
            None,
            tooltip_colors,
        );
        if compact_mark {
            compact_exit = Some(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(ui_rem(tk::GAP_TOOLBAR))
                    .child(ip)
                    .child(org_label),
            );
            running.into_any_element()
        } else {
            status_stack()
                .child(running)
                .child(ip)
                .child(org_label)
                .into_any_element()
        }
    } else if let Some(profile) = idle_profile {
        status_stack()
            .child(status_line(
                i18n.home_stopped,
                quiet_bg,
                quiet_text,
                Some(core_note()),
            ))
            .child(with_tooltip(
                div()
                    .id("home-profile-name")
                    .w_full()
                    .truncate()
                    .text_size(ui_rem(if compact {
                        tk::TEXT_SECTION
                    } else {
                        tk::HOME_PROFILE_SIZE
                    }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(profile.name.clone()),
                profile.name.clone(),
                None,
                tooltip_colors,
            ))
            .child(
                div()
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .text_color(theme.text_muted)
                    .child(i18n.home_profile),
            )
            .into_any_element()
    } else if is_starting {
        status_stack()
            .child(status_line(
                if managed_start {
                    i18n.home_action_starting
                } else {
                    i18n.home_action_connecting
                },
                theme.control_selection_bg(),
                selection_text,
                managed_start.then(core_note),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(ui_rem(tk::GAP_COMPACT))
                    .child(
                        div()
                            .text_size(ui_rem(tk::TEXT_LABEL))
                            .text_color(theme.text_muted)
                            .child(i18n.home_exit_ip),
                    )
                    .child(motion::pulsing_bar(
                        "home-starting-ip-skeleton",
                        148.,
                        16.,
                        theme.control_hover_bg(),
                        reduce_motion,
                    )),
            )
            .child(
                div()
                    .truncate()
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .text_color(theme.text_muted)
                    .child(i18n.home_status_starting),
            )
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

    let nodes_card = if is_connected {
        active_selector_group.map(|active_group| {
            let active_group_name = active_group.name.clone();
            let g_hash = gpui::hash(&active_group_name);
            let nodes = store.quick_node_indices(active_group);
            let store_nav = store_entity.clone();
            let g_nav = active_group_name.clone();
            let current_group = active_group_name.clone();

            let node_bg = theme.canvas_bg();
            let selected_bg = theme.control_selection_bg();
            let node_hover = node_bg.blend(theme.hover_bg());
            let delay_bg = [node_bg, node_hover, node_hover.blend(theme.control_bg()),
                selected_bg, selected_bg.blend(theme.control_bg())];
            let node_theme = ThemeColors {
                text_primary: ThemeColors::readable_on(theme.text_primary, [node_bg, node_hover]),
                text_muted: ThemeColors::readable_on(theme.text_muted, delay_bg),
                delay_fast: ThemeColors::readable_on(theme.delay_fast, delay_bg),
                delay_medium: ThemeColors::readable_on(theme.delay_medium, delay_bg),
                delay_slow: ThemeColors::readable_on(theme.delay_slow, delay_bg),
                delay_timeout: ThemeColors::readable_on(theme.delay_timeout, delay_bg),
                ..theme.clone()
            };
            let row_count = nodes.len().div_ceil(max_node_cols);

            let nodes_body = {
                // Balance short groups without increasing their number of rows.
                let quick_node_cols = if (1..=tk::QUICK_NODE_ROWS).contains(&row_count) {
                    nodes.len().div_ceil(row_count)
                } else {
                    max_node_cols
                };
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
                } else {
                    let store_entity = store_entity.clone();
                    let group_name = active_group_name.clone();
                    let render_node = move |store: &AppStore, group: &rclash_core::models::ProxyGroup, node_name: &String| {
                        let selected = node_name == &group.now;
                        let nested =
                            store.proxies.groups.iter().any(|g| &g.name == node_name);
                        let delay = store.proxies.resolve_node_delay(node_name);
                        let node_testing =
                            store.is_node_testing(&group.name, node_name);
                        let node_gen =
                            store.node_delay_gen.get(node_name).copied().unwrap_or(0);
                        let node_type = store
                            .proxies
                            .nodes
                            .get(node_name)
                            .map_or("Proxy", |n| n.node_type.as_str());
                        let testable = AppStore::is_proxy_delay_testable(node_name);
                        let g = group.name.clone();
                        let n = node_name.clone();
                        let n_test = node_name.clone();
                        let s_c = store_entity.clone();
                        let s_node_test = store_entity.clone();
                        let pair_hash = gpui::hash(&(&g, &n));
                        let tip = i18n.proxies_test_single_tip;
                        let card_sub =
                            format!("{node_type} · {}", i18n.proxies_click_select_tip);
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
                                .bg(if selected { selected_bg } else { node_bg })
                                .when(!selected, |el| el.hover(|s| s.bg(node_hover)))
                                .active(|s| s.opacity(0.84))
                                .on_click(move |_, _, cx| {
                                    s_c.update(cx, |s, cx| {
                                        s.select_proxy(g.clone(), n.clone(), cx);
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
                                        .child(quick_node_label(node_name, nested, selected, &node_theme, selection_text))
                                        .when(selected && !testable, |el| {
                                            el.child(svg_icon("icons/check.svg", tk::TEXT_SECTION, selection_text))
                                        })
                                        .when(testable, |el| {
                                            el.child(
                                                div()
                                                    .id(("home-node-delay-btn", pair_hash))
                                                    .w(ui_rem(
                                                        if delay.is_some() || node_testing {
                                                            tk::QUICK_NODE_DELAY_W
                                                        } else {
                                                            tk::CONTROL_H
                                                        },
                                                    ))
                                                    .h(ui_rem(tk::CONTROL_H))
                                                    .flex_shrink_0()
                                                    .px(ui_rem(4.0))
                                                    .py(ui_rem(2.0))
                                                    .rounded(ui_rem(tk::RADIUS_INNER))
                                                    .flex()
                                                    .items_center()
                                                    .justify_end()
                                                    .hover(|s| s.bg(node_theme.control_bg()))
                                                    .tooltip(move |_w, cx| {
                                                        let t = tip.to_string();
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
                                                    .child(
                                                        if node_testing || delay.is_some() {
                                                            render_delay_label(
                                                                format!(
                                                                    "home-node-{pair_hash}"
                                                                ),
                                                                delay,
                                                                node_testing,
                                                                node_gen,
                                                                reduce_motion,
                                                                node_theme.delay_color(delay),
                                                                tk::TEXT_BODY,
                                                                node_theme.accent,
                                                            )
                                                        } else {
                                                            div()
                                                                .relative()
                                                                .when(selected, |el| el.child(div().absolute().inset_0().group_hover("quick-node", |st| st.opacity(0.)).child(svg_icon("icons/check.svg", tk::TEXT_NAV, selection_text))))
                                                                .child(div().opacity(0.)
                                                                .group_hover(
                                                                    "quick-node",
                                                                    |st| st.opacity(1.),
                                                                )
                                                                .child(svg_icon(
                                                                    "icons/gauge.svg",
                                                                    tk::TEXT_SUBTITLE,
                                                                    node_theme.text_muted,
                                                                )))
                                                                .into_any_element()
                                                        },
                                                    ),
                                            )
                                        }),
                                ),
                            node_name.clone(),
                            Some(card_sub),
                            tooltip_colors,
                        )
                    };
                    let grid = move || div().w_full().grid().grid_cols(quick_node_cols as u16)
                        .gap_x(ui_rem(tk::GAP_TOOLBAR));
                    let content = if row_count <= tk::QUICK_NODE_ROWS {
                        grid().gap_y(ui_rem(tk::GAP_COMPACT))
                            .children(nodes.iter().map(|&i| render_node(store, active_group, &active_group.all[i])))
                            .into_any_element()
                    } else {
                        let scroll = grid_scroll.0.borrow().base_handle.clone();
                        let store_nodes = store_nav.clone();
                        uniform_list(("home-proxy-nodes-scroll", g_hash), row_count, move |range, _, cx| {
                            let store = store_nodes.read(cx);
                            let Some(group) = store.proxies.groups.iter().find(|g| g.name == group_name) else {
                                return Vec::new();
                            };
                            range.map(|row| {
                                let start = row * quick_node_cols;
                                let end = (start + quick_node_cols).min(nodes.len());
                                grid().h(ui_rem(tk::QUICK_NODE_H + tk::GAP_COMPACT))
                                    .pb(ui_rem(tk::GAP_COMPACT))
                                    .children(nodes[start..end].iter().filter_map(|&i| {
                                        Some(render_node(store, group, group.all.get(i)?))
                                    }))
                            }).collect()
                        })
                        .track_scroll(&grid_scroll)
                        .w_full().h(ui_rem(tk::QUICK_GRID_H))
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
                        reduce_motion,
                        format!("home-nodes-grid-{g_hash}"),
                        150,
                        |el, d| el.opacity(0.45 + 0.55 * d),
                    )
                }
            };

            let all_proxies = i18n.home_all_proxies;
            let group_names: Vec<_> = selector_groups.iter().map(|g| g.name.clone()).collect();
            let group_store = store_entity.clone();
            let group_title = Button::new("home-group-selector")
                .ghost()
                .small()
                .pl_0()
                .h(ui_rem(tk::CONTROL_H))
                .max_w(ui_rem((detail_w - tk::QUICK_NODE_MIN_W).max(tk::CONTROL_H)))
                .child(render_node_label(&active_group_name, tk::TEXT_SECTION,
                    FontWeight::SEMIBOLD, theme.text_primary, theme.accent))
                .dropdown_caret(true)
                .dropdown_menu(move |menu, window, _| {
                    let mut menu = menu.min_w(ui_px(tk::QUICK_NODE_MIN_W, window))
                        .max_w(ui_px(tk::HOME_STATUS_W, window))
                        .max_h(ui_px(tk::QUICK_GRID_H, window))
                        .scrollable(true);
                    for name in &group_names {
                        let store = group_store.clone();
                        let target = name.clone();
                        menu = menu.item(PopupMenuItem::new(name.clone())
                            .checked(name == &current_group)
                            .on_click(move |_, _, cx| {
                                store.update(cx, |s, cx| s.select_proxy_group(target.clone(), cx));
                            }));
                    }
                    menu
                });
            let testing = store.testing_groups.contains(&active_group_name);
            let test_store = store_entity.clone();
            let view_all = render_text_button("home-all-proxies-btn", all_proxies, theme, move |_, _, cx| {
                store_nav.update(cx, |s, cx| s.open_proxy_group(g_nav.clone(), cx));
            })
            .text_size(ui_rem(tk::TEXT_LABEL))
            .text_color(accent_text)
            .px(ui_rem(tk::GAP_INLINE))
            .gap(ui_rem(tk::GAP_INLINE))
            .child(svg_icon("icons/arrow-right.svg", tk::TEXT_NAV, accent_text));
            let actions = div().flex().items_center().gap(ui_rem(tk::GAP_COMPACT))
                .child(with_tooltip(render_loading_secondary_button(
                    format!("home-test-group-{g_hash}"), "icons/gauge.svg",
                    if testing { i18n.proxies_testing } else { i18n.home_test_group },
                    testing, reduce_motion, theme, move |_, _, cx| {
                        if !testing {
                            test_store.update(cx, |s, cx| s.test_group_delay(active_group_name.clone(), cx));
                        }
                    }).bg(transparent_black()).text_color(accent_text).text_size(ui_rem(tk::TEXT_LABEL)).px(ui_rem(tk::GAP_INLINE)),
                    i18n.proxies_test_group_tip, None, tooltip_colors))
                .child(with_tooltip(view_all, i18n.home_all_proxies_tip, None, tooltip_colors));
            let toolbar = home_toolbar().child(group_title).child(actions);
            card(theme).min_w_0().flex().flex_col().gap(ui_rem(tk::CARD_PX))
                .when(lower_split, |el| el.flex_1())
                .when(!lower_split, |el| el.w_full())
                .child(toolbar).child(nodes_body)
        })
    } else {
        None
    };

    let services = is_connected.then(|| {
        let retest_tip = i18n.home_service_test_retest_tip;
        let probes = div()
            .w_full()
            .grid()
            .grid_cols(2)
            .gap(ui_rem(tk::GAP_COMPACT))
            .children(service_probes.into_iter().map(|entry| {
                render_service_probe_tile(
                    entry,
                    store_entity,
                    retest_tip,
                    !lower_split && card_inner_w < tk::HOME_STATUS_W - 2. * tk::CARD_PX,
                    reduce_motion,
                    theme,
                    i18n,
                )
            }));
        let test = render_loading_secondary_button(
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
        )
        .bg(transparent_black())
        .text_color(accent_text)
        .text_size(ui_rem(tk::TEXT_LABEL))
        .px(ui_rem(tk::GAP_INLINE));
        card(theme)
            .w_full()
            .flex()
            .flex_col()
            .gap(ui_rem(tk::GAP_COMPACT))
            .child(
                home_toolbar()
                    .child(home_heading(i18n.home_service_test))
                    .child(with_tooltip(
                        test,
                        i18n.home_service_test_all_tip,
                        None,
                        tooltip_colors,
                    )),
            )
            .child(probes)
    });

    let mut mode_selector =
        render_segmented("home-mode-seg", Some(mode_idx), 3, reduce_motion, theme)
            .when(horizontal_controls, |el| el.flex_1().min_w_0())
            .when(!horizontal_controls, |el| el.w_full())
            .h(ui_rem(tk::HOME_MODE_H));
    for (target, id, label, tip) in [
        (
            RoutingMode::Rule,
            "home-mode-rule",
            i18n.mode_rule,
            i18n.home_mode_rule_tip,
        ),
        (
            RoutingMode::Global,
            "home-mode-global",
            i18n.mode_global,
            i18n.home_mode_global_tip,
        ),
        (
            RoutingMode::Direct,
            "home-mode-direct",
            i18n.mode_direct,
            i18n.home_mode_direct_tip,
        ),
    ] {
        let store = store_entity.clone();
        let segment = render_segment(id, label, mode == target, theme, move |_, _, cx| {
            store.update(cx, |st, cx| st.set_routing_mode(target, cx));
        })
        .px(ui_rem(tk::GAP_INLINE))
        .text_size(ui_rem(tk::TEXT_LABEL))
        .when(mode == target, |el| {
            el.text_color(accent_text).font_weight(FontWeight::SEMIBOLD)
        });
        mode_selector = mode_selector.child(with_tooltip(segment, tip, None, tooltip_colors));
    }
    let secondary_controls = if !is_connected || can_control_any {
        let show_proxy = !is_connected || caps.can_control_sysproxy;
        let show_tun = !is_connected || caps.can_control_tun;
        let toggle = |id: &'static str,
                      label: &'static str,
                      enabled,
                      busy,
                      tip: &'static str,
                      subtitle,
                      action: fn(&mut AppStore, &mut Context<AppStore>)| {
            let control = if is_connected {
                let store = store_entity.clone();
                render_pending_toggle(id, enabled, busy, reduce_motion, theme, move |_, _, cx| {
                    store.update(cx, action);
                })
            } else {
                render_ios_toggle(id, false, true, reduce_motion, theme, |_, _, _| {})
            };
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(ui_rem(tk::TITLE_GAP))
                .px(ui_rem(tk::GAP_COMPACT))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(ui_rem(tk::TITLE_GAP))
                        .when(!is_connected, |el| el.opacity(0.55))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(ui_rem(tk::TEXT_LABEL))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(theme.text_primary)
                                .child(label),
                        ),
                )
                .child(with_tooltip(
                    control.flex_shrink_0(),
                    tip,
                    subtitle,
                    tooltip_colors,
                ))
        };
        div()
            .when(!horizontal_controls, |el| el.w_full())
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .when(show_proxy, |el| {
                el.child(toggle(
                    "home-sysproxy-toggle",
                    i18n.home_system_proxy,
                    sysproxy_enabled,
                    sysproxy_busy,
                    i18n.home_sysproxy_tip,
                    is_connected.then(|| {
                        format!(
                            "127.0.0.1:{}",
                            if store.core_config.mixed_port > 0 {
                                store.core_config.mixed_port
                            } else {
                                store.preferences.managed_mixed_port
                            }
                        )
                    }),
                    AppStore::toggle_system_proxy,
                ))
            })
            .when(show_proxy && show_tun, |el| {
                el.child(div().w(px(1.)).h(ui_rem(17.)).bg(theme.hairline()))
            })
            .when(show_tun, |el| {
                el.child(toggle(
                    "home-tun-toggle",
                    "TUN",
                    tun_enabled,
                    tun_busy,
                    i18n.home_tun_tip,
                    None,
                    AppStore::toggle_tun,
                ))
            })
            .into_any_element()
    } else {
        let tip = i18n.home_managed_externally.to_string();
        let s_switch_mgd = store_entity.clone();
        let container = div()
            .id("home-external-mode-pill")
            .flex()
            .items_center()
            .flex_wrap()
            .gap(ui_rem(tk::GAP_COMPACT))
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
    };
    let controls = div()
        .debug_selector(|| "home-controls".into())
        .flex()
        .flex_shrink_0()
        .when(side_by_side, |el| el.w(ui_rem(tk::HOME_MODE_W)))
        .when(!side_by_side, |el| el.w_full())
        .when(!horizontal_controls, |el| {
            el.flex_col().min_h(ui_rem(tk::HOME_HERO_H))
        })
        .when(horizontal_controls, |el| {
            el.items_center().gap(ui_rem(tk::GAP_COMPACT))
        })
        .child(mode_selector)
        .child(secondary_controls);
    // Keep the plot (including its hover state) across unrelated animation frames.
    let chart_key = gpui::hash(&(
        theme.chart_download, theme.chart_upload, theme.text_primary, theme.text_muted,
        theme.card_bg(), theme.border, theme.is_dark, zoom.to_bits(),
        store.preferences.effective_locale(), store.telemetry_epoch,
    ));
    let traffic_chart = window.use_keyed_state(("home-chart", chart_key), cx, |_, cx| {
        cx.subscribe(store_entity, |_: &mut HomeChart, _, _: &crate::state::TrafficUpdated, cx| {
            cx.notify();
        }).detach();
        HomeChart { store: store_entity.clone(), theme: theme.clone(), i18n, zoom, download_color }
    });
    let logo = mark.update(cx, |mark, cx| {
        mark.render(region.as_deref(), mark_w, theme, reduce_motion, window, cx)
    });
    let (roundness, pause) = power_morph.update(cx, |(plate, glyph), cx| {
        let now = cx.background_executor().now();
        (
            plate.sample(is_connected || is_starting, reduce_motion, now, window),
            glyph.sample(is_connected, reduce_motion, now, window),
        )
    });
    let click_orbit = orbit.clone();
    let power_btn = with_tooltip(
        render_play_pause_button(
            "home-hero-power-btn",
            roundness,
            pause,
            is_starting || sysproxy_busy || tun_busy,
            reduce_motion,
            theme,
            move |_, _, cx| {
                if !is_connected && !reduce_motion && !cx.reduce_motion() {
                    click_orbit.update(cx, |orbit, cx| {
                        orbit.start(cx.background_executor().now());
                        cx.notify();
                    });
                }
                store_power.update(cx, |s, cx| s.toggle_proxy_power(cx));
            },
        ),
        power_tip,
        None,
        tooltip_colors,
    );
    let status = div().flex_1().min_w_0().child(status_info);
    let row = || {
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(ui_rem(tk::CARD_PX))
    };
    let phase = if is_connected {
        Phase::Running
    } else if is_starting {
        Phase::Starting
    } else {
        Phase::Idle
    };
    let backdrop = orbit.update(cx, |orbit, cx| {
        orbit.render(phase, theme.accent, reduce_motion, window, cx)
    });
    let status_row = row()
        .debug_selector(|| "home-status-row".into())
        .relative()
        .child(backdrop)
        .gap(ui_rem(hero_gap))
        .when(side_by_side, |el| el.pl(ui_rem(tk::CONTROL_PX)))
        .pr(ui_rem(tk::HOME_ACTION_INSET))
        .child(logo)
        .child(status);
    let status_body = if side_by_side {
        status_row
            .child(controls)
            .child(div().ml(ui_rem(tk::CARD_PX)).child(power_btn))
    } else {
        row()
            .flex_col()
            .child(status_row.child(power_btn))
            .children(compact_exit)
            .child(controls)
    };

    let paired = !split && card_inner_w >= tk::TRAFFIC_PAIR_W;
    let metrics = div()
        .when(paired, |el| el.grid().grid_cols(2))
        .gap(ui_rem(tk::GAP_TOOLBAR))
        .when(!paired, |el| el.flex().flex_col().justify_center())
        .child(traffic_metric_block(
            "icons/arrow-down.svg",
            download_color,
            i18n.home_download,
            down_val,
            down_unit,
            i18n.home_total_prefix,
            down_total,
            theme,
        ))
        .when(!paired, |el| {
            el.child(div().h(px(1.)).w_full().bg(theme.hairline()))
        })
        .child(traffic_metric_block(
            "icons/arrow-up.svg",
            theme.chart_upload,
            i18n.home_upload,
            up_val,
            up_unit,
            i18n.home_total_prefix,
            up_total,
            theme,
        ));
    let summary = |label: &'static str, value: String, divider: bool| {
        let (number, unit) = value.split_once(' ').unwrap_or((&value, ""));
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(ui_rem(tk::GAP_INLINE))
            .when(divider, |el| {
                el.border_l_1()
                    .border_color(theme.hairline())
                    .pl(ui_rem(tk::GAP_TOOLBAR))
            })
            .child(
                div()
                    .truncate()
                    .text_size(ui_rem(tk::TEXT_BODY))
                    .text_color(theme.text_muted)
                    .child(label),
            )
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(ui_rem(tk::GAP_INLINE))
                    .child(
                        metric_digits()
                            .text_size(ui_rem(
                                if number.len() > 4 || card_inner_w < tk::HOME_STATUS_W {
                                    tk::TEXT_SECTION
                                } else {
                                    tk::HOME_STAT_SIZE
                                },
                            ))
                            .text_color(theme.text_primary)
                            .child(number.to_owned()),
                    )
                    .when(!unit.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(ui_rem(tk::TEXT_BODY))
                                .text_color(theme.text_muted)
                                .child(unit.to_owned()),
                        )
                    }),
            )
    };
    let runtime = card(theme)
        .w_full()
        .flex()
        .flex_col()
        .when(lower_split && nodes_card.is_some(), |el| el.flex_grow(1.))
        .gap(ui_rem(tk::GAP_TOOLBAR))
        .child(
            home_toolbar()
                .child(home_heading(i18n.home_status))
                .when_some(uptime_opt, |el, uptime| {
                    el.child(
                        div()
                            .text_size(ui_rem(tk::TEXT_BODY))
                            .text_color(theme.text_muted)
                            .flex()
                            .items_center()
                            .gap(ui_rem(tk::GAP_COMPACT))
                            .child(i18n.home_uptime)
                            .child(div().font_family(platform::DEFAULT_MONO_FONT).child(uptime)),
                    )
                }),
        )
        .child(
            div()
                .grid()
                .grid_cols(3)
                .gap(ui_rem(tk::GAP_COMPACT))
                .child(summary(
                    i18n.home_memory_app,
                    format_bytes_compact(app_mem),
                    false,
                ))
                .child(summary(
                    i18n.home_memory_core,
                    format_bytes_compact(core_mem),
                    true,
                ))
                .child(with_tooltip(
                    summary(
                        i18n.home_active_connections,
                        active_conns_count.to_string(),
                        true,
                    )
                    .id("home-summary-conns")
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .on_click(move |_, _, cx| {
                        store_conns_nav
                            .update(cx, |s, cx| s.set_nav_page(NavPage::Connections, cx));
                    }),
                    i18n.home_conns_tip,
                    None,
                    tooltip_colors,
                )),
        );
    let status_column = div()
        .flex()
        .flex_col()
        .gap(ui_rem(tk::GAP_CARD))
        .when(lower_split && nodes_card.is_some(), |el| {
            el.w(ui_rem(tk::HOME_STATUS_W)).flex_shrink_0()
        })
        .when(!lower_split || nodes_card.is_none(), |el| el.w_full())
        .children(services)
        .child(runtime);
    let trend = div()
        .flex()
        .flex_col()
        .gap(ui_rem(tk::GAP_COMPACT))
        .child(home_heading(i18n.home_traffic_chart))
        .child(traffic_chart.cached(StyleRefinement::default().w_full().h(ui_rem(tk::TRAFFIC_CHART_H))));

    div()
        .p(ui_rem(tk::CONTENT_PAD))
        .text_size(ui_rem(tk::TEXT_LABEL))
        .line_height(relative(tk::HOME_LINE_HEIGHT))
        .flex()
        .flex_col()
        .w_full()
        // Page Header
        .child(render_page_header_sized(
            i18n.home_dashboard_title,
            Some(header_action),
            theme,
            tk::HOME_TITLE_SIZE,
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
                .overflow_hidden()
                .when(side_by_side, |el| el.py(ui_rem(tk::HOME_HERO_PAD_Y)))
                .mt(ui_rem(tk::GAP_CARD))
                .child(motion::smooth_height(
                    "home-status-h",
                    content_w,
                    2.0 * (tk::CONTENT_PAD + tk::CARD_PX),
                    reduce_motion,
                    status_body,
                )),
        )
        .child(
            card(theme)
                .w_full()
                .mt(ui_rem(tk::GAP_CARD))
                .child(home_columns(metrics, trend, split, theme)),
        )
        .child(
            div()
                .w_full()
                .mt(ui_rem(tk::GAP_CARD))
                .flex()
                .when(!lower_split, |el| el.flex_col())
                .gap(ui_rem(tk::GAP_CARD))
                .children(nodes_card)
                .child(status_column),
        )
        .into_any_element()
}

struct HomeChart {
    store: Entity<AppStore>,
    theme: ThemeColors,
    i18n: &'static I18nStrings,
    zoom: f32,
    download_color: Hsla,
}

impl Render for HomeChart {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        TrafficChart::new(
            "home-dual-traffic-chart",
            &self.store.read(cx).traffic_history,
            self.download_color,
            theme.chart_upload,
            theme.text_primary.opacity(if theme.is_dark { 0.07 } else { 0.05 }),
            theme.border.opacity(0.65),
            ThemeColors::readable_on(theme.text_muted, [theme.card_bg()]),
            theme.card_bg(),
            self.i18n,
            theme.is_dark,
            self.zoom,
        )
    }
}

fn render_service_probe_tile(
    entry: ServiceProbeEntry,
    store_entity: &Entity<AppStore>,
    retest_tip: &str,
    stacked: bool,
    reduce_motion: bool,
    theme: &ThemeColors,
    i18n: &'static I18nStrings,
) -> Stateful<Div> {
    let s_tile = store_entity.clone();
    let entry_id = entry.id;
    let tip = format!("{} · {retest_tip}", entry.name);
    // GPUI's svg() applies a single tint. Keep Google's four colors in an image.
    let icon = if entry_id == "google" {
        use std::sync::{Arc, LazyLock};
        static GOOGLE: LazyLock<Arc<Image>> = LazyLock::new(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../../../../assets/services/google.svg").to_vec(),
            ))
        });
        Some(
            img(GOOGLE.clone())
                .size(ui_rem(tk::SERVICE_ICON_SIZE))
                .flex_shrink_0()
                .into_any_element(),
        )
    } else {
        let data: Option<&[u8]> = match entry_id {
            "github" => Some(include_bytes!("../../../../assets/services/github.svg")),
            "youtube" => Some(include_bytes!("../../../../assets/services/youtube.svg")),
            "openai" => Some(include_bytes!("../../../../assets/services/openai.svg")),
            _ => None,
        };
        data.map(|bytes| {
            svg()
                .data(bytes)
                .size(ui_rem(tk::SERVICE_ICON_SIZE))
                .text_color(theme.text_primary)
                .flex_shrink_0()
                .into_any_element()
        })
    };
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
                .text_size(ui_rem(tk::TEXT_BODY))
                .text_color(ThemeColors::readable_on(theme.text_muted, tile_bgs))
                .child(format!("{ms} ms"));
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
            .text_size(ui_rem(tk::TEXT_BODY))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ThemeColors::readable_on(theme.health_error, tile_bgs))
            .child(i18n.home_probe_failed)
            .into_any_element(),
        ServiceProbeStatus::Idle => div()
            .text_size(ui_rem(tk::TEXT_BODY))
            .text_color(ThemeColors::readable_on(theme.text_muted, tile_bgs))
            .child(i18n.home_probe_idle)
            .into_any_element(),
    };

    div()
        .id(("home-service-tile", gpui::hash(&entry_id)))
        .min_w_0()
        .overflow_hidden()
        .px(ui_rem(tk::TRACK_INSET))
        .min_h(ui_rem(tk::HOME_SERVICE_ROW_H))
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
        .justify_center()
        .when(stacked, |el| el.flex_col())
        .gap(ui_rem(tk::TITLE_GAP))
        .children(icon)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(ui_rem(tk::TEXT_LABEL))
                .when(!stacked, |el| el.flex_1())
                .child(entry.name),
        )
        .child(status_el)
}

fn metric_digits() -> Div {
    // Keep digits equally wide without giving decimal points a full digit's width.
    static TABULAR: std::sync::LazyLock<FontFeatures> =
        std::sync::LazyLock::new(|| FontFeatures(vec![("tnum".into(), 1)].into()));
    div()
        .font_family(platform::DEFAULT_UI_FONT)
        .font_features(TABULAR.clone())
        .font_weight(FontWeight::BOLD)
}

#[allow(clippy::too_many_arguments)]
fn traffic_metric_block(
    icon_path: &'static str,
    series_color: Hsla,
    label: &'static str,
    val: String,
    unit: &'static str,
    total_label: &'static str,
    total: String,
    theme: &ThemeColors,
) -> Div {
    let rate_ink = theme.text_muted.blend(theme.text_primary.opacity(tk::HOME_RATE_INK_MIX));
    let rate_size = if val.len() > 6 {
        tk::TEXT_TRAFFIC_RATE_LONG
    } else {
        tk::TEXT_TRAFFIC_RATE
    };
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(ui_rem(tk::GAP_INLINE))
        .text_color(ThemeColors::readable_on(theme.text_muted, [theme.card_bg()]))
        .child(
            div()
                .flex()
                .items_center()
                .gap(ui_rem(tk::GAP_INLINE))
                .text_size(ui_rem(tk::TEXT_BODY))
                .child(svg_icon(icon_path, tk::TEXT_LABEL, series_color))
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(ui_rem(tk::GAP_INLINE))
                .child(
                    metric_digits()
                        .text_size(ui_rem(rate_size))
                        .line_height(ui_rem(tk::HOME_RATE_LINE_H))
                        .text_color(ThemeColors::readable_on(rate_ink, [theme.card_bg()]))
                        .child(val),
                )
                .child(div().text_size(ui_rem(tk::TEXT_BODY)).child(unit)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(ui_rem(tk::GAP_INLINE))
                .text_size(ui_rem(tk::TEXT_SMALL))
                .child(total_label)
                .child(div().font_family(platform::DEFAULT_MONO_FONT).child(total)),
        )
}

fn home_columns(rail: Div, detail: Div, split: bool, theme: &ThemeColors) -> Div {
    div()
        .w_full()
        .flex()
        .when(!split, |el| el.flex_col())
        .when(split, |el| el.flex_row_reverse())
        .gap(ui_rem(if split {
            tk::SECTION_GAP
        } else {
            tk::GAP_TOOLBAR
        }))
        .child(
            rail.min_w_0()
                .border_color(theme.hairline())
                .when(split, |el| {
                    el.w(ui_rem(tk::HOME_RAIL_W))
                        .flex_shrink_0()
                        .pl(ui_rem(tk::CARD_PX))
                        .border_l_1()
                })
                .when(!split, |el| {
                    el.w_full().pb(ui_rem(tk::GAP_TOOLBAR)).border_b_1()
                }),
        )
        .child(
            detail
                .min_w_0()
                .when(split, |el| el.flex_1())
                .when(!split, |el| el.w_full()),
        )
}

fn home_heading(label: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(ui_rem(tk::CONTROL_H))
        .text_size(ui_rem(tk::TEXT_SECTION))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label)
}

fn home_toolbar() -> Div {
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .min_h(ui_rem(tk::CONTROL_H))
        .gap(ui_rem(tk::GAP_COMPACT))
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
