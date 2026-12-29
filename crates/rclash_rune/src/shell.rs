use super::{profiles::ProfilesTab, Client, Sidebar};
pub(super) use crate::ui::color;
use crate::{
    icons,
    ui::{
        self, button, card, icon_button, icon_el, label, mono_label, motion, page_header,
        press_feel, segmented, ButtonKind, Palette,
    },
};
use rclash_backend::{ServiceProbeEntry, ServiceProbeStatus};
use rclash_core::{
    config::{SupportedLocale, ThemeMode},
    formatting::{format_bytes_compact, format_delay},
    i18n::I18nStrings,
    models::{EndpointHealth, RoutingMode},
    navigation::NavPage,
    theme::{NetworkSemanticColors, PaletteSpec},
};
use rclash_state::{
    connection_orbit::Phase,
    managed::{HostCommand, LocalStatus},
    ProviderKind,
};
use rune::{col, el, row, AnimExt, Color, Curve, Cx, Easing, El, GrowthSpec, ScrollSpec};
use rune_kit_core::{ScrollBar, ScrollBarStyle};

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
#[cfg(rclash_desktop)]
fn command_geodb(s: &mut Client) {
    s.update_geodb();
}
fn command_diff(s: &mut Client) {
    s.navigate(NavPage::Profiles);
    s.profiles_tab = ProfilesTab::Managed;
    s.profiles.workspace_open = s.profiles.narrow.get();
    s.ensure_editor_loaded();
    s.profiles.show_diff = true;
    s.preview_diff();
}
#[cfg(rclash_desktop)]
fn command_verge(s: &mut Client) {
    s.navigate(NavPage::Profiles);
    s.import_clash_verge();
}

pub(super) use crate::tk;

fn symbol(key: &'static str, p: Palette) -> El {
    icons::brand_symbol_mark(
        key,
        tk::SIDEBAR_BRAND_ICON,
        color(p.text_primary),
        color(p.accent),
    )
}

pub(super) struct Page<'a> {
    pub(super) strings: &'static I18nStrings,
    pub(super) client: &'a Client,
    pub(super) palette: Palette,
    pub(super) colors: NetworkSemanticColors,
}

impl<'a> Page<'a> {
    fn new(client: &'a Client, strings: &'static I18nStrings, palette: Palette) -> Self {
        Self {
            client,
            strings,
            palette,
            colors: palette.colors,
        }
    }

    // Use the platform picker for small, finite settings. On platforms without
    // popup menus, keep the same choices available via a cycle button.
    pub(super) fn picker<T: Copy + Eq + 'static, const N: usize>(
        &self,
        key: &'static str,
        title: &'static str,
        selected: T,
        choices: [(T, &'static str); N],
        select: impl Fn(&mut Client, T) + Copy + 'static,
    ) -> El {
        let p = self.palette;
        let index = choices
            .iter()
            .position(|&(v, _)| v == selected)
            .unwrap_or(0);
        let current = choices[index].1;
        let native = rune::popup_menu_supported();
        press_feel(
            row()
                .key(key)
                .role("button")
                .focusable(true)
                .label(format!("{title} · {current}"))
                .w(tk::SETTINGS_LANGUAGE_W)
                .shrink()
                .h(p.sizes.control_h)
                .px(tk::GAP_COMPACT)
                .gap(tk::TITLE_GAP)
                .items_center()
                .justify_between()
                .radius(p.sizes.radius)
                .fill(p.control_bg())
                .hover_fill(p.control_hover_bg())
                .child(
                    label(current, p.sizes.text_label, 500., color(p.text_primary))
                        .shrink()
                        .truncate_fade(),
                )
                .child(icon_el(
                    if native {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    p.sizes.text_label,
                    color(p.text_muted),
                )),
        )
        .on_press(move |s: &mut Client, tx: &mut rune::Tx| {
            if !native {
                select(s, choices[(index + 1) % N].0);
                return;
            }
            let menu = rune::PopupMenu::picker(choices.map(|(_, name)| (name, name)), current);
            tx.popup_menu(menu, key, move |s: &mut Client, picked, _| {
                if let Some((value, _)) = choices.iter().find(|(_, name)| Some(*name) == picked) {
                    if *value != selected {
                        select(s, *value);
                    }
                }
            });
        })
    }

    fn header_actions(&self) -> El {
        let p = self.palette;
        let busy = self.client.refreshing || self.client.exit_ip_loading;
        let refresh = if busy {
            el().key("header-refresh")
                .transition(rune::Transition::none())
                .size(p.sizes.control_h, p.sizes.control_h)
                .radius(p.sizes.radius)
                .continuous_corners()
                .center()
                .child(ui::spinning_icon(
                    "header-refresh-spin",
                    &icons::REFRESH,
                    16.,
                    color(p.accent),
                ))
        } else {
            icon_button(
                "header-refresh",
                &icons::REFRESH,
                self.strings.home_refresh_tip,
                p.sizes.control_h,
                16.0,
                color(p.text_primary),
                p,
            )
            .on_press(|s: &mut Client| {
                s.sync_local();
                s.refresh_snapshot();
                s.sync_page();
                s.refresh_exit_ip();
            })
        };
        let actions = row().gap(tk::GAP_COMPACT).items_center();
        #[cfg(rclash_desktop)]
        let actions = if self.client.tray_available {
            actions.child(
                icon_button(
                    "home-header-lightweight",
                    &icons::FEATHER,
                    self.strings.home_lightweight_tip,
                    p.sizes.control_h,
                    16.0,
                    color(p.text_primary),
                    p,
                )
                .on_press(|s: &mut Client| s.enter_lightweight()),
            )
        } else {
            actions
        };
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
            self.palette.sizes.control_h,
            if active {
                ButtonKind::Tinted
            } else {
                ButtonKind::Secondary
            },
            self.palette,
            run,
        )
    }

    fn navigation(&self, collapsed: bool) -> El {
        let p = self.palette;
        let group = "sidebar-nav-thumb";
        let mut nav = if collapsed {
            col().w_full().gap(tk::NAV_GAP).items_center()
        } else {
            col().w_full().gap(tk::NAV_GAP).px(tk::GAP_COMPACT)
        };
        let radius = if collapsed {
            tk::NAV_COLLAPSED_RADIUS
        } else {
            p.sizes.radius
        };
        let selection = p.sidebar_selection_bg();
        let selected_ink = color(rclash_core::theme::readable(p.accent, &[selection], 4.5));
        let normal_ink = color(rclash_core::theme::readable(
            p.text_muted,
            &[p.sidebar_bg()],
            4.5,
        ));
        for target in NavPage::ALL {
            let active = self.client.page == target;
            let title = target.title(self.strings);
            let fg = if active { selected_ink } else { normal_ink };
            let mut item = if collapsed {
                row().w(tk::NAV_COLLAPSED_W).h(p.sizes.nav_item_h).center()
            } else {
                row()
                    .w_full()
                    .h(p.sizes.nav_item_h)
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
                        .transition(rune::Transition::none())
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
                icon_el(ui::nav_icon(target), p.sizes.sidebar_nav_icon, fg)
                    .key("nav-icon")
                    .transition(rune::Transition::none()),
            );
            if collapsed {
                item = item.help(title);
            } else {
                item = item.child(
                    label(
                        title,
                        p.sizes.text_nav,
                        if active { 600. } else { 500. },
                        fg,
                    )
                    .key("nav-label")
                    .transition(rune::Transition::none())
                    .grow(1.)
                    .min_w(0.)
                    .truncate_fade(),
                );
            }
            nav = nav.child(item);
        }
        nav
    }

    pub(super) fn line(&self, title: impl Into<String>, value: impl Into<String>) -> El {
        let title = title.into();
        let value = value.into();
        row()
            .w_full()
            .h(self.palette.sizes.table_row_h + 4.0)
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(
                label(
                    title,
                    self.palette.sizes.text_label,
                    500.0,
                    color(self.palette.text_muted),
                )
                .truncate_fade(),
            )
            .child(el().grow(1.0))
            .child(
                label(
                    value,
                    self.palette.sizes.text_label,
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

    fn home_status(&self, width: f32, power: ui::PowerButtonState) -> (El, Option<El>) {
        let s = self.client;
        let p = self.palette;
        let t = self.strings;
        let health = &s.session.health;
        let connected = matches!(health, EndpointHealth::Connected);
        let starting = power.phase == Phase::Starting;
        let stopping = power.pending && power.phase == Phase::Idle;
        let compact = width < tk::HOME_MARK_COMPACT_BELOW;
        let tight = width < 475. || (tk::HOME_HERO_INLINE_W..810.).contains(&width);
        let managed = s.local.host.is_some()
            && (s.session.backend.is_none() || s.session.capabilities.is_managed);
        let core_note = if s.simulating_connection() {
            "Preview".to_owned()
        } else if managed {
            format!(
                "{} · {}",
                t.home_local_core,
                s.preferences.core_engine.display_name()
            )
        } else {
            t.profiles_tab_endpoints.to_owned()
        };
        // Replace each status in one frame. The IP and provider already have
        // their own value transitions when the lookup completes.
        let stack = col()
            .key(if starting {
                "home-status-starting"
            } else if connected {
                "home-status-connected"
            } else {
                "home-status-idle"
            })
            .transition(rune::Transition::none())
            .flex_basis(0.)
            .grow(1.)
            .min_w(0.)
            .min_h(tk::HOME_HERO_H)
            .justify_between();
        if starting {
            let dot_ink = color(p.accent);
            let badge = row()
                .items_center()
                .gap(tk::GAP_INLINE)
                .px(p.sizes.radius)
                .h(20.)
                .radius(p.sizes.radius)
                .fill(color(p.selection_bg()))
                .child(ui::pulsing_dot(
                    "home-health-dot",
                    tk::TITLE_GAP,
                    dot_ink,
                    true,
                    s.reduce_motion(),
                ))
                .child(label(
                    if managed {
                        t.home_action_starting
                    } else {
                        t.status_reconnecting
                    },
                    p.sizes.text_small,
                    500.,
                    p.selection_text(),
                ));
            let line = row()
                .items_center()
                .gap(tk::GAP_COMPACT)
                .child(badge)
                .children((!compact).then(|| {
                    label(core_note, p.sizes.text_body, 400., color(p.text_muted))
                        .shrink()
                        .truncate_fade()
                }));
            let skel = row()
                .items_center()
                .gap(tk::GAP_COMPACT)
                .child(label(
                    t.home_exit_ip,
                    p.sizes.text_label,
                    400.,
                    color(p.text_muted),
                ))
                .child(ui::pulsing_bar(
                    "home-starting-ip-skeleton",
                    if compact { tk::HERO_ACTION_SIZE } else { 148. },
                    16.,
                    p.control_hover_bg(),
                    s.reduce_motion(),
                ));
            return (
                stack.child(line).child(skel).child(
                    label(
                        if managed {
                            t.home_status_starting
                        } else {
                            t.status_reconnecting
                        },
                        p.sizes.text_body,
                        400.,
                        color(p.text_muted),
                    )
                    .truncate_fade(),
                ),
                None,
            );
        }
        let ink = if stopping {
            color(p.colors.health_reconnecting)
        } else {
            p.health_color(health)
        };
        let status = match health {
            _ if stopping => t.home_action_stop,
            EndpointHealth::Connected => t.home_running,
            EndpointHealth::Disconnected => t.home_stopped,
            EndpointHealth::Reconnecting => t.status_reconnecting,
            EndpointHealth::RequiresSecret => t.status_requires_secret,
            EndpointHealth::Error(_) => t.status_error,
        };
        let mut badge = row().items_center().gap(tk::GAP_INLINE);
        if !connected {
            badge = badge
                .px(p.sizes.radius)
                .h(20.)
                .radius(p.sizes.radius)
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
                    stopping,
                    s.reduce_motion(),
                ))
                .child(label(
                    status,
                    if connected {
                        p.sizes.text_label
                    } else {
                        p.sizes.text_small
                    },
                    400.,
                    ink,
                )),
        );
        if !connected {
            let profile = s.profiles.index.active_profile_or_first().filter(|_| {
                (managed || s.simulating_connection())
                    && matches!(health, EndpointHealth::Disconnected)
            });
            let name = profile
                .map(|profile| profile.name.clone())
                .unwrap_or_else(|| self.active_endpoint_name());
            let note = if profile.is_some() {
                t.home_profile
            } else {
                self.local_status()
            };
            if !compact {
                line = line.child(
                    label(core_note, p.sizes.text_body, 400., color(p.text_muted))
                        .shrink()
                        .truncate_fade(),
                );
            }
            let title = if compact {
                label(name.clone(), p.sizes.text_body, 400., color(p.text_muted))
            } else {
                let size = if tight {
                    p.sizes.text_section
                } else {
                    tk::HOME_PROFILE_SIZE
                };
                label(name.clone(), size, 600., color(p.text_primary))
            }
            .help(name);
            let note = label(note, p.sizes.text_body, 400., color(p.text_muted));
            if compact {
                return (
                    col()
                        .flex_basis(0.)
                        .grow(1.)
                        .min_w(0.)
                        .gap(tk::GAP_COMPACT)
                        .child(line)
                        .child(note.w_full().wrap()),
                    Some(title.w_full().wrap()),
                );
            }
            return (
                stack
                    .child(line)
                    .child(title.truncate_fade())
                    .child(note.truncate_fade()),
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
                    p.sizes.text_body,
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
            .unwrap_or(if s.exit_ip_error.is_some() {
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
        let details = s.exit_ip_error.clone().unwrap_or(details);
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
            p.sizes.text_subtitle
        } else if address.len() > 15 || compact {
            p.sizes.text_section
        } else if tight {
            p.sizes.text_title
        } else {
            tk::HOME_IP_SIZE
        };
        let address_label = if exit.is_some() {
            ui::metric_digits(address, size, color(p.text_primary))
        } else {
            label(address, size, 600., color(p.text_primary))
        };
        let mut ip = row()
            .hover_group()
            .items_center()
            .shrink()
            .min_w(0.)
            .px(6.0)
            .mx(-6.0)
            .py(1.0)
            .gap(tk::GAP_COMPACT)
            .radius(p.sizes.radius)
            .continuous_corners()
            .hover_fill(p.control_hover_bg())
            .role("button")
            .label(address.to_owned())
            .focusable(true)
            .help(format!(
                "{} · {}",
                s.exit_ip_error.as_deref().unwrap_or(address),
                t.home_exit_ip_refresh_tip
            ))
            .opacity(if s.exit_ip_loading { 0.6 } else { 1. })
            .on_press(|s: &mut Client| s.refresh_exit_ip())
            .child(address_label.shrink().truncate_fade());
        if s.exit_ip_loading {
            ip = ip.child(ui::spinning_icon(
                "home-exit-spin",
                &icons::REFRESH,
                p.sizes.text_label,
                color(p.accent),
            ));
        } else {
            ip = ip.child(
                icon_el(&icons::REFRESH, p.sizes.text_label, color(p.text_muted))
                    .group_opacity(0.0, 0.8),
            );
        }
        let mut org = label(summary, p.sizes.text_label, 400., color(p.text_muted))
            .help(details)
            .opacity(if s.exit_ip_loading { 0.65 } else { 1. })
            .truncate_fade();
        // A quick lookup can finish before the placeholder finishes fading in.
        if exit.is_none() && s.exit_ip_loading {
            ip = ip
                .key("home-ip-loading")
                .transition(rune::Transition::none());
            org = org
                .key("home-org-loading")
                .transition(rune::Transition::none());
        } else {
            ip = ui::fade_value(ip, format!("home-ip-{}-{address}", s.route_revision), 4.);
            org = ui::fade_value(org, format!("home-org-{}-{address}", s.route_revision), 3.);
        }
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
        let power_state = s.power_state();
        let (status, compact_details) = self.home_status(width, power_state);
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
        .h(tk::HOME_MODE_H.max(p.sizes.control_h))
        .opacity(
            if s.simulating_connection() || s.session.capabilities.allow_runtime_config_patch {
                1.0
            } else {
                0.55
            },
        );
        let caps = s.session.capabilities;
        let takeover = match s.local.session.status() {
            LocalStatus::Running(takeover) if caps.is_managed => Some(takeover),
            _ => None,
        };
        let connected = matches!(s.session.health, EndpointHealth::Connected);
        let show_proxy = !s.simulating_connection()
            && cfg!(rclash_desktop)
            && (!connected || caps.can_control_sysproxy);
        let show_tun = !s.simulating_connection()
            && cfg!(rclash_desktop)
            && (!connected || caps.can_control_tun);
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
        if !cfg!(rclash_desktop) && (!connected || caps.is_managed) {
            let zh = s.preferences.effective_locale() == SupportedLocale::ZhCn;
            let text = if s.local.host.is_none() {
                if zh {
                    "此构建仅支持远程端点，使用本机 VPN 需安装已签名的真机版"
                } else {
                    "Remote endpoints only. Local VPN requires a signed device build."
                }
            } else if takeover.is_some_and(|t| t.tun) {
                if zh {
                    "本机 VPN 已连接"
                } else {
                    "Local VPN connected"
                }
            } else if s.profiles.index.profiles.is_empty() {
                if zh {
                    "前往配置添加订阅或粘贴 YAML"
                } else {
                    "Add a subscription or paste YAML in Profiles"
                }
            } else {
                self.local_status()
            };
            secondary =
                secondary.child(label(text, p.sizes.text_label, 500., color(p.text_muted)).wrap());
        } else if !s.simulating_connection() && !show_proxy && !show_tun {
            secondary = secondary
                .gap(tk::GAP_COMPACT)
                .help(t.home_managed_externally)
                .child(ui::badge(
                    p,
                    t.home_external_managed,
                    p.control_bg(),
                    color(p.text_muted),
                ));
            if s.config.tun.as_ref().is_some_and(|tun| tun.enable) {
                secondary = secondary.child(ui::badge(
                    p,
                    t.home_tun,
                    color(p.selection_bg()),
                    p.selection_text(),
                ));
            }
        }
        let controls = if s.simulating_connection() {
            if inline {
                mode_selector.w(tk::HOME_MODE_W)
            } else {
                mode_selector
            }
        } else if horizontal {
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

        let action = if s.power_active() {
            t.home_action_stop
        } else {
            t.home_action_start
        };
        // The orbit extends beyond the hit target. Keep it in the card's
        // paint tree so a cached subtree cannot lose the ancestor clip.
        let power_slot = el()
            .key("home-power-slot")
            .transition(rune::Transition::none())
            .size(tk::HERO_ACTION_SIZE, tk::HERO_ACTION_SIZE)
            .child(crate::connection::orbit(power_state, p))
            .child(ui::play_pause_button::<Client>(
                "home-power",
                action,
                p,
                power_state,
                |s, tx| {
                    tx.request_urgent_frame();
                    s.toggle_power();
                },
            ));

        let height = if compact && compact_details.is_some() {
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
            .pr(if compact { 0. } else { tk::HOME_ACTION_INSET });
        let mark_width = if compact {
            tk::HOME_MARK_W * tk::HERO_ACTION_SIZE / tk::HOME_HERO_H
        } else {
            tk::HOME_MARK_W
        };
        top = top
            .child(crate::connection::mark(s, power_state, mark_width, p))
            .child(status);
        let mut hero = card(p)
            .key("home-hero")
            .clip_soft(0.)
            .clip_rounded(p.sizes.radius_card)
            .px(inset)
            .py(if compact {
                inset
            } else if inline {
                tk::HOME_HERO_PAD_Y
            } else {
                tk::ROW_PY
            })
            .gap(inset);
        hero = if inline {
            hero.child(top.child(controls).child(el().pl(inset).child(power_slot)))
        } else {
            hero.child(top.child(power_slot))
                .children(compact_details)
                .child(controls)
        };
        if let Some(error) = s
            .error
            .as_deref()
            .or(s.data.error.as_deref())
            .or(s.local.session.error())
        {
            hero = hero.child(
                label(error, p.sizes.text_body, 400., p.destructive_text())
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
        if !enabled {
            // A disconnected track has no live thumb position to animate from.
            control = control.instant_changes();
        } else if !local.busy() {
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
                label(title, p.sizes.text_label, 400., color(p.text_primary))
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
        let resolved = snapshot.resolve_proxy(name);
        let delay = resolved.delay;
        let failed = delay.is_none()
            && self
                .client
                .session
                .delays
                .failure(resolved.leaf())
                .is_some();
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
                    p.sizes.text_body,
                    500.,
                    p.delay_color(delay),
                ),
                format!("{key}-delay-{ms}"),
                0.,
            )
        } else if failed {
            icon_el(&icons::GAUGE, p.sizes.text_section, p.destructive_text())
        } else if selected {
            icon_el(&icons::CHECK, p.sizes.text_section, p.selection_text())
        } else {
            icon_el(&icons::GAUGE, p.sizes.text_section, color(p.text_muted)).group_opacity(0., 1.)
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
        let auto_title;
        let title = if group.is_auto_node(name) {
            auto_title = format!("♻ {} · {}", self.strings.auto_best_node, resolved.leaf());
            auto_title.as_str()
        } else {
            parts.map_or(name, |(place, _)| place)
        };
        let select =
            press_feel(
                row()
                    .key(key.clone())
                    .role("radio")
                    .label(format!("{} {title}", group.name))
                    .help(
                        if group.is_auto_node(name) {
                            title
                        } else {
                            name
                        }
                        .to_owned(),
                    )
                    .checked(selected)
                    .focusable(true)
                    .h_full()
                    .flex_basis(0.)
                    .grow(1.)
                    .min_w(0.)
                    .items_center()
                    .pl(tk::CONTROL_PX)
                    .gap(tk::GAP_COMPACT)
                    .children((nested && !group.is_auto_node(name)).then(|| {
                        icon_el(&icons::LAYERS, p.sizes.text_section, color(p.text_muted))
                    }))
                    .child(ui::node_label(
                        title,
                        p.sizes.text_label,
                        if selected { 600. } else { 400. },
                        ink,
                        color(p.text_muted),
                    ))
                    .children(parts.map(|(_, protocol)| {
                        label(protocol, p.sizes.text_small, 400., color(p.text_muted))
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
            .radius(p.sizes.radius)
            .fill(color(if selected { p.selection_bg() } else { p.bg }))
            .hover_fill(if selected {
                color(p.selection_bg())
            } else {
                p.control_hover_bg()
            })
            .child(select);
        if testable {
            tile = tile.child(
                ui::icon_button_base(
                    format!("{key}-test"),
                    self.delay_hint(resolved.leaf(), delay, self.strings.proxies_test_single_tip),
                )
                .w(if delay.is_some() || testing || pending {
                    tk::QUICK_NODE_DELAY_W
                } else {
                    p.sizes.control_h
                })
                .h(p.sizes.control_h)
                .center()
                .radius(p.sizes.radius_inner)
                .hover_fill(p.control_hover_bg())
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
        let group_hash = ui::group_key_hash(&group_name);
        let title = ui::node_label(
            &group_name,
            p.sizes.text_section,
            600.,
            color(p.text_primary),
            color(p.text_muted),
        );
        let group_title = if rune::popup_menu_supported() {
            row()
                .key("home-group-selector")
                .role("button")
                .focusable(true)
                .label(group_name.clone())
                .help(t.home_quick_proxies)
                .h(p.sizes.control_h)
                .px(8.0)
                .ml(-8.0)
                .shrink()
                .min_w(0.)
                .items_center()
                .gap(tk::TITLE_GAP)
                .radius(p.sizes.radius)
                .hover_fill(p.control_hover_bg())
                .child(title)
                .child(icon_el(
                    &icons::CHEVRON_DOWN,
                    p.sizes.text_body,
                    color(p.text_primary),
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
                    .child(icon_el(
                        &icons::GAUGE,
                        p.sizes.text_label,
                        color(p.text_muted),
                    ))
                    .child(label(
                        t.home_test_group,
                        p.sizes.text_label,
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
                    p.sizes.text_label,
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
        let list = col()
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows_key_with(
                rows,
                step,
                move |_: &Client, index, emit| {
                    ui::emit_group_row_key(b'q', group_hash, columns, index, emit)
                },
                move |client: &Client, index| {
                    let Some(snapshot) = client.snapshot.as_ref() else {
                        return row();
                    };
                    let Some(group) = snapshot.groups.iter().find(|g| g.name == row_group) else {
                        return row();
                    };
                    let page = Page::new(client, t, p);
                    let mut line = row().w_full().h(step).items_start().gap(tk::GAP_TOOLBAR);
                    for slot in 0..columns {
                        line = line.child(match group.all.get(index * columns + slot) {
                            Some(name) => page.quick_node_tile(snapshot, group, name),
                            None => el().flex_basis(0.).grow(1.),
                        });
                    }
                    line
                },
            );
        let list = if cfg!(windows) {
            // Only constrain the viewport, not the growth stack. Mount the
            // visible rows and one guard row together on a window remount.
            list.key("quick-rows")
                // The row key depends only on these two values and the index.
                .virtual_rows_version((group_hash, columns))
                .virtual_keep_mounted_up_to(tk::QUICK_NODE_ROWS)
                .virtual_overscan(0.25, 0.1)
                .virtual_fill(rune::VirtualFill::Eager)
        } else {
            list.h(height).virtual_overscan(0.5, 0.25)
        };
        let grid = col()
            .key(format!("quick-scroll-{group_name}"))
            .w_full()
            .h(height)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list);
        let mut toolbar = row()
            .w_full()
            .min_h(p.sizes.control_h)
            .items_center()
            .justify_between()
            .gap(tk::GAP_COMPACT);
        if !two_columns {
            toolbar = toolbar.flex_wrap();
        }
        ui::tab_body(
            card(p)
                .padding(inset)
                .gap(inset)
                .child(toolbar.child(group_title).child(actions))
                .child(grid)
                .key(format!("home-quick-{group_name}")),
        )
    }

    fn runtime_metric(
        &self,
        title: impl Into<String>,
        value: String,
        divider: bool,
        help: Option<String>,
    ) -> El {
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
            metric = metric.child(label(unit, p.sizes.text_body, 400., color(p.text_muted)));
        }
        col.child(label(title, p.sizes.text_body, 400., color(p.text_muted)).truncate_fade())
            .child(metric.help(help.unwrap_or(value)))
    }

    fn home_runtime(&self) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let shared = s.session.capabilities.shares_app_process;
        let memory_title = if shared {
            t.home_memory_runtime
        } else {
            t.home_memory_app
        };
        let bytes = s.app_memory.bytes();
        #[cfg(target_os = "android")]
        let memory_title = match s.app_memory {
            rclash_backend::ProcessMemory::Proportional { .. } => format!("{memory_title} · PSS"),
            _ if bytes > 0 => format!("{memory_title} · RSS"),
            _ => memory_title.to_owned(),
        };
        let app_memory = if bytes > 0 && cfg!(target_os = "android") {
            format!("{:.0} MiB", bytes as f64 / 1_048_576.)
        } else if bytes > 0 {
            format_bytes_compact(bytes)
        } else {
            "—".to_owned()
        };
        let zh = s.preferences.effective_locale() == SupportedLocale::ZhCn;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let app_help = (bytes > 0).then(|| {
            let mut metrics = match s.app_memory {
                rclash_backend::ProcessMemory::Proportional {
                    pss,
                    rss,
                    private,
                    anon,
                } => {
                    let mut metrics = vec![format!(
                        "PSS {} · RSS {}",
                        format_bytes_compact(pss),
                        format_bytes_compact(rss)
                    )];
                    if let Some(n) = private {
                        metrics.push(format!("USS {}", format_bytes_compact(n)));
                    }
                    if let Some(n) = anon {
                        metrics.push(format!("Pss_Anon {}", format_bytes_compact(n)));
                    }
                    metrics
                }
                _ => vec![format!("RSS {}", format_bytes_compact(bytes))],
            };
            metrics.push(format!("PID {}", std::process::id()));
            metrics.join(" · ")
        });
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let app_help = (cfg!(windows) && bytes > 0).then(|| {
            let private = matches!(
                s.app_memory,
                rclash_backend::ProcessMemory::PrivateWorkingSet(_)
            );
            let metric = match (private, zh) {
                (true, true) => "私有工作集",
                (true, false) => "Private working set",
                (false, true) => "工作集（含共享页）",
                (false, false) => "Working set (includes shared pages)",
            };
            format!(
                "{metric}  {:.1} MB  (PID {})",
                bytes as f64 / 1_048_576.,
                std::process::id()
            )
        });
        let uptime = s
            .connected_at
            .map(|start| rclash_core::formatting::format_uptime(start.elapsed().as_secs()));
        let heading = row()
            .w_full()
            .items_center()
            .justify_between()
            .gap(10.0)
            .h(p.sizes.control_h)
            .child(label(
                t.home_status,
                p.sizes.text_section,
                600.,
                color(p.text_primary),
            ))
            .children(uptime.map(|uptime| {
                row()
                    .items_center()
                    .gap(tk::GAP_COMPACT)
                    .child(label(
                        t.home_uptime,
                        p.sizes.text_body,
                        400.0,
                        color(p.text_muted),
                    ))
                    .child(mono_label(
                        uptime,
                        p.sizes.text_body,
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
                    .child(self.runtime_metric(memory_title, app_memory, false, app_help))
                    .children((!shared).then(|| {
                        let core_memory = s
                            .data
                            .memory
                            .map(|memory| format_bytes_compact(memory.inuse))
                            .unwrap_or_else(|| "—".to_owned());
                        let help = (cfg!(any(windows, target_os = "linux"))
                            && s.data.memory.is_some())
                        .then(|| {
                            let source = if zh {
                                "内核上报"
                            } else {
                                "Reported by the core"
                            };
                            format!("{source}  {core_memory}")
                        });
                        self.runtime_metric(t.home_memory_core, core_memory, true, help)
                    }))
                    .child(self.runtime_metric(
                        t.home_active_connections,
                        s.data.connections.active_count().to_string(),
                        true,
                        None,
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
                    p.sizes.text_body,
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
            .unwrap_or_else(|| label(probe.badge, p.sizes.text_small, 600., p.selection_text()));
        let name = label(probe.name, p.sizes.text_label, 400., color(p.text_primary))
            .min_w(0.)
            .truncate_fade();
        let tile = if stacked {
            col().py(tk::GAP_COMPACT).child(
                row()
                    .items_center()
                    .gap(tk::TITLE_GAP)
                    .child(mark)
                    .child(name.shrink()),
            )
        } else {
            row().child(mark).child(name.flex_basis(0.).grow(1.))
        };
        press_feel(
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
                    tk::HERO_ACTION_SIZE
                } else {
                    tk::HOME_SERVICE_ROW_H
                })
                .px(tk::GAP_COMPACT)
                .clip_soft(0.)
                .gap(tk::TITLE_GAP)
                .center()
                .radius(p.sizes.radius)
                .continuous_corners()
                .fill(color(p.surface))
                .hover_fill(p.control_hover_bg())
                .child(status),
        )
        .on_press(move |s: &mut Client| s.probe_services(|probe| probe.id == id))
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
                ui::spinning_icon(
                    "service-test-spin",
                    &icons::REFRESH,
                    p.sizes.text_label,
                    p.selection_text(),
                )
            } else {
                icon_el(&icons::REFRESH, p.sizes.text_label, p.selection_text())
            })
            .child(label(
                if probing {
                    t.home_probe_testing
                } else {
                    t.home_service_test_action
                },
                p.sizes.text_label,
                500.0,
                p.selection_text(),
            ))
            .on_press(|s: &mut Client| s.probe_services(|_| true));
        let mut grid = col().w_full().gap(tk::GAP_COMPACT);
        for chunk in self.client.service_probes.chunks(2) {
            let mut line = row().w_full().gap(tk::GAP_COMPACT);
            for probe in chunk {
                line = line.child(self.home_service_tile(probe, stacked));
            }
            grid = grid.child(line);
        }
        card(p)
            .key("home-service-probes")
            .transition(ui::content_fade_transition())
            .transition_motion(motion::content_enter(), Curve::Instant)
            .padding(tk::CARD_PX)
            .gap(tk::GAP_COMPACT)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(8.0)
                    .h(p.sizes.control_h)
                    .child(label(
                        t.home_service_test,
                        p.sizes.text_section,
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
        let connected = matches!(self.client.session.health, EndpointHealth::Connected);
        let traffic = self.home_traffic(inner, inset);
        let group = self
            .client
            .home_selector_group()
            .filter(|g| connected && !g.all.is_empty());
        let pair_width = 2. * tk::QUICK_NODE_MIN_W + tk::GAP_TOOLBAR;
        let split = inner >= tk::HOME_STATUS_W + tk::GAP_CARD + pair_width + 2.;
        let two_columns = !narrow && inner >= pair_width;
        let mut status = col().gap(tk::GAP_CARD).justify_between();
        let strings = self.strings;
        let palette = self.palette;
        let data = &self.client.data;
        // On Windows keep both cards in the page layout. A probe completion or
        // timer tick must not rebuild a child in isolation during a remount.
        let runtime_height = 2. * (tk::CARD_PX + 1.)
            + palette.sizes.control_h
            + tk::GAP_TOOLBAR
            + 2. * tk::HOME_RATE_LINE_H;
        if connected {
            let stacked = narrow || width < tk::HOME_STATUS_W;
            let probes = if cfg!(windows) {
                self.home_service_probes(stacked)
            } else {
                data.probe_region
                    .view("home-probes", move |client: &Client, _| {
                        Page::new(client, strings, palette).home_service_probes(stacked)
                    })
                    .w_full()
            };
            status = status.child(probes.transition(rune::Transition::none()));
        }
        let runtime = if cfg!(windows) {
            self.home_runtime().min_h(runtime_height)
        } else {
            data.runtime_region
                .view("home-counters", move |client: &Client, _| {
                    Page::new(client, strings, palette).home_runtime()
                })
                .w_full()
        };
        status = status.child(runtime.h(runtime_height));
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
        // A stop switches the dashboard in one commit. Do not leave exiting
        // cards over the expanded chart or animate its axes from stale samples.
        let lower = if cfg!(windows) {
            // Never reuse the old status-only column as the new grid parent.
            let key = match (group.is_some(), split) {
                (false, _) => "home-status-only",
                (true, true) => "home-split",
                (true, false) => "home-stacked",
            };
            lower.key(key).instant_changes()
        } else {
            lower.key("home-lower")
        }
        .transition(rune::Transition::none());
        let (traffic, lower) = if connected {
            (traffic, lower)
        } else {
            (traffic.instant_changes(), lower.instant_changes())
        };
        // Give spare height to the plot. Short windows keep the cards' intrinsic
        // minimums and scroll the dashboard below the fixed header.
        let home = col()
            .w_full()
            .min_h(available_height.max(0.))
            .gap(tk::GAP_CARD);
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let home = home.children(self.mobile_update_notice());
        home.child(hero).child(traffic.grow(1.)).child(lower)
    }

    fn profiles(&self, width: f32, available: f32, narrow: bool) -> El {
        let s = self.client;
        let body = match s.profiles_tab {
            ProfilesTab::Managed => self.managed_profiles(width, available, narrow),
            ProfilesTab::Endpoints => self.endpoints(width),
        };
        // The nested profile section only animates when switched on its own.
        ui::tab_body(
            col()
                .key(format!("profiles-tab-body-{:?}", s.profiles_tab))
                .w_full()
                .child(body.mount_whole()),
        )
    }

    pub(super) fn proxy_providers(&self) -> El {
        let p = self.palette;
        let t = self.strings;
        let kind = ProviderKind::Proxy;
        let providers = &self.client.data.proxy_providers;
        let mut panel = card(p)
            .px(tk::CARD_PX)
            .py(tk::ROW_PY)
            .gap(tk::GAP_COMPACT)
            .label(t.proxies_providers)
            .child(label(
                t.proxies_providers,
                p.sizes.text_body,
                500.0,
                color(p.text_muted),
            ));
        for (index, prov) in providers.iter().enumerate() {
            let busy = self
                .client
                .data
                .refreshing
                .contains(&(kind, prov.name.clone()));
            let target = prov.name.clone();
            let mut item = row()
                .w_full()
                .py(tk::TITLE_GAP)
                .items_center()
                .justify_between()
                .gap(tk::GAP_COMPACT);
            if index + 1 < providers.len() {
                item = item.border_sides([0., 0., 1., 0.], p.hairline());
            }
            let meta = col()
                .flex_basis(0.)
                .grow(1.)
                .min_w(0.)
                .gap(tk::GAP_INLINE)
                .child(ui::node_label(
                    &prov.name,
                    p.sizes.text_label,
                    500.0,
                    color(p.text_primary),
                    color(p.text_muted),
                ))
                .child(
                    label(
                        format!(
                            "{} {} · {}",
                            prov.proxy_count, t.proxies_nodes, prov.vehicle_type
                        ),
                        p.sizes.text_small,
                        400.0,
                        color(p.text_muted),
                    )
                    .truncate_fade(),
                );
            let meta = meta.children(
                prov.subscription_info
                    .as_ref()
                    .and_then(|info| self.subscription_usage(info)),
            );
            let key = format!("prov-refresh-{}", prov.name);
            let refresh = if busy {
                ui::loading_button_base(
                    key,
                    &icons::REFRESH,
                    t.proxies_refreshing,
                    p.sizes.control_h,
                    ButtonKind::Secondary,
                    p,
                )
            } else {
                button(
                    key,
                    Some(&icons::REFRESH),
                    t.proxies_refresh,
                    p.sizes.control_h,
                    ButtonKind::Secondary,
                    p,
                    move |s: &mut Client| s.refresh_provider(kind, target.clone()),
                )
                .help(t.proxies_provider_refresh_tip)
            };
            panel = panel.child(item.child(meta).child(refresh));
        }
        panel
    }

    fn command_palette(&self) -> El {
        if !self.client.command_palette_open {
            return el();
        }
        let t = self.strings;
        let p = self.palette;
        let query = self.client.command_query.text.trim();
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
            #[cfg(rclash_desktop)]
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
            #[cfg(rclash_desktop)]
            ("Clash Verge".into(), &icons::DOWNLOAD, command_verge),
        ];
        let mut rows = col().w_full().gap(4.0);
        let mut matched = 0usize;
        for (title, ic, action) in commands {
            if !rclash_core::formatting::contains_ignore_ascii_case(&title, query) {
                continue;
            }
            matched += 1;
            rows = rows.child(
                press_feel(
                    row()
                        .key(format!("command-{title}"))
                        .transition(rune::Transition::none())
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
        ui::input(edit, key, label, self.palette.sizes.control_h, self.palette)
    }

    fn sidebar_brand(p: Palette, strings: &I18nStrings, collapsed: bool, bar: &HeaderLayout) -> El {
        let brand = row()
            .key("sidebar-brand")
            .window_drag()
            .w_full()
            .h(bar.height)
            .clip_x()
            .items_center()
            .transition(rune::Transition::none());
        if collapsed {
            let logo = symbol("sidebar-symbol-collapsed", p);
            // Fade the outgoing mark out before fading the incoming mark in so the two
            // icons never stack semi-transparently, and scale reversals proportionally.
            let swap_out = Curve::tween_proportional(0.065, Easing::EASE_IN);
            let swap_in = Curve::tween_proportional(0.09, Easing::EASE_OUT).delay(0.055);
            let expand = press_feel(
                el().key("sidebar-brand-expand")
                    .role("button")
                    .focusable(true)
                    .label(strings.sidebar_expand)
                    .help(strings.sidebar_expand)
                    .w(tk::NAV_COLLAPSED_W)
                    .h(p.sizes.nav_item_h)
                    .radius(tk::NAV_COLLAPSED_RADIUS)
                    .continuous_corners()
                    .hover_fill(p.sidebar_hover_bg())
                    .hover_motion(motion::hover_swap(), motion::hover_swap())
                    .hover_group()
                    .transition(rune::Transition::none())
                    .child(
                        el().key("sidebar-logo-layer")
                            .absolute(0., 0.)
                            .w_full()
                            .h_full()
                            .center()
                            .group_opacity(1., 0.)
                            .group_motion(swap_out, swap_in)
                            .transition(rune::Transition::none())
                            .child(logo),
                    )
                    .child(
                        el().key("sidebar-expand-mark")
                            .absolute(0., 0.)
                            .w_full()
                            .h_full()
                            .center()
                            .group_opacity(0., 1.)
                            .group_motion(swap_in, swap_out)
                            .transition(rune::Transition::none())
                            .child(icons::panel_left_open_mark(
                                tk::SIDEBAR_TOGGLE_ICON,
                                color(p.text_primary),
                            )),
                    ),
            )
            .on_press(Client::toggle_sidebar);
            brand.justify_center().child(expand)
        } else {
            let logo = symbol("sidebar-symbol-expanded", p);
            // Expanded sidebar brand is a static header matching GPUI `sidebar-brand-drag`
            // (not clickable, no hover state, distinct key so no collapsed icon lingers).
            let wordmark = row()
                .key("sidebar-brand-static")
                .h_full()
                .items_center()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .pl(tk::GAP_COMPACT)
                .gap(tk::GAP_COMPACT)
                .transition(rune::Transition::none())
                .child(logo)
                .child(
                    label(
                        "Rclash",
                        tk::SIDEBAR_BRAND_TEXT,
                        600.,
                        color(p.text_primary),
                    )
                    .min_w(0.)
                    .truncate_fade(),
                );
            brand
                .pl(bar.sidebar_left + tk::GAP_COMPACT)
                .pr(tk::GAP_COMPACT)
                .child(wordmark)
                .child(
                    icon_button(
                        "sidebar-collapse",
                        &icons::PANEL_LEFT_CLOSE,
                        strings.sidebar_collapse,
                        p.sizes.control_h,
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
                    .size(tk::NAV_COLLAPSED_W, p.sizes.nav_item_h)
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
                .h(p.sizes.control_h)
                .px(tk::GAP_COMPACT)
                .gap(tk::GAP_COMPACT)
                .radius(p.sizes.radius)
                .child(
                    label(health, p.sizes.text_body, 500., color(p.text_primary))
                        .grow(1.)
                        .min_w(0.)
                        .truncate_fade(),
                )
                .child(label(mode, p.sizes.text_small, 500., color(p.text_muted))),
        );
        if s.local.host.is_some() {
            footer = footer.child(
                label(
                    format!("{} · {}", t.home_local_core, self.local_status()),
                    p.sizes.text_small,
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

// Android replaces the surrounding controls in the same frame as the old page.
// Override explicit exit curves too (the command palette has its own fade).
fn shell_region(region: El) -> El {
    if cfg!(target_os = "android") {
        region
            .instant_changes()
            .transition(rune::Transition::none())
            .transition_motion(Curve::Instant, Curve::Instant)
    } else {
        region
    }
}

struct HeaderLayout {
    top: f32,
    sidebar_top: f32,
    height: f32,
    left: f32,
    right: f32,
    sidebar_left: f32,
}

fn header_layout(
    sizes: &tk::Sizes,
    chrome: rune::ChromeInsets,
    sidebar_w: f32,
    content_w: f32,
    pad: f32,
) -> HeaderLayout {
    // Rune already accounts for zoom in the view's caption insets.
    let leading = (chrome.leading - sidebar_w).max(0.);
    // Left-hand controls (e.g. traffic lights) can displace both rows.
    let brand_blocked = sidebar_w > 0.
        && chrome.leading > 0.
        && sidebar_w - chrome.leading < tk::SIDEBAR_MIN_EXPANDED_W;
    // Windows caption buttons only occupy the right side of the window.
    let windows_caption = cfg!(windows) && chrome.trailing > 0.;
    let separate = windows_caption
        || brand_blocked
        || (leading + chrome.trailing > 0.
            && content_w - leading - chrome.trailing < tk::NARROW_PAGE_W);
    let controls = chrome.leading > 0. || chrome.trailing > 0.;
    if separate || !controls {
        let top = if separate {
            chrome.height
        } else {
            tk::PAGE_TOP_PAD
        };
        return HeaderLayout {
            top,
            sidebar_top: if windows_caption && chrome.leading == 0. {
                0.
            } else {
                top
            },
            height: sizes.header_h,
            left: pad,
            right: pad,
            sidebar_left: 0.,
        };
    }
    // Other frames with trailing-only buttons keep their inline clearance.
    let top = if chrome.leading == 0. && chrome.trailing > 0. {
        tk::PAGE_TOP_PAD
    } else {
        0.
    };
    HeaderLayout {
        top,
        sidebar_top: top,
        height: chrome.height,
        left: pad + leading,
        right: if chrome.trailing > 0. {
            chrome.trailing + tk::GAP_TOOLBAR
        } else {
            pad
        },
        sidebar_left: chrome.leading,
    }
}

pub(super) fn palette_spec(
    prefs: &rclash_core::config::Preferences,
    system_dark: bool,
) -> PaletteSpec {
    let dark = match prefs.theme_mode {
        ThemeMode::System => system_dark,
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    };
    PaletteSpec::resolve_with_custom(&prefs.palette, dark, &prefs.custom_theme)
}

pub(super) fn view(client: &Client, cx: &mut Cx<Client>) -> El {
    #[cfg(windows)]
    super::LAST_VIEW.with(|page| page.set(Some(client.page)));
    cx.press_cursor(rune::Cursor::Pointer);
    let prefs = &client.preferences;
    cx.zoom(prefs.clamped_zoom());
    let system_motion = cx.system_reduced_motion();
    client.system_reduce_motion.set(system_motion);
    cx.reduced_motion(prefs.reduce_motion || system_motion);
    let system_dark = cx.system_dark();
    #[cfg(any(windows, target_os = "linux"))]
    if client.system_dark.replace(system_dark) != system_dark
        && prefs.theme_mode == ThemeMode::System
    {
        client.app.update_if(|state, _| {
            state.sync_tray();
            false
        });
    }
    // Rune already reports logical window dimensions at the current zoom.
    let [top, right, bottom, left] = cx.safe_area();
    let (window_width, window_height) = cx.window_size();
    let width = window_width - left - right;
    let palette = Palette::from(palette_spec(prefs, system_dark));
    #[cfg(all(debug_assertions, rclash_desktop))]
    let palette = Palette {
        sizes: client.size_preview.sizes(width),
        ..palette
    };
    let mut page = Page::new(
        client,
        I18nStrings::for_locale(prefs.effective_locale()),
        palette,
    );
    #[cfg(rclash_desktop)]
    {
        cx.caption_color(color(palette.text_primary));
        cx.titlebar_height(palette.sizes.header_h * prefs.clamped_zoom().max(1.));
    }
    let chrome = cx.chrome_insets();
    let top = top.max(chrome.top);
    let bottom_inset = bottom.max(cx.keyboard_inset());
    let layout = if width < tk::BOTTOM_NAV_BREAKPOINT
        || (!cfg!(rclash_desktop) && window_height - top - bottom_inset < tk::WINDOW_MIN_H)
    {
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
    let content_w = width - sidebar_w;
    let content_narrow = content_w < tk::NARROW_PAGE_W;
    client.profiles.narrow.set(content_narrow);
    let profile_detail = content_narrow
        && client.page == NavPage::Profiles
        && client.profiles_tab == ProfilesTab::Managed
        && client.profiles.workspace_open;
    let pad = if content_narrow {
        tk::NARROW_CONTENT_PAD
    } else {
        tk::CONTENT_PAD
    };
    let bar = header_layout(palette.sizes, chrome, sidebar_w, content_w, pad);
    let top_pad = top + bar.top;
    let header_w = content_w - bar.left - bar.right;
    let inner = (content_w - 2.0 * pad).max(240.0);
    let section_gap = if content_narrow {
        tk::NARROW_SECTION_GAP
    } else {
        tk::SECTION_GAP
    };
    let dock = tk::DockLayout::for_window(
        cx.window_size(),
        [top_pad, right, bottom, left],
        cx.keyboard_inset(),
        bar.height,
    )
    .filter(|_| narrow);
    let nav_height = if dock.is_some() {
        tk::DockLayout::RESERVED
    } else {
        0.
    };
    let page_gap = match client.page {
        NavPage::Home => tk::GAP_CARD,
        NavPage::Profiles | NavPage::Settings => section_gap,
        _ => tk::GAP_TOOLBAR,
    };
    let available =
        window_height - bottom_inset - nav_height - top_pad - pad - bar.height - page_gap;
    let full_height_virtualized = matches!(
        client.page,
        NavPage::Proxies | NavPage::Connections | NavPage::Rules | NavPage::Logs
    );
    let mut actions = None;
    let body = match client.page {
        NavPage::Home => {
            actions = Some(page.header_actions());
            page.home(inner, available, content_narrow)
        }
        NavPage::Logs => {
            let (body, controls) = page.logs(inner, header_w);
            actions = Some(controls);
            body
        }
        NavPage::Proxies => {
            actions = Some(page.chain_header_action());
            page.proxies(inner, available)
        }
        NavPage::Profiles => {
            page.palette.compact_controls = content_narrow && palette.sizes.mobile;
            let profiles = page.profiles(inner, available, content_narrow);
            if profile_detail {
                profiles
            } else if content_narrow {
                actions = page.profile_add_action();
                let tools = page.profiles_header_actions(true);
                col()
                    .w_full()
                    .gap(tk::GAP_CARD)
                    .child(tools)
                    .child(profiles)
            } else {
                actions = Some(page.profiles_header_actions(false));
                profiles
            }
        }
        NavPage::Settings => page.settings(content_w),
        NavPage::Connections | NavPage::Rules => page.diagnostics(inner, available),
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
    if narrow {
        let subpage = match client.page {
            NavPage::Home => Some(NavPage::Connections),
            NavPage::Profiles if !profile_detail => Some(NavPage::Rules),
            NavPage::Settings if client.settings_section.is_none() => Some(NavPage::Logs),
            _ => None,
        };
        if let Some(target) = subpage {
            let mut links = row()
                .items_center()
                .gap(tk::GAP_INLINE)
                .max_w_full()
                .flex_wrap();
            if client.page == NavPage::Profiles && !content_narrow && actions.is_some() {
                links = links.flex_basis(0.).grow(1.).min_w(0.);
            }
            links = links.child(
                icon_button(
                    "subpage",
                    ui::nav_icon(target),
                    target.title(page.strings),
                    palette.sizes.header_h,
                    palette.sizes.sidebar_nav_icon,
                    color(palette.text_primary),
                    palette,
                )
                .on_press(move |s: &mut Client| s.navigate(target)),
            );
            actions = Some(links.children(actions));
        }
    }
    let title_size = if client.page == NavPage::Home {
        tk::HOME_TITLE_SIZE
    } else {
        palette.sizes.text_title
    };
    let subheading = if profile_detail {
        Some(("profile-back", page.strings.profiles_tab_managed))
    } else {
        client
            .settings_section
            .map(|section| ("settings-back", page.section_title(section)))
    };
    let parent_subpage = if narrow
        && !NavPage::PRIMARY.contains(&client.page)
    {
        Some(client.page.primary())
    } else {
        None
    };
    let heading = if let Some((key, subtitle)) = subheading {
        row()
            .w_full()
            .min_h(bar.height)
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(
                icon_button(
                    key,
                    &icons::CHEVRON_LEFT,
                    title,
                    palette.sizes.control_h,
                    palette.sizes.sidebar_nav_icon,
                    color(palette.text_primary),
                    palette,
                )
                .on_press(|s: &mut Client| s.navigate(s.page)),
            )
            .child(
                label(subtitle, title_size, 600., color(palette.text_primary))
                    .min_w(0.)
                    .shrink()
                    .truncate_fade(),
            )
    } else if let Some(parent) = parent_subpage {
        let back = icon_button(
            "subpage-back",
            &icons::CHEVRON_LEFT,
            parent.title(page.strings),
            palette.sizes.control_h,
            palette.sizes.sidebar_nav_icon,
            color(palette.text_primary),
            palette,
        )
        .on_press(move |s: &mut Client| s.navigate(parent));
        row()
            .w_full()
            .min_h(bar.height)
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(tk::GAP_COMPACT)
            .child(
                row()
                    .min_w(0.)
                    .shrink()
                    .items_center()
                    .gap(tk::GAP_COMPACT)
                    .child(back)
                    .child(
                        label(title, title_size, 600., color(palette.text_primary))
                            .min_w(0.)
                            .shrink()
                            .truncate_fade(),
                    ),
            )
            .children(actions)
    } else {
        page_header(title, actions, palette, title_size, bar.height)
    };
    let header = col()
        .w_full()
        .pt(top_pad)
        .pl(bar.left)
        .pr(bar.right)
        .window_drag()
        .child(heading);
    let page_key = match client.settings_section {
        Some(section) => format!("Settings-{section:?}"),
        None if profile_detail => "ProfileWorkspace".into(),
        // The add action lives in the fixed header, even at the end of a long list.
        None if content_narrow
            && client.page == NavPage::Profiles
            && client.profiles_tab == ProfilesTab::Managed
            && client.profile_create_open =>
        {
            "ProfileCreate".into()
        }
        None => format!("{:?}", client.page),
    };
    // Scroll only the page. Window controls and the drag region stay above it.
    let viewport = col()
        .key(format!("main-page-{page_key}"))
        .w_full()
        .flex_basis(0.)
        .grow(1.)
        .min_h(0.)
        .shrink();
    let content = col().w_full().px(pad).pb(pad);
    let main_body = if full_height_virtualized {
        viewport.child(
            content
                .flex_basis(0.)
                .grow(1.)
                .min_h(0.)
                .child(body.flex_basis(0.).grow(1.).min_h(0.)),
        )
    } else {
        viewport
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(content.child(body))
    };
    let main_body = if client.page == NavPage::Settings {
        main_body.scroll_bar_styled(ScrollBarStyle::menu_scroll(
            color(palette.text_muted),
            color(palette.text_primary),
        ))
    } else {
        main_body
    };
    // Only the keyed parent rises. Suppress nested entrances on this mount,
    // including the settings scrollbar, without muting later interactions.
    let main = col()
        .key(format!("main-{page_key}"))
        .w_full()
        .h_full()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .pb(nav_height)
        .gap(page_gap)
        .fill(color(palette.bg))
        .child(shell_region(header).mount_whole())
        .child(main_body.mount_whole());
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
                    .pt(top + bar.sidebar_top)
                    .pb(tk::GAP_COMPACT)
                    .gap(tk::TITLE_GAP)
                    .child(Page::sidebar_brand(palette, page.strings, collapsed, &bar))
                    .child(page.navigation(collapsed)),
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
                    if !s.visible && s.app.is_visible() {
                        s.set_window_visible(true);
                    } else if s.visible {
                        s.sync_local();
                        #[cfg(any(target_os = "android", target_os = "ios"))]
                        s.resume_updates();
                        // Android's onStart already requested a fresh snapshot
                        // before onResume. Avoid queuing a second full node list.
                        if cfg!(target_os = "ios") || !s.refreshing {
                            s.refresh_snapshot();
                        }
                    }
                } else {
                    s.data.trim_caches();
                }
            }
        })
        .children((!narrow).then(|| shell_region(sidebar)))
        .child(ui::page_body(main));
    if let Some(dock) = dock {
        root = root.child(
            ui::dock(
                NavPage::PRIMARY,
                client.page.primary(),
                page.strings,
                dock.width,
                palette,
                Client::navigate,
            )
            .absolute(dock.left, dock.top),
        );
    }
    root.child(shell_region(page.command_palette()))
}

#[cfg(test)]
mod header_tests {
    use super::*;
    use rune::{ChromeInsets, Env, Runtime};

    #[test]
    fn header_actions_clear_caption_buttons_at_each_zoom() {
        for zoom in [0.8_f32, 1., 1.25, 1.5] {
            let height = tk::NATIVE_SIZES.header_h * zoom.max(1.);
            let chrome = ChromeInsets::new(0., 138., height).zoomed(zoom);
            let bar = header_layout(
                tk::NATIVE_SIZES,
                chrome,
                tk::SIDEBAR_W,
                900.,
                tk::CONTENT_PAD,
            );
            if cfg!(windows) {
                assert_eq!(bar.top, chrome.height);
                assert_eq!(bar.sidebar_top, 0.);
                assert_eq!(bar.right, tk::CONTENT_PAD);
            } else {
                assert_eq!(bar.top, tk::PAGE_TOP_PAD);
                assert_eq!(bar.sidebar_top, bar.top);
                assert_eq!(bar.right, chrome.trailing + tk::GAP_TOOLBAR);
            }
            let mut rt = Runtime::new(
                bar,
                |bar: &HeaderLayout, _| {
                    let action = el()
                        .key("action")
                        .size(tk::NATIVE_SIZES.control_h, tk::NATIVE_SIZES.control_h);
                    let palette = Palette::from(PaletteSpec::resolve("default", false));
                    let strings = I18nStrings::for_locale(SupportedLocale::ZhCn);
                    let brand = Page::sidebar_brand(palette, strings, false, bar);
                    let header = col()
                        .grow(1.)
                        .flex_basis(0.)
                        .pt(bar.top)
                        .pl(bar.left)
                        .pr(bar.right)
                        .child(page_header(
                            "Logs",
                            Some(action),
                            palette,
                            tk::NATIVE_SIZES.text_title,
                            bar.height,
                        ));
                    row()
                        .w_full()
                        .child(col().w(tk::SIDEBAR_W).pt(bar.sidebar_top).child(brand))
                        .child(header)
                },
                (tk::SIDEBAR_W + 900., 100.),
                Env::new(false, 1.),
            );
            rt.frame(0.);
            let (x, y) = rt.find("action").unwrap();
            assert!(
                (y - rt.state.top - rt.state.height / 2.).abs() < 0.01,
                "zoom={zoom}, y={y}"
            );
            if cfg!(windows) {
                assert!(y - tk::NATIVE_SIZES.control_h / 2. >= chrome.height);
            }
            for key in ["sidebar-brand-static", "sidebar-collapse"] {
                let center = rt.state.sidebar_top + rt.state.height / 2.;
                assert!(
                    (rt.find(key).unwrap().1 - center).abs() < 0.01,
                    "{key} zoom={zoom}"
                );
            }
            let gap = tk::SIDEBAR_W + 900. - (x + tk::NATIVE_SIZES.control_h / 2.);
            assert!(
                (gap - rt.state.right).abs() < 0.01,
                "zoom={zoom}, gap={gap}"
            );
        }
    }

    #[test]
    fn narrow_and_unframed_headers_keep_their_own_space() {
        let chrome = ChromeInsets::new(0., 138., tk::NATIVE_SIZES.header_h);
        let narrow = header_layout(tk::NATIVE_SIZES, chrome, 0., 400., tk::NARROW_CONTENT_PAD);
        assert_eq!(narrow.top, chrome.height);
        assert_eq!(narrow.right, tk::NARROW_CONTENT_PAD);
        let full = header_layout(
            tk::NATIVE_SIZES,
            ChromeInsets::default(),
            0.,
            400.,
            tk::NARROW_CONTENT_PAD,
        );
        assert_eq!(full.top, tk::PAGE_TOP_PAD);
        assert_eq!(full.height, tk::NATIVE_SIZES.header_h);
    }

    #[test]
    fn left_controls_clear_the_brand_and_title() {
        let chrome = ChromeInsets::new(90., 0., tk::NATIVE_SIZES.header_h);
        let compact = header_layout(
            tk::NATIVE_SIZES,
            chrome,
            tk::SIDEBAR_COLLAPSED_W,
            700.,
            tk::CONTENT_PAD,
        );
        assert_eq!(compact.top, chrome.height);
        assert_eq!(compact.sidebar_top, chrome.height);
        assert_eq!(compact.left, tk::CONTENT_PAD);
        let no_sidebar = header_layout(tk::NATIVE_SIZES, chrome, 0., 600., tk::CONTENT_PAD);
        assert_eq!(no_sidebar.left, chrome.leading + tk::CONTENT_PAD);
        let wide = header_layout(
            tk::NATIVE_SIZES,
            chrome,
            tk::SIDEBAR_MAX_W,
            700.,
            tk::CONTENT_PAD,
        );
        assert_eq!(wide.top, 0.);
        assert_eq!(wide.sidebar_left, chrome.leading);
        assert_eq!(wide.left, tk::CONTENT_PAD);
    }
}
