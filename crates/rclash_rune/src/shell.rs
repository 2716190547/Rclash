use super::{profiles::ProfilesTab, Client, Sidebar};
pub(super) use crate::ui::color;
use crate::{
    icons,
    ui::{
        self, button, card, icon_button, icon_el, label, mono_label, motion, page_header,
        press_feel, section_header, segmented, setting_card, setting_row, switch, ButtonKind,
        Palette,
    },
};
use rclash_backend::{ServiceProbeEntry, ServiceProbeStatus};
use rclash_core::{
    config::{SupportedLocale, ThemeMode, CUSTOM_PALETTE_ID},
    formatting::{format_bytes, format_bytes_compact, format_delay},
    i18n::I18nStrings,
    models::{EndpointHealth, RoutingMode},
    navigation::NavPage,
    theme::{NetworkSemanticColors, PaletteSpec},
};
use rclash_state::{
    managed::{HostCommand, LocalStatus},
    ProviderKind,
};
use rune::{
    col, el, row, text, text_input, Color, Curve, Cx, Easing, El, GrowthSpec, ScrollSpec, TextStyle,
};

fn command_home(s: &mut Client) {
    s.navigate(NavPage::Home);
}
fn command_proxies(s: &mut Client) {
    s.navigate(NavPage::Proxies);
}
fn command_profiles(s: &mut Client) {
    s.navigate(NavPage::Profiles);
}
fn command_settings(s: &mut Client) {
    s.navigate(NavPage::Settings);
}
fn command_refresh(s: &mut Client) {
    s.refresh_snapshot();
}
fn command_geodb(s: &mut Client) {
    s.update_geodb();
}
fn command_diff(s: &mut Client) {
    s.preview_diff();
}
fn command_verge(s: &mut Client) {
    s.import_clash_verge();
}

// Mark UI's scalar tokens are independent of GPUI.
#[allow(dead_code, unexpected_cfgs)]
pub(super) mod tk {
    include!("../../../vendor/mark-ui/src/tokens.rs");
    pub use rclash_core::layout::*;
}

const BOTTOM_NAV_H: f32 = 62.;

fn symbol(p: Palette) -> El {
    static INK: rune::Icon = rune::Icon::svg(
        "rclash-symbol-ink",
        include_str!("../../../assets/brand/rclash-symbol-ink.svg"),
    );
    static BRIDGE: rune::Icon = rune::Icon::svg(
        "rclash-symbol-bridge",
        include_str!("../../../assets/brand/rclash-symbol-bridge.svg"),
    );
    // Match GPUI's two tinted masks and keep both in one fixed sidebar slot.
    let size = tk::SIDEBAR_BRAND_ICON;
    el().key("sidebar-symbol")
        .size(size, size)
        .transition(rune::Transition::none())
        .instant_changes()
        .clip_soft(0.)
        .child(icon_el(&INK, size, color(p.text_primary)))
        .child(icon_el(&BRIDGE, size, color(p.accent)).absolute(0., 0.))
}

pub(super) struct Page<'a> {
    pub(super) strings: &'static I18nStrings,
    pub(super) client: &'a Client,
    pub(super) palette: Palette,
    pub(super) colors: NetworkSemanticColors,
}

impl Page<'_> {
    fn header_actions(&self) -> El {
        let p = self.palette;
        let refresh = if self.client.refreshing || self.client.exit_ip_loading {
            el().key("header-refresh")
                .size(tk::CONTROL_H, tk::CONTROL_H)
                .center()
                .child(ui::spinner("header-refresh-spin", 16., color(p.accent)))
        } else {
            icon_button(
                "header-refresh",
                &icons::REFRESH,
                self.strings.home_refresh_tip,
                tk::CONTROL_H,
                16.0,
                color(p.text_muted),
                p,
            )
            .on_press(|s: &mut Client| {
                s.sync_local();
                s.refresh_exit_ip();
                s.refresh_snapshot();
                s.sync_page();
            })
        };
        let mut actions = row().gap(tk::GAP_COMPACT).items_center();
        if self.client.tray_available {
            actions = actions.child(
                icon_button(
                    "home-header-lightweight",
                    &icons::FEATHER,
                    self.strings.home_lightweight_tip,
                    tk::CONTROL_H,
                    16.0,
                    color(p.text_muted),
                    p,
                )
                .on_press(|s: &mut Client| s.app.close()),
            );
        }
        actions.child(refresh)
    }

    pub(super) fn action(
        &self,
        key: String,
        title: impl Into<String>,
        active: bool,
        run: impl Fn(&mut Client) + 'static,
    ) -> El {
        button(
            key,
            None,
            title,
            tk::CONTROL_H,
            if active {
                ButtonKind::Tinted
            } else {
                ButtonKind::Secondary
            },
            self.palette,
            run,
        )
    }

    fn nav_icon(target: NavPage) -> &'static rune::Icon {
        match target {
            NavPage::Home => &icons::HOUSE,
            NavPage::Proxies => &icons::GLOBE,
            NavPage::Profiles => &icons::LAYERS,
            NavPage::Connections => &icons::ACTIVITY,
            NavPage::Rules => &icons::LIST_FILTER,
            NavPage::Logs => &icons::TERMINAL,
            NavPage::Settings => &icons::SETTINGS,
        }
    }

    fn navigation(&self, collapsed: bool, narrow: bool) -> El {
        let p = self.palette;
        let pages: &[NavPage] = if narrow {
            &NavPage::PRIMARY
        } else {
            &NavPage::ALL
        };
        let group = if narrow {
            "bottom-nav-thumb"
        } else {
            "sidebar-nav-thumb"
        };
        let mut nav = if narrow {
            row()
                .w_full()
                .h(BOTTOM_NAV_H)
                .gap(4.0)
                .px(6.0)
                .py(5.0)
                .fill(color(p.sidebar_bg()))
                .border_sides([1.0, 0.0, 0.0, 0.0], p.hairline())
        } else if collapsed {
            col().w_full().gap(tk::NAV_GAP).items_center()
        } else {
            col().w_full().gap(tk::NAV_GAP).px(tk::GAP_COMPACT)
        };
        let radius = if collapsed {
            tk::NAV_COLLAPSED_RADIUS
        } else {
            tk::RADIUS
        };
        let selection = p.sidebar_selection_bg();
        let selected_ink = color(rclash_core::theme::readable(p.accent, &[selection], 4.5));
        let normal_ink = color(rclash_core::theme::readable(
            p.text_muted,
            &[p.sidebar_bg()],
            4.5,
        ));
        for &target in pages {
            let active = if narrow {
                self.client.page.primary() == target
            } else {
                self.client.page == target
            };
            let title = target.title(self.strings);
            let fg = if active { selected_ink } else { normal_ink };
            let mut item = if narrow {
                col().grow(1.0).shrink().h(52.0).gap(2.0).center()
            } else if collapsed {
                row().w(tk::NAV_COLLAPSED_W).h(tk::NAV_ITEM_H).center()
            } else {
                row()
                    .w_full()
                    .h(tk::NAV_ITEM_H)
                    .items_center()
                    .gap(10.0)
                    .px(10.0)
            };
            item = item
                .key(format!("nav-{target:?}"))
                .role("tab")
                .label(title)
                .checked(active)
                .focusable(true)
                .radius(radius)
                .continuous_corners()
                .hover_fill(if active {
                    Color::TRANSPARENT
                } else {
                    p.sidebar_hover_bg()
                })
                .press_scale(0.97)
                .press_motion(Curve::tween(0.08, Easing::EASE_OUT), motion::SNAP)
                .motion(motion::SNAP)
                .on_press(move |s: &mut Client| s.navigate(target));
            if active {
                item = item.child(
                    el().key(format!("{group}-active-pill"))
                        .matched(group)
                        .matched_in_place()
                        .matched_motion(motion::slide())
                        .absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .radius(radius)
                        .continuous_corners()
                        .fill(color(selection)),
                );
            }
            // Inserting the matched pill must not remount the icon or its label.
            item = item.child(
                icon_el(
                    Self::nav_icon(target),
                    if narrow { 18.0 } else { tk::SIDEBAR_NAV_ICON },
                    fg,
                )
                .key("nav-icon")
                .transition(rune::Transition::none()),
            );
            if collapsed {
                item = item.help(title);
            } else {
                let size = if narrow { 10.5 } else { tk::TEXT_NAV };
                let mut caption = label(title, size, if active { 600. } else { 500. }, fg)
                    .key("nav-label")
                    .transition(rune::Transition::none());
                if !narrow {
                    caption = caption.grow(1.).min_w(0.).truncate_fade();
                }
                item = item.child(caption);
            }
            nav = nav.child(item);
        }
        nav
    }

    pub(super) fn section(&self, title: &'static str) -> El {
        label(
            title,
            tk::TEXT_SECTION,
            650.0,
            color(self.palette.text_primary),
        )
    }

    pub(super) fn line(&self, title: impl Into<String>, value: impl Into<String>) -> El {
        let title = title.into();
        let value = value.into();
        row()
            .w_full()
            .h(tk::TABLE_ROW_H + 4.0)
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(
                label(title, tk::TEXT_LABEL, 500.0, color(self.palette.text_muted)).truncate_fade(),
            )
            .child(el().grow(1.0))
            .child(
                label(
                    value,
                    tk::TEXT_LABEL,
                    500.0,
                    color(self.palette.text_primary),
                )
                .shrink()
                .truncate_fade(),
            )
    }

    pub(super) fn link(&self, target: NavPage) -> El {
        self.action(
            format!("open-{target:?}"),
            target.title(self.strings),
            false,
            move |s| s.navigate(target),
        )
    }

    fn scroll(&self) -> El {
        col().w_full().gap(14.0)
    }

    fn active_endpoint_name(&self) -> String {
        self.client
            .endpoints
            .get(self.client.active)
            .and_then(|backend| backend.endpoint())
            .map(|endpoint| endpoint.short_label())
            .unwrap_or_else(|| self.strings.status_disconnected.to_owned())
    }

    fn region_name(&self, code: &str) -> String {
        let zh = self.client.preferences.effective_locale() == SupportedLocale::ZhCn;
        let name = match (code, zh) {
            ("US", true) => "美国",
            ("US", false) => "United States",
            ("SG", true) => "新加坡",
            ("SG", false) => "Singapore",
            ("HK", true) => "中国香港",
            ("HK", false) => "Hong Kong",
            ("TW", true) => "中国台湾",
            ("TW", false) => "Taiwan",
            ("JP", true) => "日本",
            ("JP", false) => "Japan",
            ("KR", true) => "韩国",
            ("KR", false) => "South Korea",
            ("GB", true) => "英国",
            ("GB", false) => "United Kingdom",
            ("DE", true) => "德国",
            ("DE", false) => "Germany",
            ("FR", true) => "法国",
            ("FR", false) => "France",
            ("NL", true) => "荷兰",
            ("NL", false) => "Netherlands",
            ("CA", true) => "加拿大",
            ("CA", false) => "Canada",
            ("AU", true) => "澳大利亚",
            ("AU", false) => "Australia",
            ("IN", true) => "印度",
            ("IN", false) => "India",
            ("RU", true) => "俄罗斯",
            ("RU", false) => "Russia",
            _ => code,
        };
        name.to_owned()
    }

    fn home_status(&self, width: f32) -> (El, Option<El>) {
        let s = self.client;
        let p = self.palette;
        let t = self.strings;
        let health = &s.session.health;
        let connected = matches!(health, EndpointHealth::Connected);
        let compact = width < tk::HOME_MARK_COMPACT_BELOW;
        let tight = width < 475. || (tk::HOME_HERO_INLINE_W..810.).contains(&width);
        let ink = p.health_color(health);
        let status = match health {
            EndpointHealth::Connected => t.home_running,
            _ if s.power_busy() => t.home_action_starting,
            EndpointHealth::Disconnected => t.home_stopped,
            EndpointHealth::Reconnecting => t.status_reconnecting,
            EndpointHealth::RequiresSecret => t.status_requires_secret,
            EndpointHealth::Error(_) => t.status_error,
        };
        let mut badge = row().items_center().gap(tk::GAP_INLINE);
        if !connected {
            badge = badge
                .px(tk::RADIUS)
                .h(20.)
                .radius(tk::RADIUS)
                .fill(p.control_bg());
        }
        let mut line = if compact && connected {
            col().items_start()
        } else {
            row().items_center()
        }
        .gap(tk::GAP_COMPACT)
        .child(
            badge
                .child(ui::pulsing_dot(
                    "home-health-dot",
                    tk::TITLE_GAP,
                    ink,
                    s.power_busy(),
                    s.reduce_motion(),
                ))
                .child(label(
                    status,
                    if connected {
                        tk::TEXT_LABEL
                    } else {
                        tk::TEXT_SMALL
                    },
                    400.,
                    ink,
                )),
        );
        let stack = col()
            .flex_basis(0.)
            .grow(1.)
            .min_w(0.)
            .h(tk::HOME_HERO_H)
            .justify_between();
        if !connected {
            let profile = s
                .profiles
                .index
                .active_profile_or_first()
                .filter(|_| matches!(health, EndpointHealth::Disconnected) && !s.power_busy());
            let name = profile
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| self.active_endpoint_name());
            let note = if profile.is_some() {
                t.home_profile
            } else {
                self.local_status()
            };
            line = line.child(
                label(
                    s.preferences.core_engine.display_name(),
                    tk::TEXT_BODY,
                    400.,
                    color(p.text_muted),
                )
                .shrink()
                .truncate_fade(),
            );
            return (
                stack
                    .child(line)
                    .child(
                        label(
                            name.clone(),
                            if tight {
                                tk::TEXT_SECTION
                            } else {
                                tk::HOME_PROFILE_SIZE
                            },
                            600.,
                            color(p.text_primary),
                        )
                        .help(name)
                        .truncate_fade(),
                    )
                    .child(label(note, tk::TEXT_BODY, 400., color(p.text_muted)).truncate_fade()),
                None,
            );
        }
        if let Some(delay) = s
            .home_selector_group()
            .and_then(|group| s.snapshot.as_ref()?.resolve_node_delay(&group.name))
            .filter(|ms| *ms > 0 && *ms < 65535)
        {
            line = line.child(ui::fade_value(
                mono_label(
                    format!("{delay} ms"),
                    tk::TEXT_BODY,
                    400.,
                    color(p.text_muted),
                ),
                format!("home-delay-{delay}"),
                0.,
            ));
        }
        let exit = s.exit_ip.as_ref();
        let address = exit
            .map(|info| info.ip.as_str())
            .unwrap_or(if s.exit_ip_failed {
                t.home_exit_retry
            } else {
                t.home_exit_loading
            });
        let country = exit
            .map(|info| info.country_code.trim().to_ascii_uppercase())
            .filter(|cc| cc.len() == 2 && cc != "--")
            .map(|cc| self.region_name(&cc));
        let org = exit
            .map(|info| info.org.trim())
            .filter(|org| !org.is_empty() && *org != "—" && *org != address);
        let kind = exit.and_then(|info| info.is_datacenter).map(|dc| {
            if dc {
                t.home_ip_datacenter
            } else {
                t.home_ip_residential
            }
        });
        let details = [country.as_deref(), org, kind]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let summary = if compact && org.is_some() {
            [org, kind]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
        } else {
            details.clone()
        };
        let size = if exit.is_none() {
            tk::TEXT_SUBTITLE
        } else if address.len() > 15 || compact {
            tk::TEXT_SECTION
        } else if tight {
            tk::TEXT_TITLE
        } else {
            tk::HOME_IP_SIZE
        };
        let address_label = if exit.is_some() {
            ui::metric_digits(address, size, color(p.text_primary))
        } else {
            label(address, size, 600., color(p.text_primary))
        };
        let mut ip = row()
            .items_center()
            .shrink()
            .min_w(0.)
            .gap(tk::GAP_COMPACT)
            .role("button")
            .label(address.to_owned())
            .focusable(true)
            .help(format!("{address} · {}", t.home_exit_ip_refresh_tip))
            .opacity(if s.exit_ip_loading { 0.6 } else { 1. })
            .on_press(|s: &mut Client| s.refresh_exit_ip())
            .child(address_label.shrink().truncate_fade());
        if s.exit_ip_loading {
            ip = ip.child(ui::spinner(
                "home-exit-spin",
                tk::TEXT_LABEL,
                color(p.accent),
            ));
        }
        let ip = ui::fade_value(ip, format!("home-ip-{}-{address}", s.route_revision), 4.);
        let org = ui::fade_value(
            label(summary, tk::TEXT_LABEL, 400., color(p.text_muted))
                .help(details)
                .opacity(if s.exit_ip_loading { 0.65 } else { 1. })
                .truncate_fade(),
            format!("home-org-{}-{address}", s.route_revision),
            3.,
        );
        if compact {
            (
                line.flex_basis(0.).grow(1.).min_w(0.),
                Some(
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(tk::GAP_TOOLBAR)
                        .child(ip)
                        .child(org.shrink().min_w(0.)),
                ),
            )
        } else {
            (stack.child(line).child(ip).child(org), None)
        }
    }

    fn home_hero(&self, width: f32, inset: f32) -> El {
        let p = self.palette;
        let s = self.client;
        let t = self.strings;
        let inline = width >= tk::HOME_HERO_INLINE_W;
        let horizontal = !inline && width >= tk::HOME_CONTROLS_INLINE_W;
        let compact = width < tk::HOME_MARK_COMPACT_BELOW;
        let (status, compact_exit) = self.home_status(width);
        let mode = s.session.pending_mode().unwrap_or(s.config.mode);
        let mode_selector = segmented::<Client, RoutingMode>(
            "home-mode-segments",
            mode,
            [
                ("home-mode-rule", RoutingMode::Rule, t.mode_rule),
                ("home-mode-global", RoutingMode::Global, t.mode_global),
                ("home-mode-direct", RoutingMode::Direct, t.mode_direct),
            ],
            true,
            p,
            |s, mode| s.change_mode(mode),
        )
        .h(tk::HOME_MODE_H)
        .opacity(if s.session.capabilities.allow_runtime_config_patch {
            1.0
        } else {
            0.55
        });
        let caps = s.session.capabilities;
        let takeover = match s.local.session.status() {
            LocalStatus::Running(takeover) => Some(takeover),
            _ => None,
        };
        let connected = matches!(s.session.health, EndpointHealth::Connected);
        let show_proxy = !connected || caps.can_control_sysproxy;
        let show_tun = !connected || caps.can_control_tun;
        let mut secondary = row().items_center();
        if show_proxy {
            secondary = secondary.child(self.home_toggle(
                "home-sysproxy",
                t.home_system_proxy,
                takeover.is_some_and(|t| t.system_proxy),
                caps.can_control_sysproxy && takeover.is_some(),
                false,
            ));
        }
        if show_proxy && show_tun {
            secondary = secondary.child(el().w(1.).h(17.).fill(p.hairline()));
        }
        if show_tun {
            secondary = secondary.child(self.home_toggle(
                "home-tun",
                "TUN",
                takeover.is_some_and(|t| t.tun),
                caps.can_control_tun && takeover.is_some(),
                true,
            ));
        }
        if !show_proxy && !show_tun {
            secondary = secondary
                .gap(tk::GAP_COMPACT)
                .help(t.home_managed_externally)
                .child(ui::badge(
                    t.home_external_managed,
                    p.control_bg(),
                    color(p.text_muted),
                ));
            if s.config.tun.as_ref().is_some_and(|tun| tun.enable) {
                secondary = secondary.child(ui::badge(
                    t.home_tun,
                    color(p.selection_bg()),
                    p.selection_text(),
                ));
            }
        }
        let controls = if horizontal {
            row()
                .w_full()
                .items_center()
                .gap(tk::GAP_TOOLBAR)
                .child(mode_selector.flex_basis(0.).grow(1.).min_w(0.))
                .child(secondary.w(tk::HOME_MODE_W))
        } else {
            let controls = col()
                .min_h(tk::HOME_HERO_H)
                .justify_between()
                .child(mode_selector)
                .child(secondary.w_full().py(tk::TITLE_GAP));
            if inline {
                controls.w(tk::HOME_MODE_W)
            } else {
                controls.w_full()
            }
        };

        let power = ui::play_pause_button::<Client>(
            "home-power",
            if s.power_active() {
                t.home_action_stop
            } else {
                t.home_action_start
            },
            ui::PlayButtonStyle {
                size: tk::HERO_ACTION_SIZE,
                icon_size: tk::HERO_ACTION_ICON,
                bg: p.accent,
                fg: if p.accent.relative_luminance() > 0.32 {
                    rclash_core::theme::RgbColor::from_hex(0x1B1B1A)
                } else {
                    rclash_core::theme::RgbColor::from_hex(0xFAF9F6)
                },
                shadow: (1., if p.is_dark { 3. } else { 2.5 }, p.card_shadow()),
            },
            s.power_active(),
            s.power_busy(),
            s.foreground && !s.reduce_motion(),
            |s| s.toggle_power(),
        );

        let height = if compact && compact_exit.is_some() {
            tk::HERO_ACTION_SIZE
        } else {
            tk::HOME_HERO_H
        };
        let mut top = row()
            .w_full()
            .items_center()
            .min_h(height)
            .gap(if compact {
                tk::GAP_TOOLBAR
            } else {
                tk::CONTENT_PAD
            })
            .pl(if inline { tk::CONTROL_PX } else { 0. })
            .pr(tk::HOME_ACTION_INSET)
            .child(crate::connection::orbit(s, p));
        if width >= tk::HOME_MODE_W {
            let mark_w = if compact {
                tk::HOME_MARK_W * tk::HERO_ACTION_SIZE / tk::HOME_HERO_H
            } else {
                tk::HOME_MARK_W
            };
            top = top.child(crate::connection::mark(s, mark_w, p));
        }
        top = top.child(status);
        let mut hero = card(p)
            .key("home-hero")
            .clip_rounded(tk::RADIUS_CARD)
            .px(inset)
            .py(if inline {
                tk::HOME_HERO_PAD_Y
            } else {
                tk::ROW_PY
            })
            .gap(inset);
        hero = if inline {
            hero.child(top.child(controls).child(el().pl(inset).child(power)))
        } else {
            hero.child(top.child(power))
                .children(compact_exit)
                .child(controls)
        };
        if let Some(error) = s
            .error
            .as_deref()
            .or(s.data.error.as_deref())
            .or(s.local.session.error())
        {
            hero = hero.child(
                label(error, tk::TEXT_BODY, 400., p.destructive_text())
                    .help(error.to_owned())
                    .w_full()
                    .truncate_fade(),
            );
        }
        hero
    }

    fn home_toggle(
        &self,
        key: &'static str,
        title: &'static str,
        on: bool,
        enabled: bool,
        tunnel: bool,
    ) -> El {
        let p = self.palette;
        let local = &self.client.local.session;
        let target = match local.pending_command() {
            Some(HostCommand::Tunnel(value)) if tunnel => Some(*value),
            Some(HostCommand::SystemProxy(value)) if !tunnel => Some(*value),
            _ => None,
        };
        let mut control = ui::toggle_track(
            key,
            target.unwrap_or(on),
            title,
            p,
            target.is_some(),
            enabled,
        );
        if enabled && !local.busy() {
            control = control.on_press(move |s: &mut Client| s.toggle_takeover(tunnel));
        }
        row()
            .flex_basis(0.)
            .grow(1.)
            .min_w(0.)
            .items_center()
            .justify_between()
            .gap(tk::TITLE_GAP)
            .px(tk::GAP_COMPACT)
            .child(
                label(title, tk::TEXT_LABEL, 400., color(p.text_primary))
                    .opacity(if enabled { 1. } else { 0.55 })
                    .min_w(0.)
                    .shrink()
                    .truncate_fade(),
            )
            .child(control.help(if tunnel {
                self.strings.home_tun_tip
            } else {
                self.strings.home_sysproxy_tip
            }))
    }

    fn quick_node_tile(
        &self,
        snapshot: &rclash_core::models::ProxiesSnapshot,
        group: &rclash_core::models::ProxyGroup,
        name: &str,
    ) -> El {
        let p = self.palette;
        let selected = group.now == name;
        let delay = snapshot.resolve_node_delay(name);
        let pending = self.client.session.selections.pending(&group.name) == Some(name);
        let testing = self.client.session.delays.running.contains(name);
        let key = format!("quick-{}-{name}", group.name);
        let indicator = if pending || testing {
            ui::pulsing_bar(
                format!("{key}-pulse"),
                36.,
                10.,
                ui::alpha(p.accent, 0.45),
                self.client.reduce_motion(),
            )
        } else if let Some(ms) = delay {
            ui::fade_value(
                mono_label(
                    format_delay(Some(ms)),
                    tk::TEXT_BODY,
                    500.,
                    p.delay_color(delay),
                ),
                format!("{key}-delay-{ms}"),
                0.,
            )
        } else if selected {
            icon_el(&icons::CHECK, tk::TEXT_SECTION, p.selection_text())
        } else {
            icon_el(&icons::GAUGE, tk::TEXT_SECTION, color(p.text_muted)).group_opacity(0., 1.)
        };
        let ink = if selected {
            p.selection_text()
        } else {
            color(p.text_primary)
        };
        let group_name = group.name.clone();
        let node_name = name.to_owned();
        let nested = snapshot.groups.iter().any(|g| g.name == name);
        let parts = rclash_state::proxies::quick_node_parts(name).filter(|_| !nested);
        let title = parts.map_or(name, |(place, _)| place);
        let select = press_feel(
            row()
                .key(key.clone())
                .role("radio")
                .label(format!("{} {name}", group.name))
                .help(name.to_owned())
                .checked(selected)
                .focusable(true)
                .h_full()
                .flex_basis(0.)
                .grow(1.)
                .min_w(0.)
                .items_center()
                .pl(tk::CONTROL_PX)
                .gap(tk::GAP_COMPACT)
                .children(
                    nested.then(|| icon_el(&icons::LAYERS, tk::TEXT_SECTION, color(p.text_muted))),
                )
                .child(
                    label(
                        title,
                        tk::TEXT_LABEL,
                        if selected { 600. } else { 400. },
                        ink,
                    )
                    .shrink()
                    .min_w(0.)
                    .truncate_fade(),
                )
                .children(parts.map(|(_, protocol)| {
                    label(protocol, tk::TEXT_SMALL, 400., color(p.text_muted))
                })),
        )
        .on_press(move |s: &mut Client| s.select(group_name.clone(), node_name.clone()));
        let target = name.to_owned();
        let testable = rclash_state::delay::is_testable(name);
        let mut tile = row()
            .key(format!("{key}-tile"))
            .hover_group()
            .motion(motion::SNAP)
            .flex_basis(0.)
            .grow(1.)
            .min_w(0.)
            .h(tk::QUICK_NODE_H)
            .pr(tk::GAP_COMPACT)
            .gap(tk::TITLE_GAP)
            .items_center()
            .radius(tk::RADIUS)
            .fill(color(if selected { p.selection_bg() } else { p.bg }))
            .hover_fill(if selected {
                color(p.selection_bg())
            } else {
                p.control_hover_bg()
            })
            .child(select);
        if testable {
            tile = tile.child(
                ui::icon_button_base(format!("{key}-test"), self.strings.proxies_test_single_tip)
                    .w(if delay.is_some() || testing || pending {
                        tk::QUICK_NODE_DELAY_W
                    } else {
                        tk::CONTROL_H
                    })
                    .h(tk::CONTROL_H)
                    .center()
                    .radius(tk::RADIUS_INNER)
                    .hover_fill(p.control_bg())
                    .child(indicator)
                    .on_press(move |s: &mut Client| s.measure(std::slice::from_ref(&target))),
            );
        } else if selected || pending {
            tile = tile.child(indicator);
        }
        tile
    }

    fn home_quick_nodes(
        &self,
        group: &rclash_core::models::ProxyGroup,
        two_columns: bool,
        inset: f32,
    ) -> El {
        let p = self.palette;
        let t = self.strings;
        let group_name = group.name.clone();
        let row_group = group_name.clone();
        let key_group = group_name.clone();
        let title = label(
            group_name.clone(),
            tk::TEXT_SECTION,
            600.,
            color(p.text_primary),
        )
        .shrink()
        .min_w(0.)
        .truncate_fade();
        let group_title = if rune::popup_menu_supported() {
            row()
                .key("home-group-selector")
                .role("button")
                .focusable(true)
                .label(group_name.clone())
                .help(t.home_quick_proxies)
                .h(tk::CONTROL_H)
                .shrink()
                .min_w(0.)
                .items_center()
                .gap(tk::TITLE_GAP)
                .radius(tk::RADIUS)
                .hover_fill(p.hover_bg())
                .child(title)
                .child(icon_el(
                    &icons::CHEVRON_DOWN,
                    tk::TEXT_BODY,
                    color(p.text_muted),
                ))
                .on_press(|s: &mut Client, tx: &mut rune::Tx| {
                    let (Some(snapshot), Some(current)) =
                        (s.snapshot.as_ref(), s.home_selector_group())
                    else {
                        return;
                    };
                    let groups = rclash_state::proxies::home_selector_groups(
                        snapshot,
                        s.config.mode,
                        &s.preferences,
                    );
                    let menu = rune::PopupMenu::picker(
                        groups.iter().map(|g| (g.name.as_str(), g.name.as_str())),
                        &current.name,
                    );
                    tx.popup_menu(menu, "home-group-selector", |s: &mut Client, picked, _| {
                        if let Some(name) = picked {
                            s.preferences.selected_proxy_group = Some(name.to_owned());
                            s.save_preferences();
                        }
                    });
                })
        } else {
            title
        };
        let actions = row()
            .items_center()
            .gap(tk::GAP_INLINE)
            .child(
                ui::text_action_base("home-test-group", t.home_test_group, p)
                    .child(icon_el(&icons::GAUGE, tk::TEXT_LABEL, color(p.text_muted)))
                    .child(label(
                        t.home_test_group,
                        tk::TEXT_LABEL,
                        500.,
                        p.selection_text(),
                    ))
                    .on_press(|s: &mut Client| {
                        if let Some(group) = s.home_selector_group() {
                            let names = group.all.clone();
                            s.measure(&names);
                        }
                    }),
            )
            .child(
                ui::text_action::<Client>("home-all-proxies", t.home_all_proxies, p, |s| {
                    s.navigate(NavPage::Proxies)
                })
                .child(icon_el(
                    &icons::ARROW_RIGHT,
                    tk::TEXT_LABEL,
                    p.selection_text(),
                )),
            );
        let columns = if two_columns && group.all.len() > 1 {
            2
        } else {
            1
        };
        let rows = group.all.len().div_ceil(columns);
        let step = tk::QUICK_NODE_H + tk::GAP_COMPACT;
        let height = rows.clamp(1, tk::QUICK_NODE_ROWS) as f32 * step - tk::GAP_COMPACT;
        let grid = col()
            .key(format!("quick-scroll-{group_name}"))
            .w_full()
            .h(height)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                col()
                    .w_full()
                    .h(height)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        rows,
                        step,
                        move |_: &Client, index| {
                            format!("quick-row-{key_group}-{columns}-{index}").into()
                        },
                        move |client: &Client, index| {
                            let Some(snapshot) = client.snapshot.as_ref() else {
                                return row();
                            };
                            let Some(group) = snapshot.groups.iter().find(|g| g.name == row_group)
                            else {
                                return row();
                            };
                            let page = Page {
                                client,
                                strings: t,
                                palette: p,
                                colors: p.colors,
                            };
                            let mut line =
                                row().w_full().h(step).items_start().gap(tk::GAP_TOOLBAR);
                            for slot in 0..columns {
                                line = line.child(match group.all.get(index * columns + slot) {
                                    Some(name) => page.quick_node_tile(snapshot, group, name),
                                    None => el().flex_basis(0.).grow(1.),
                                });
                            }
                            line
                        },
                    ),
            );
        let mut toolbar = row()
            .w_full()
            .min_h(tk::CONTROL_H)
            .items_center()
            .justify_between()
            .gap(tk::GAP_COMPACT);
        if !two_columns {
            toolbar = toolbar.flex_wrap();
        }
        card(p)
            .padding(inset)
            .gap(inset)
            .child(toolbar.child(group_title).child(actions))
            .child(grid)
            .key(format!("home-quick-{group_name}"))
            .mount_whole()
            .transition(rune::Transition::none())
    }

    fn runtime_metric(&self, title: &'static str, value: String, divider: bool) -> El {
        let p = self.palette;
        let mut col = col()
            .flex_basis(0.)
            .grow(1.0)
            .min_w(0.0)
            .gap(tk::GAP_INLINE);
        if divider {
            col = col
                .border_sides([0.0, 0.0, 0.0, 1.0], p.hairline())
                .pl(10.0);
        }
        let (number, unit) = value.split_once(' ').unwrap_or((&value, ""));
        let mut metric = row().items_baseline().gap(tk::GAP_INLINE).child(
            ui::metric_digits(number, tk::HOME_STAT_SIZE, color(p.text_primary))
                .shrink()
                .truncate_fade(),
        );
        if !unit.is_empty() {
            metric = metric.child(label(unit, tk::TEXT_BODY, 400., color(p.text_muted)));
        }
        col.child(label(title, tk::TEXT_BODY, 400., color(p.text_muted)).truncate_fade())
            .child(metric.help(value))
    }

    fn home_runtime(&self) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let core_memory = s
            .data
            .memory
            .map(|memory| format_bytes_compact(memory.inuse))
            .unwrap_or_else(|| "—".to_owned());
        let app_memory = if s.app_memory_bytes > 0 {
            format_bytes_compact(s.app_memory_bytes)
        } else {
            "—".to_owned()
        };
        let uptime = s
            .connected_at
            .map(|start| rclash_core::formatting::format_uptime(start.elapsed().as_secs()));
        let heading = row()
            .w_full()
            .items_center()
            .justify_between()
            .gap(10.0)
            .h(tk::CONTROL_H)
            .child(label(
                t.home_status,
                tk::TEXT_SECTION,
                600.,
                color(p.text_primary),
            ))
            .children(uptime.map(|uptime| {
                row()
                    .items_center()
                    .gap(tk::GAP_COMPACT)
                    .child(label(
                        t.home_uptime,
                        tk::TEXT_BODY,
                        400.0,
                        color(p.text_muted),
                    ))
                    .child(mono_label(
                        uptime,
                        tk::TEXT_BODY,
                        400.0,
                        color(p.text_muted),
                    ))
            }));
        card(p)
            .h_full()
            .key("home-runtime")
            .padding(tk::CARD_PX)
            .gap(tk::GAP_TOOLBAR)
            .child(heading)
            .child(
                row()
                    .w_full()
                    .gap(tk::GAP_COMPACT)
                    .child(self.runtime_metric(t.home_memory_app, app_memory, false))
                    .child(self.runtime_metric(t.home_memory_core, core_memory, true))
                    .child(self.runtime_metric(
                        t.home_active_connections,
                        s.data.connections.active_count().to_string(),
                        true,
                    )),
            )
    }

    fn home_service_tile(&self, probe: &ServiceProbeEntry, stacked: bool) -> El {
        let p = self.palette;
        let t = self.strings;
        let status = match probe.status {
            ServiceProbeStatus::Idle => label(t.home_probe_idle, 11.5, 400.0, color(p.text_muted)),
            ServiceProbeStatus::Probing => ui::pulsing_bar(
                format!("probe-pulse-{}", probe.id),
                36.0,
                10.0,
                ui::alpha(p.accent, 0.45),
                self.client.reduce_motion(),
            ),
            ServiceProbeStatus::Ok(ms) => ui::fade_value(
                mono_label(
                    format!("{ms} ms"),
                    tk::TEXT_BODY,
                    500.0,
                    color(p.text_muted),
                ),
                format!("probe-value-{}-{}", probe.id, probe.generation),
                0.,
            ),
            ServiceProbeStatus::Failed => {
                label(t.home_probe_failed, 11.5, 500.0, p.destructive_text())
            }
        };
        let id = probe.id;
        let mark = icons::service_mark(id, tk::SERVICE_ICON_SIZE, color(p.text_primary))
            .unwrap_or_else(|| label(probe.badge, tk::TEXT_SMALL, 600., p.selection_text()));
        let mut name = label(probe.name, tk::TEXT_LABEL, 400., color(p.text_primary))
            .min_w(0.)
            .truncate_fade();
        if !stacked {
            name = name.flex_basis(0.).grow(1.);
        }
        let tile = if stacked {
            col().w_full().py(tk::GAP_COMPACT).items_center()
        } else {
            row()
        };
        tile.key(format!("service-probe-{id}"))
            .role("button")
            .label(probe.name)
            .help(format!(
                "{} · {}",
                probe.name, t.home_service_test_retest_tip
            ))
            .focusable(true)
            .flex_basis(0.)
            .grow(1.)
            .min_w(0.)
            .min_h(if stacked {
                tk::HOME_SERVICE_ROW_H + tk::CONTROL_H
            } else {
                tk::HOME_SERVICE_ROW_H
            })
            .px(tk::TRACK_INSET)
            .clip_soft(0.)
            .gap(tk::TITLE_GAP)
            .center()
            .radius(tk::RADIUS)
            .fill(color(p.surface))
            .hover_fill(p.control_bg())
            .child(mark)
            .child(name)
            .child(status)
            .on_press(move |s: &mut Client| s.probe_services(Some(id)))
    }

    fn home_service_probes(&self, stacked: bool) -> El {
        let p = self.palette;
        let t = self.strings;
        let probing = self
            .client
            .service_probes
            .iter()
            .any(|probe| probe.status == ServiceProbeStatus::Probing);
        let action = ui::text_action_base("home-service-test", t.home_service_test_action, p)
            .help(t.home_service_test_all_tip)
            .child(if probing {
                ui::spinner("service-test-spin", tk::TEXT_LABEL, p.selection_text())
            } else {
                icon_el(&icons::REFRESH, tk::TEXT_LABEL, p.selection_text())
            })
            .child(label(
                if probing {
                    t.home_probe_testing
                } else {
                    t.home_service_test_action
                },
                tk::TEXT_LABEL,
                500.0,
                p.selection_text(),
            ))
            .on_press(|s: &mut Client| s.probe_services(None));
        let mut grid = col().w_full().gap(tk::GAP_COMPACT);
        let columns = if stacked { 1 } else { 2 };
        for chunk in self.client.service_probes.chunks(columns) {
            let mut line = row().w_full().gap(tk::GAP_COMPACT);
            for probe in chunk {
                line = line.child(self.home_service_tile(probe, stacked));
            }
            grid = grid.child(line);
        }
        card(p)
            .key("home-service-probes")
            .padding(tk::CARD_PX)
            .gap(tk::GAP_COMPACT)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(8.0)
                    .h(tk::CONTROL_H)
                    .child(label(
                        t.home_service_test,
                        tk::TEXT_SECTION,
                        600.,
                        color(p.text_primary),
                    ))
                    .child(action),
            )
            .child(grid)
    }

    fn home(&self, width: f32, available_height: f32, narrow: bool) -> El {
        let inset = if narrow {
            tk::NARROW_CARD_PX
        } else {
            tk::CARD_PX
        };
        let inner = width - 2. * inset - 2.;
        let hero = self.home_hero(inner, inset);
        let traffic = self.home_traffic(inner, inset);
        let connected = matches!(self.client.session.health, EndpointHealth::Connected);
        let group = self
            .client
            .home_selector_group()
            .filter(|g| connected && !g.all.is_empty());
        let pair_width = 2. * tk::QUICK_NODE_MIN_W + tk::GAP_TOOLBAR;
        let split = inner >= tk::HOME_STATUS_W + tk::GAP_CARD + pair_width;
        let two_columns = !narrow && inner >= pair_width;
        let mut status = col().gap(tk::GAP_CARD).justify_between();
        if connected {
            status = status.child(self.home_service_probes(width < tk::HOME_STATUS_W));
        }
        let strings = self.strings;
        let palette = self.palette;
        // Keep the region's outer size stable when a counter gains a digit.
        let runtime = self
            .client
            .data
            .runtime_region
            .view("home-counters", move |client: &Client, _| {
                Page {
                    client,
                    strings,
                    palette,
                    colors: palette.colors,
                }
                .home_runtime()
            })
            .w_full()
            .h(2. * (tk::CARD_PX + 1.)
                + tk::CONTROL_H
                + tk::GAP_TOOLBAR
                + 2. * tk::HOME_RATE_LINE_H);
        status = status.child(runtime);
        let lower = if let Some(group) = group {
            let grid = self.home_quick_nodes(group, two_columns, inset);
            if split {
                row()
                    .w_full()
                    .items_stretch()
                    .gap(tk::GAP_CARD)
                    .child(grid.grow(1.).min_w(0.))
                    .child(status.w(tk::HOME_STATUS_W))
            } else {
                col()
                    .w_full()
                    .gap(tk::GAP_CARD)
                    .child(grid)
                    .child(status.w_full())
            }
        } else {
            status.w_full()
        };
        // Give spare height to the plot. Short windows keep the cards' intrinsic
        // minimums and scroll the whole dashboard, including the page header.
        col()
            .w_full()
            .min_h(available_height.max(0.))
            .gap(tk::GAP_CARD)
            .child(hero)
            .child(traffic.grow(1.))
            .child(lower)
    }

    fn diff_preview(&self) -> El {
        let Some(diff) = self.client.diff_preview.as_ref() else {
            return el();
        };
        let summary = format!(
            "+{} / -{} · {} hunks",
            diff.added_lines, diff.removed_lines, diff.total_hunks
        );
        let p = self.palette;
        let mut panel = card(p)
            .padding(14.0)
            .gap(8.0)
            .child(section_header(
                self.strings.profiles_preview_diff,
                None::<String>,
                None,
                p,
            ))
            .child(label(summary, 11.5, 500.0, color(p.text_muted)))
            .child(
                col()
                    .w_full()
                    .padding(10.0)
                    .radius(8.0)
                    .fill(color(p.code_bg))
                    .child(
                        text(diff.unified_patch.clone())
                            .w_full()
                            .wrap()
                            .font(TextStyle::new(tk::TEXT_SMALL, 400.).mono())
                            .color(color(p.text_primary)),
                    ),
            );
        if diff.truncated {
            panel = panel.child(
                label(
                    self.strings.profiles_diff_truncated,
                    11.0,
                    400.0,
                    color(p.text_muted),
                )
                .w_full(),
            );
        }
        panel
    }

    fn profiles(&self) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let tabs = segmented::<Client, ProfilesTab>(
            "profiles-tabs",
            s.profiles_tab,
            [
                (
                    "profiles-tab-managed",
                    ProfilesTab::Managed,
                    t.profiles_tab_managed,
                ),
                (
                    "profiles-tab-endpoints",
                    ProfilesTab::Endpoints,
                    t.profiles_tab_endpoints,
                ),
            ],
            false,
            p,
            |s, tab| s.profiles_tab = tab,
        );
        let mut body = col()
            .w_full()
            .gap(14.0)
            .child(row().w_full().items_center().justify_between().child(tabs));
        match s.profiles_tab {
            ProfilesTab::Managed => {
                body = body
                    .child(self.managed_profiles())
                    .child(self.diff_preview());
                if let Some(version) = &s.session.version {
                    let mut runtime = card(p)
                        .padding(14.0)
                        .gap(4.0)
                        .child(section_header(
                            t.profiles_runtime_config,
                            None::<String>,
                            None,
                            p,
                        ))
                        .child(self.line(t.settings_core_version, version.version.clone()));
                    if s.config.mixed_port > 0 {
                        runtime = runtime.child(
                            self.line(t.profiles_mixed_port, s.config.mixed_port.to_string()),
                        );
                    }
                    body = body.child(runtime);
                }
                if !s.data.proxy_providers.is_empty() {
                    body = body.child(self.providers(ProviderKind::Proxy));
                }
            }
            ProfilesTab::Endpoints => {
                body = body.child(self.endpoints());
            }
        }
        body
    }

    pub(super) fn providers(&self, kind: ProviderKind) -> El {
        let (title, names): (_, Vec<_>) = match kind {
            ProviderKind::Proxy => (
                self.strings.proxies_providers,
                self.client
                    .data
                    .proxy_providers
                    .iter()
                    .map(|p| &p.name)
                    .collect(),
            ),
            ProviderKind::Rule => (
                self.strings.rules_providers_title,
                self.client
                    .data
                    .rule_providers
                    .iter()
                    .map(|p| &p.name)
                    .collect(),
            ),
        };
        if names.is_empty() {
            return el();
        }
        let rules = matches!(kind, ProviderKind::Rule);
        let expanded = !rules || self.client.data.rules_expanded;
        let toggle = rules.then(|| {
            icon_button(
                "rule-providers-toggle",
                &icons::CHEVRON_DOWN,
                title,
                tk::CONTROL_H,
                tk::TEXT_SECTION,
                color(self.palette.text_muted),
                self.palette,
            )
            .rotate(if expanded {
                0.
            } else {
                -std::f32::consts::FRAC_PI_2
            })
            .rotate_motion(motion::slide())
            .on_press(|s: &mut Client| s.data.rules_expanded = !s.data.rules_expanded)
        });
        let panel = card(self.palette)
            .px(tk::CARD_PX)
            .py(tk::ROW_PY)
            .child(section_header(
                title,
                Some(names.len().to_string()),
                toggle,
                self.palette,
            ));
        let mut list = col().w_full().pt(tk::GAP_COMPACT).gap(tk::TITLE_GAP);
        for name in names {
            let busy = self.client.data.refreshing.contains(&(kind, name.clone()));
            let target = name.clone();
            list = list.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(tk::GAP_COMPACT)
                    .child(
                        label(name.clone(), 12.5, 500.0, color(self.palette.text_primary))
                            .shrink()
                            .truncate_fade(),
                    )
                    .child(el().grow(1.))
                    .child(if busy {
                        el().size(tk::CONTROL_H, tk::CONTROL_H)
                            .center()
                            .child(ui::spinner(
                                format!("provider-spin-{name}"),
                                tk::TEXT_SECTION,
                                color(self.palette.accent),
                            ))
                    } else {
                        icon_button(
                            format!("update-{name}"),
                            &icons::REFRESH,
                            self.strings.proxies_refresh,
                            tk::CONTROL_H,
                            tk::TEXT_SECTION,
                            color(self.palette.text_muted),
                            self.palette,
                        )
                        .on_press(move |s: &mut Client| s.refresh_provider(kind, target.clone()))
                    }),
            );
        }
        if rules {
            panel.child(
                col()
                    .key("rules-provider-list")
                    .w_full()
                    .animated_height_auto(expanded, motion::REFLOW)
                    .child(
                        list.max_h(4. * (tk::CONTROL_H + tk::TITLE_GAP))
                            .scroll(ScrollSpec {
                                stick_bottom: false,
                            }),
                    ),
            )
        } else {
            panel.child(list)
        }
    }

    fn settings(&self) -> El {
        let t = self.strings;
        let prefs = &self.client.preferences;
        let zoom = prefs.clamped_zoom();
        let mut themes = row().w_full().gap(tk::GAP_INLINE);
        for (mode, label) in [
            (ThemeMode::System, t.settings_theme_system),
            (ThemeMode::Light, t.settings_theme_light),
            (ThemeMode::Dark, t.settings_theme_dark),
        ] {
            themes = themes.child(self.action(
                format!("theme-{mode:?}"),
                label,
                prefs.theme_mode == mode,
                move |s| {
                    s.preferences.theme_mode = mode;
                    s.save_preferences();
                },
            ));
        }
        let locale = prefs.effective_locale();
        let field = self
            .input(&self.client.delay_url, "delay-url", t.settings_delay_url)
            .on_edit(|s: &mut Client| &mut s.delay_url);
        self.scroll()
            .child(self.section(t.settings_appearance))
            .child(themes)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(tk::GAP_COMPACT)
                    .child(
                        text(t.settings_ui_zoom)
                            .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                            .color(color(self.palette.text_muted)),
                    )
                    .child(el().grow(1.))
                    .child(self.action(
                        "zoom-out".into(),
                        t.settings_zoom_out_tip,
                        zoom <= 0.8,
                        move |s| {
                            s.preferences.ui_zoom = (zoom - 0.1).max(0.8);
                            s.save_preferences();
                        },
                    ))
                    .child(
                        text(format!("{}%", (zoom * 100.0).round() as i32))
                            .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                            .color(color(self.palette.text_primary)),
                    )
                    .child(self.action(
                        "zoom-reset".into(),
                        t.settings_zoom_reset_tip,
                        (zoom - 1.0).abs() < f32::EPSILON,
                        |s| {
                            s.preferences.ui_zoom = 1.0;
                            s.save_preferences();
                        },
                    ))
                    .child(self.action(
                        "zoom-in".into(),
                        t.settings_zoom_in_tip,
                        zoom >= 1.5,
                        move |s| {
                            s.preferences.ui_zoom = (zoom + 0.1).min(1.5);
                            s.save_preferences();
                        },
                    )),
            )
            .child(self.action(
                "reduce-motion".into(),
                t.settings_reduce_motion,
                prefs.reduce_motion,
                |s| {
                    s.preferences.reduce_motion = !s.preferences.reduce_motion;
                    s.save_preferences();
                },
            ))
            .child(self.line(t.settings_language, locale.native_name()))
            .child(
                self.action("language".into(), t.settings_language, false, move |s| {
                    let locales = SupportedLocale::ALL;
                    let index = locales
                        .iter()
                        .position(|l| *l == locale)
                        .unwrap_or_default();
                    s.preferences.locale = Some(locales[(index + 1) % locales.len()]);
                    s.save_preferences();
                }),
            )
            .child(self.line(t.settings_palette, t.palette_name(&prefs.palette)))
            .child(
                self.action("palette".into(), t.settings_palette, false, move |s| {
                    let mut ids = PaletteSpec::ALL_IDS.to_vec();
                    ids.push(CUSTOM_PALETTE_ID);
                    let index = ids
                        .iter()
                        .position(|id| *id == s.preferences.palette)
                        .unwrap_or(ids.len() - 1);
                    s.preferences.palette = ids[(index + 1) % ids.len()].to_owned();
                    s.save_preferences();
                }),
            )
            .child(if prefs.palette == CUSTOM_PALETTE_ID {
                self.action(
                    "reset-custom-palette".into(),
                    t.settings_custom_reset,
                    false,
                    |s| {
                        s.preferences.custom_theme = Default::default();
                        s.save_preferences();
                    },
                )
            } else {
                el()
            })
            .child(self.section(t.settings_delay_test))
            .child(
                row()
                    .w_full()
                    .gap(tk::GAP_COMPACT)
                    .child(field)
                    .child(self.action("save-url".into(), t.settings_save, false, |s| {
                        let value = s.delay_url.text.trim();
                        if !value.is_empty() {
                            s.preferences.delay_test_url = value.to_owned();
                            s.session.chain_delays.invalidate();
                            s.save_preferences();
                        }
                    })),
            )
            .child(self.section(t.settings_core_source))
            .child(
                self.line(
                    t.settings_core_engine,
                    self.client
                        .core_download_status
                        .clone()
                        .unwrap_or_else(|| prefs.core_engine.display_name().to_owned()),
                ),
            )
            .child(self.action(
                "download-core".into(),
                if self.client.core_download_busy {
                    t.settings_core_downloading
                } else {
                    t.settings_core_download
                },
                self.client.core_download_busy
                    || !prefs.core_engine.supports_release_download()
                    || prefs.core_channel == rclash_core::config::CoreChannel::Custom,
                |s| s.download_core(),
            ))
            .child(self.section("桌面"))
            .child(self.action(
                "launch-at-login".into(),
                if self.client.launch_at_login {
                    "关闭登录时启动"
                } else {
                    "登录时启动"
                },
                self.client.launch_at_login,
                |s| s.toggle_launch_at_login(),
            ))
            .child(self.action(
                "check-app-update".into(),
                if self.client.app_update_busy {
                    "正在处理应用更新…"
                } else if self.client.app_update_package.is_some() {
                    "安装 Rclash 应用更新"
                } else if self.client.app_update_release.is_some() {
                    "下载 Rclash 应用更新"
                } else {
                    "检查 Rclash 应用更新"
                },
                self.client.app_update_busy,
                |s| {
                    if s.app_update_package.is_some() {
                        s.install_app_update()
                    } else if s.app_update_release.is_some() {
                        s.download_app_update()
                    } else {
                        s.check_app_update()
                    }
                },
            ))
            .child(if let Some(status) = &self.client.app_update_status {
                self.line("应用更新", status.clone())
            } else {
                el()
            })
            .child(self.section(t.settings_geodb_section))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(tk::GAP_COMPACT)
                    .child(self.action(
                        "update-geodb".into(),
                        if self.client.geodb_busy {
                            t.profiles_importing
                        } else {
                            t.settings_geodb_update
                        },
                        self.client.geodb_busy,
                        |s| s.update_geodb(),
                    ))
                    .child(el().grow(1.))
                    .child(
                        text(
                            self.client
                                .geodb_statuses
                                .iter()
                                .map(|status| {
                                    format!(
                                        "{} {}",
                                        status.name,
                                        if status.exists {
                                            format_bytes(status.size_bytes)
                                        } else {
                                            t.settings_geodb_missing.to_owned()
                                        }
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(" · "),
                        )
                        .shrink()
                        .truncate_fade()
                        .color(color(self.palette.text_muted)),
                    ),
            )
            .child(self.link(NavPage::Logs))
    }

    fn settings_cards(&self) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let prefs = &s.preferences;
        let zh = prefs.effective_locale() == SupportedLocale::ZhCn;
        let zoom = prefs.clamped_zoom();
        let locale = prefs.effective_locale();
        let theme_mode = prefs.theme_mode;
        let reduce_motion = prefs.reduce_motion;
        let palette_id = prefs.palette.clone();
        let launch_at_login = s.launch_at_login;

        let theme_control = segmented::<Client, ThemeMode>(
            "settings-theme-segments",
            theme_mode,
            [
                (
                    "settings-theme-system",
                    ThemeMode::System,
                    t.settings_theme_system,
                ),
                (
                    "settings-theme-light",
                    ThemeMode::Light,
                    t.settings_theme_light,
                ),
                (
                    "settings-theme-dark",
                    ThemeMode::Dark,
                    t.settings_theme_dark,
                ),
            ],
            true,
            p,
            |s, mode| {
                s.preferences.theme_mode = mode;
                s.save_preferences();
            },
        )
        .w(tk::SETTINGS_THEME_W)
        .shrink();
        let zoom_control = row()
            .items_center()
            .gap(4.0)
            .child(
                icon_button(
                    "settings-zoom-out",
                    &icons::MINUS,
                    t.settings_zoom_out_tip,
                    28.0,
                    14.0,
                    color(p.text_muted),
                    p,
                )
                .on_press(move |s: &mut Client| {
                    s.preferences.ui_zoom = (zoom - 0.1).max(0.8);
                    s.save_preferences();
                }),
            )
            .child(
                mono_label(
                    format!("{}%", (zoom * 100.0).round() as i32),
                    12.0,
                    600.0,
                    color(p.text_primary),
                )
                .min_w(42.0)
                .center(),
            )
            .child(
                icon_button(
                    "settings-zoom-reset",
                    &icons::ROTATE_CCW,
                    t.settings_zoom_reset_tip,
                    28.0,
                    14.0,
                    color(p.text_muted),
                    p,
                )
                .on_press(move |s: &mut Client| {
                    s.preferences.ui_zoom = 1.0;
                    s.save_preferences();
                }),
            )
            .child(
                icon_button(
                    "settings-zoom-in",
                    &icons::PLUS,
                    t.settings_zoom_in_tip,
                    28.0,
                    14.0,
                    color(p.text_muted),
                    p,
                )
                .on_press(move |s: &mut Client| {
                    s.preferences.ui_zoom = (zoom + 0.1).min(1.5);
                    s.save_preferences();
                }),
            );
        let reduce_motion_control = switch::<Client>(
            "settings-reduce-motion",
            reduce_motion,
            t.settings_reduce_motion,
            p,
            |s| {
                s.preferences.reduce_motion = !s.preferences.reduce_motion;
                s.save_preferences();
            },
        );
        let language_control = button::<Client>(
            "settings-language-cycle",
            Some(&icons::CHEVRON_RIGHT),
            locale.native_name(),
            28.0,
            ButtonKind::Secondary,
            p,
            move |s| {
                let locales = SupportedLocale::ALL;
                let index = locales
                    .iter()
                    .position(|candidate| *candidate == locale)
                    .unwrap_or_default();
                s.preferences.locale = Some(locales[(index + 1) % locales.len()]);
                s.save_preferences();
            },
        );
        let palette_name = t.palette_name(&palette_id);
        let palette_control = button::<Client>(
            "settings-palette-cycle",
            Some(&icons::PALETTE),
            palette_name,
            28.0,
            ButtonKind::Secondary,
            p,
            move |s| {
                let mut ids = PaletteSpec::ALL_IDS.to_vec();
                ids.push(CUSTOM_PALETTE_ID);
                let index = ids
                    .iter()
                    .position(|id| *id == s.preferences.palette)
                    .unwrap_or(ids.len() - 1);
                s.preferences.palette = ids[(index + 1) % ids.len()].to_owned();
                s.save_preferences();
            },
        );
        let mut palette_row_control = row().items_center().gap(6.0).child(palette_control);
        if palette_id == CUSTOM_PALETTE_ID {
            palette_row_control = palette_row_control.child(button::<Client>(
                "settings-custom-palette-reset",
                Some(&icons::ROTATE_CCW),
                t.settings_custom_reset,
                28.0,
                ButtonKind::Ghost,
                p,
                |s| {
                    s.preferences.custom_theme = Default::default();
                    s.save_preferences();
                },
            ));
        }
        let appearance = vec![
            setting_row(t.settings_theme_mode, "", theme_control, p),
            setting_row(
                t.settings_ui_zoom,
                format!("{}%", (zoom * 100.0).round() as i32),
                zoom_control,
                p,
            ),
            setting_row(
                t.settings_reduce_motion,
                t.settings_reduce_motion_desc,
                reduce_motion_control,
                p,
            ),
            setting_row(
                t.settings_language,
                locale.native_name(),
                language_control,
                p,
            ),
            setting_row(t.settings_palette, palette_name, palette_row_control, p),
        ];

        let delay_field = self
            .input(&s.delay_url, "delay-url", t.settings_delay_url)
            .on_edit(|s: &mut Client| &mut s.delay_url);
        let delay_control = row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(delay_field)
            .child(button::<Client>(
                "settings-save-delay-url",
                Some(&icons::CHECK),
                t.settings_save,
                28.0,
                ButtonKind::Primary,
                p,
                |s| {
                    let value = s.delay_url.text.trim();
                    if !value.is_empty() {
                        s.preferences.delay_test_url = value.to_owned();
                        s.session.chain_delays.invalidate();
                        s.save_preferences();
                    }
                },
            ));

        let core_available = prefs.core_engine.supports_release_download()
            && prefs.core_channel != rclash_core::config::CoreChannel::Custom;
        let core_status = s
            .core_download_status
            .clone()
            .unwrap_or_else(|| prefs.core_engine.display_name().to_owned());
        let core_control = if core_available {
            button::<Client>(
                "settings-download-core",
                Some(&icons::DOWNLOAD),
                if s.core_download_busy {
                    t.settings_core_downloading
                } else {
                    t.settings_core_download
                },
                28.0,
                ButtonKind::Secondary,
                p,
                |s| s.download_core(),
            )
        } else {
            el()
        };

        let launch_control = switch::<Client>(
            "settings-launch-at-login",
            launch_at_login,
            t.settings_launch_at_login,
            p,
            |s| s.toggle_launch_at_login(),
        );
        let update_label = if s.app_update_busy {
            if zh {
                "正在处理应用更新…".to_owned()
            } else {
                "Updating application…".to_owned()
            }
        } else if s.app_update_package.is_some() {
            if zh {
                "安装 Rclash 应用更新".to_owned()
            } else {
                "Install Rclash Update".to_owned()
            }
        } else if s.app_update_release.is_some() {
            if zh {
                "下载 Rclash 应用更新".to_owned()
            } else {
                "Download Rclash Update".to_owned()
            }
        } else if zh {
            "检查 Rclash 应用更新".to_owned()
        } else {
            "Check for Updates".to_owned()
        };
        let update_control = button::<Client>(
            "settings-check-app-update",
            Some(&icons::REFRESH),
            update_label,
            28.0,
            ButtonKind::Secondary,
            p,
            |s| {
                if s.app_update_package.is_some() {
                    s.install_app_update();
                } else if s.app_update_release.is_some() {
                    s.download_app_update();
                } else {
                    s.check_app_update();
                }
            },
        );
        let update_description = s.app_update_status.clone().unwrap_or_else(|| {
            if zh {
                "检查新版本并下载对应安装包".to_owned()
            } else {
                "Check for a new release and download its installer".to_owned()
            }
        });

        let geodb_status = s
            .geodb_statuses
            .iter()
            .map(|status| {
                format!(
                    "{} {}",
                    status.name,
                    if status.exists {
                        format_bytes(status.size_bytes)
                    } else {
                        t.settings_geodb_missing.to_owned()
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(" · ");
        let geodb_control = button::<Client>(
            "settings-update-geodb",
            Some(&icons::DOWNLOAD),
            if s.geodb_busy {
                t.profiles_importing
            } else {
                t.settings_geodb_update
            },
            28.0,
            ButtonKind::Secondary,
            p,
            |s| s.update_geodb(),
        );

        col()
            .w_full()
            .gap(16.0)
            .child(setting_card(t.settings_appearance, appearance, p))
            .child(setting_card(
                t.settings_delay_test,
                vec![setting_row(t.settings_delay_url, "", delay_control, p)],
                p,
            ))
            .child(setting_card(
                t.settings_core_source,
                vec![setting_row(
                    t.settings_core_engine,
                    core_status,
                    core_control,
                    p,
                )],
                p,
            ))
            .child(setting_card(
                if zh { "桌面" } else { "Desktop" },
                vec![
                    setting_row(
                        t.settings_launch_at_login,
                        t.settings_launch_at_login_desc,
                        launch_control,
                        p,
                    ),
                    setting_row("Rclash", update_description, update_control, p),
                ],
                p,
            ))
            .child(setting_card(
                t.settings_geodb_section,
                vec![
                    setting_row(t.settings_geodb_section, geodb_status, geodb_control, p),
                    setting_row(
                        if zh { "日志" } else { "Logs" },
                        "",
                        button::<Client>(
                            "settings-open-logs",
                            Some(&icons::TERMINAL),
                            t.nav_logs,
                            28.0,
                            ButtonKind::Secondary,
                            p,
                            |s| s.navigate(NavPage::Logs),
                        ),
                        p,
                    ),
                ],
                p,
            ))
    }

    fn command_palette(&self) -> El {
        if !self.client.command_palette_open {
            return el();
        }
        let t = self.strings;
        let p = self.palette;
        let query = self.client.command_query.text.trim().to_ascii_lowercase();
        let commands: Vec<(String, &'static rune::Icon, fn(&mut Client))> = vec![
            (t.nav_home.into(), &icons::HOUSE, command_home),
            (t.nav_proxies.into(), &icons::GLOBE, command_proxies),
            (t.nav_profiles.into(), &icons::LAYERS, command_profiles),
            (t.nav_settings.into(), &icons::SETTINGS, command_settings),
            (
                t.command_action_refresh_proxies.into(),
                &icons::REFRESH,
                command_refresh,
            ),
            (
                t.settings_geodb_update.into(),
                &icons::DOWNLOAD,
                command_geodb,
            ),
            (
                t.profiles_preview_diff.into(),
                &icons::FILE_TEXT,
                command_diff,
            ),
            ("Clash Verge".into(), &icons::DOWNLOAD, command_verge),
        ];
        let mut rows = col().w_full().gap(4.0);
        let mut matched = 0usize;
        for (title, ic, action) in commands {
            let title = title.clone();
            if !query.is_empty() && !title.to_ascii_lowercase().contains(&query) {
                continue;
            }
            matched += 1;
            rows = rows.child(
                press_feel(
                    row()
                        .key(format!("command-{title}"))
                        .role("button")
                        .label(title.clone())
                        .focusable(true)
                        .w_full()
                        .h(36.0)
                        .px(10.0)
                        .gap(10.0)
                        .items_center()
                        .radius(8.0)
                        .hover_fill(p.hover_bg())
                        .child(icon_el(ic, 16.0, color(p.text_muted)))
                        .child(
                            label(title, 13.0, 500.0, color(p.text_primary))
                                .grow(1.0)
                                .truncate_fade(),
                        ),
                )
                .on_press(move |s: &mut Client| {
                    action(s);
                    s.close_command_palette();
                }),
            );
        }
        let body = col()
            .w_full()
            .gap(10.0)
            .child(
                self.input(
                    &self.client.command_query,
                    "command-query",
                    t.command_palette_placeholder,
                )
                .on_edit(|s: &mut Client| &mut s.command_query),
            )
            .child(
                col()
                    .w_full()
                    .max_h(320.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(if matched > 0 {
                        rows
                    } else {
                        ui::empty_state(
                            &icons::SEARCH,
                            t.command_empty,
                            t.command_palette_placeholder,
                            None,
                            p,
                        )
                    }),
            );
        ui::modal_shell(
            t.menu_view_command_palette,
            520.0,
            body,
            p,
            |s: &mut Client| s.close_command_palette(),
        )
    }

    pub(super) fn input(
        &self,
        edit: &rune::TextEdit,
        key: &'static str,
        label: &'static str,
    ) -> El {
        let p = self.palette;
        text_input(edit, TextStyle::new(12.5, 400.))
            .key(key)
            .single_line()
            .label(label)
            .placeholder(label, color(p.text_muted))
            .color(color(p.text_primary))
            .grow(1.)
            .shrink()
            .h(32.0)
            .px(10.0)
            .radius(8.0)
            .fill(color(p.surface_alt()))
            .border(1., color(p.border))
            .focus_border(color(p.accent))
    }

    fn sidebar_brand(&self, collapsed: bool) -> El {
        let p = self.palette;
        let mut logo = symbol(p);
        if collapsed {
            logo = logo
                .group_opacity(1., 0.)
                .group_motion(motion::SNAP, motion::SNAP);
        }
        let mut button = press_feel(
            row()
                .key("sidebar-brand-home")
                .role("button")
                .focusable(true)
                .h(tk::HEADER_H)
                .items_center()
                .hover_fill(p.sidebar_hover_bg())
                .hover_motion(motion::SNAP, motion::SNAP)
                .child(logo),
        );
        let brand = row()
            .key("sidebar-brand")
            .w_full()
            .h(tk::HEADER_H)
            .items_center();
        if collapsed {
            button = button
                .label(self.strings.sidebar_expand)
                .help(self.strings.sidebar_expand)
                .w(tk::NAV_COLLAPSED_W)
                .radius(tk::NAV_COLLAPSED_RADIUS)
                .justify_center()
                .hover_group()
                .child(
                    el().key("sidebar-expand-mark")
                        .absolute(0., 0.)
                        .w_full()
                        .h_full()
                        .center()
                        .transition(rune::Transition::none())
                        .group_opacity(0., 1.)
                        .group_motion(motion::SNAP, motion::SNAP)
                        .child(icon_el(
                            &icons::PANEL_LEFT_OPEN,
                            tk::SIDEBAR_TOGGLE_ICON,
                            color(p.text_primary),
                        )),
                )
                .on_press(Client::toggle_sidebar);
            brand.justify_center().child(button)
        } else {
            button = button
                .label("Rclash")
                .grow(1.)
                .min_w(0.)
                .shrink()
                .radius(tk::RADIUS)
                .pl(tk::GAP_COMPACT)
                .gap(tk::GAP_COMPACT)
                .child(
                    label(
                        "Rclash",
                        tk::SIDEBAR_BRAND_TEXT,
                        600.,
                        color(p.text_primary),
                    )
                    .min_w(0.)
                    .truncate_fade(),
                )
                .on_press(command_home);
            brand.px(tk::GAP_COMPACT).child(button).child(
                icon_button(
                    "sidebar-collapse",
                    &icons::PANEL_LEFT_CLOSE,
                    self.strings.sidebar_collapse,
                    tk::CONTROL_H,
                    tk::SIDEBAR_TOGGLE_ICON,
                    color(p.text_muted),
                    p,
                )
                .on_press(Client::toggle_sidebar),
            )
        }
    }

    fn sidebar_footer(&self, expanded: bool) -> El {
        let t = self.strings;
        let s = self.client;
        let p = self.palette;
        let health = match s.session.health {
            EndpointHealth::Connected => t.status_connected,
            EndpointHealth::Disconnected => t.status_disconnected,
            EndpointHealth::Reconnecting => t.status_reconnecting,
            EndpointHealth::RequiresSecret => t.status_requires_secret,
            EndpointHealth::Error(_) => t.status_error,
        };
        let mode = match s.config.mode {
            RoutingMode::Rule => t.mode_rule,
            RoutingMode::Global => t.mode_global,
            RoutingMode::Direct => t.mode_direct,
        };
        let endpoint = s
            .endpoints
            .get(s.active)
            .and_then(|backend| backend.endpoint())
            .map(|endpoint| endpoint.short_label())
            .unwrap_or_else(|| t.status_disconnected.to_owned());
        let mut footer = col()
            .key("sidebar-footer")
            .w_full()
            .gap(tk::GAP_INLINE)
            .border_sides([1., 0., 0., 0.], p.hairline());
        let status = press_feel(
            row()
                .key("sidebar-status")
                .role("button")
                .label(health)
                .help(format!("{endpoint} · {health} · {mode}"))
                .focusable(true)
                .items_center()
                .hover_fill(p.sidebar_hover_bg())
                .child(ui::pulsing_dot(
                    "sidebar-health",
                    tk::TITLE_GAP,
                    p.health_color(&s.session.health),
                    matches!(s.session.health, EndpointHealth::Reconnecting),
                    s.reduce_motion(),
                )),
        )
        .on_press(command_profiles);
        if !expanded {
            return footer.padding(tk::GAP_INLINE).items_center().child(
                status
                    .size(tk::NAV_COLLAPSED_W, tk::NAV_ITEM_H)
                    .radius(tk::NAV_COLLAPSED_RADIUS)
                    .justify_center(),
            );
        }
        footer = footer.padding(tk::GAP_COMPACT);
        if !s.endpoints.is_empty() {
            footer = footer.child(
                press_feel(
                    row()
                        .key("sidebar-endpoint")
                        .role("button")
                        .label(endpoint.clone())
                        .focusable(true)
                        .w_full()
                        .h(30.0)
                        .px(8.0)
                        .gap(8.0)
                        .items_center()
                        .radius(7.0)
                        .hover_fill(p.sidebar_hover_bg())
                        .child(icon_el(&icons::SERVER, 14.0, color(p.text_muted)))
                        .child(
                            label(endpoint, 12.0, 500.0, color(p.text_primary))
                                .grow(1.0)
                                .truncate_fade(),
                        )
                        .child(icon_el(&icons::CHEVRON_RIGHT, 13.0, color(p.text_muted))),
                )
                .on_press(|s: &mut Client| {
                    if s.endpoints.len() > 1 {
                        let next = (s.active + 1) % s.endpoints.len();
                        s.connect(next);
                    } else {
                        s.navigate(NavPage::Profiles);
                    }
                }),
            );
        }
        footer = footer.child(
            status
                .w_full()
                .h(tk::CONTROL_H)
                .px(tk::GAP_COMPACT)
                .gap(tk::GAP_COMPACT)
                .radius(tk::RADIUS)
                .child(
                    label(health, tk::TEXT_BODY, 500., color(p.text_primary))
                        .grow(1.)
                        .min_w(0.)
                        .truncate_fade(),
                )
                .child(label(mode, tk::TEXT_SMALL, 500., color(p.text_muted))),
        );
        if s.local.host.is_some() {
            footer = footer.child(
                label(
                    format!("{} · {}", t.home_local_core, self.local_status()),
                    tk::TEXT_SMALL,
                    400.,
                    color(p.text_muted),
                )
                .w_full()
                .px(tk::GAP_COMPACT)
                .truncate_fade(),
            );
        }
        footer
    }
}

pub(super) fn view(client: &Client, cx: &mut Cx<Client>) -> El {
    let prefs = &client.preferences;
    cx.zoom(prefs.clamped_zoom());
    let system_motion = cx.system_reduced_motion();
    client.system_reduce_motion.set(system_motion);
    cx.reduced_motion(prefs.reduce_motion || system_motion);
    let dark = match prefs.theme_mode {
        ThemeMode::System => cx.system_dark(),
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    };
    let palette = Palette::from(PaletteSpec::resolve_with_custom(
        &prefs.palette,
        dark,
        &prefs.custom_theme,
    ));
    let page = Page {
        client,
        palette,
        colors: palette.colors,
        strings: I18nStrings::for_locale(prefs.effective_locale()),
    };
    let [top, right, bottom, left] = cx.safe_area();
    let (window_width, window_height) = cx.window_size();
    let width = window_width - left - right;
    let bottom_inset = bottom.max(cx.keyboard_inset());
    let layout = if width < tk::BOTTOM_NAV_BREAKPOINT {
        Sidebar::BottomNav
    } else if width < tk::DESKTOP_BREAKPOINT {
        // Only preserve the manual override while we stay in the compact range.
        match client.sidebar.get() {
            compact @ Sidebar::Compact { .. } => compact,
            _ => Sidebar::Compact { collapsed: true },
        }
    } else {
        Sidebar::Desktop
    };
    client.sidebar.set(layout);
    let narrow = matches!(layout, Sidebar::BottomNav);
    let collapsed = match layout {
        Sidebar::Compact { collapsed } => collapsed,
        _ => prefs.sidebar_collapsed,
    };
    let collapsed_w = if cfg!(target_os = "macos") {
        tk::SIDEBAR_COLLAPSED_W_MACOS
    } else {
        tk::SIDEBAR_COLLAPSED_W
    };
    let expanded_w = prefs
        .clamped_sidebar_width()
        .min((width - rclash_core::layout::WINDOW_MIN_W).max(tk::SIDEBAR_MIN_EXPANDED_W));
    let sidebar_w = if narrow {
        0.0
    } else if collapsed {
        collapsed_w
    } else {
        expanded_w
    };
    let pad = if width - sidebar_w < tk::NARROW_PAGE_W {
        tk::NARROW_CONTENT_PAD
    } else {
        tk::CONTENT_PAD
    };
    let sidebar_top = if cfg!(target_os = "macos") {
        top.max(36.0)
    } else {
        top + 10.0
    };
    // The traffic lights occupy the sidebar on desktop, not the page header.
    let top_pad = if cfg!(target_os = "macos") && !narrow {
        tk::CARD_PX
    } else {
        sidebar_top
    };
    let inner = (width - sidebar_w - 2.0 * pad).max(240.0);
    let content_height = (window_height - top_pad - 2.0 * pad - 78.0).max(260.0);
    let body = match client.page {
        NavPage::Home => {
            let nav_height = if narrow { BOTTOM_NAV_H } else { 0. };
            let available = window_height
                - bottom_inset
                - nav_height
                - top_pad
                - pad
                - tk::HEADER_H
                - tk::GAP_CARD;
            page.home(inner, available, width - sidebar_w < tk::NARROW_PAGE_W)
        }
        NavPage::Proxies => page.proxies(inner, content_height),
        NavPage::Profiles => page.profiles(),
        NavPage::Settings => page.settings_cards(),
        NavPage::Connections | NavPage::Rules | NavPage::Logs => {
            page.diagnostics(width - sidebar_w, content_height)
        }
    };
    let title = match client.page {
        NavPage::Home => page.strings.home_dashboard_title,
        NavPage::Proxies => page.strings.nav_proxies,
        NavPage::Profiles => page.strings.nav_profiles,
        NavPage::Connections => page.strings.nav_connections,
        NavPage::Rules => page.strings.nav_rules,
        NavPage::Logs => page.strings.nav_logs,
        NavPage::Settings => page.strings.nav_settings,
    };
    let content = col()
        .w_full()
        .gap(tk::GAP_CARD)
        .child(page_header(
            title,
            (client.page == NavPage::Home).then(|| page.header_actions()),
            palette,
        ))
        .child(body);
    // Each route owns its scroll state. Never composite two full pages during navigation.
    let main_scroll = col()
        .key(format!("main-scroll-{:?}", client.page))
        .mount_whole()
        .transition(rune::Transition::none())
        .w_full()
        .grow(1.0)
        .min_h(0.)
        .shrink()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(col().w_full().px(pad).pt(top_pad).pb(pad).child(content));
    let mut main = col()
        .w_full()
        .h_full()
        .grow(1.0)
        .shrink()
        .fill(color(palette.bg))
        .child(main_scroll);
    if narrow {
        main = main.child(page.navigation(false, true));
    }
    let sidebar = if narrow {
        el()
    } else {
        col()
            .key("desktop-sidebar")
            .animated_width(sidebar_w, motion::SETTLE)
            .hold_landing_width()
            .clip_x()
            .h_full()
            .fill(color(palette.sidebar_bg()))
            .border_sides([0.0, 1.0, 0.0, 0.0], palette.hairline())
            .child(
                col()
                    .w_full()
                    .pt(sidebar_top)
                    .pb(tk::GAP_COMPACT)
                    .gap(tk::TITLE_GAP)
                    .child(page.sidebar_brand(collapsed))
                    .child(page.navigation(collapsed, false)),
            )
            .child(el().grow(1.0))
            .child(page.sidebar_footer(!collapsed))
    };
    let mut root = row()
        .w_full()
        .h_full()
        .pl(left)
        .pr(right)
        .pb(bottom_inset)
        .fill(color(palette.bg))
        .on_window_focus(|s: &mut Client, focused, _| {
            if s.foreground != focused {
                s.foreground = focused;
                if focused {
                    s.sync_local();
                }
                if focused && s.session.backend.is_some() {
                    s.refresh_snapshot();
                }
                s.sync_page();
            }
        })
        .children((!narrow).then_some(sidebar))
        .child(main);
    root = root.child(page.command_palette());
    root
}
