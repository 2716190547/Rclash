use super::Client;
use rclash_core::{
    config::{SupportedLocale, ThemeMode, CUSTOM_PALETTE_ID},
    formatting::{format_bytes, format_speed},
    i18n::I18nStrings,
    models::EndpointHealth,
    navigation::NavPage,
    theme::{NetworkSemanticColors, PaletteSpec, RgbColor},
};
use rclash_state::proxies as shared;
use rclash_state::ProviderKind;
use rune::{col, el, row, text, text_input, Color, Cx, El, Pixels, ScrollSpec, TextStyle};
use std::sync::LazyLock;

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

pub(super) fn color(rgb: RgbColor) -> Color {
    Color::srgb(rgb.to_hex_u32())
}

fn symbol(dark: bool) -> &'static Pixels {
    fn decode(bytes: &[u8]) -> Pixels {
        let (w, h, data) = rune::image::svg_rgba(bytes, 128).expect("invalid Rclash brand SVG");
        Pixels::from_rgba(w, h, data)
    }
    static DARK: LazyLock<Pixels> = LazyLock::new(|| {
        decode(include_bytes!(
            "../../../assets/brand/rclash-symbol-dark-color.svg"
        ))
    });
    static LIGHT: LazyLock<Pixels> = LazyLock::new(|| {
        decode(include_bytes!(
            "../../../assets/brand/rclash-symbol-color.svg"
        ))
    });
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

pub(super) struct Page<'a> {
    pub(super) strings: &'static I18nStrings,
    pub(super) client: &'a Client,
    pub(super) palette: PaletteSpec,
    pub(super) colors: NetworkSemanticColors,
}

impl Page<'_> {
    fn header(&self) -> El {
        let p = self.palette;
        let mut switch = row()
            .padding(tk::TRACK_INSET)
            .radius(tk::RADIUS)
            .fill(color(p.pill_bg()));
        for (index, backend) in self.client.endpoints.iter().enumerate() {
            let active = self.client.active == index;
            let label = backend
                .endpoint()
                .map(|ep| ep.name.clone())
                .unwrap_or_else(|| {
                    format!("{} {}", self.strings.profiles_tab_endpoints, index + 1)
                });
            let mut button = row()
                .key(format!("endpoint-{index}"))
                .role("radio")
                .checked(active)
                .label(label.clone())
                .focusable(true)
                .press_on_return()
                .px(tk::CONTROL_PX)
                .h(tk::CONTROL_H)
                .center()
                .radius(tk::RADIUS_INNER)
                .on_press(move |s: &mut Client| {
                    if index != s.active || s.snapshot.is_none() {
                        s.connect(index);
                    }
                });
            if active {
                button = button.fill(color(p.surface));
            }
            switch = switch.child(
                button.child(
                    text(label)
                        .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                        .color(color(if active {
                            self.colors.route_proxy
                        } else {
                            p.text_muted
                        })),
                ),
            );
        }
        row()
            .w_full()
            .center_y()
            .gap(tk::GAP_COMPACT)
            .child(
                el().size(tk::NAV_ITEM_H, tk::NAV_ITEM_H)
                    .pixels(symbol(p.is_dark)),
            )
            .child(
                text("Rclash")
                    .font(TextStyle::new(tk::TEXT_TITLE, 700.))
                    .color(color(p.text_primary)),
            )
            .child(el().grow(1.))
            .child(switch)
    }

    pub(super) fn action(
        &self,
        key: String,
        label: impl Into<String>,
        active: bool,
        run: impl Fn(&mut Client) + 'static,
    ) -> El {
        let p = self.palette;
        let label = label.into();
        row()
            .key(key)
            .role("button")
            .label(label.clone())
            .focusable(true)
            .press_on_return()
            .center()
            .h(tk::CONTROL_H)
            .px(tk::GAP_COMPACT)
            .radius(tk::RADIUS)
            .fill(color(if active {
                p.accent.over(p.surface, 0.13)
            } else {
                p.surface
            }))
            .hover_border(color(p.accent))
            .on_press(run)
            .child(
                text(label)
                    .font(TextStyle::new(tk::TEXT_BODY, 500.))
                    .color(color(if active {
                        self.colors.route_proxy
                    } else {
                        p.text_primary
                    })),
            )
    }
}

impl Page<'_> {
    fn navigation(&self, narrow: bool) -> El {
        let p = self.palette;
        let (mut nav, pages) = if narrow {
            (row().w_full(), NavPage::PRIMARY.as_slice())
        } else {
            (
                col()
                    .w(tk::SIDEBAR_MIN_EXPANDED_W)
                    .h_full()
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    }),
                NavPage::ALL.as_slice(),
            )
        };
        nav = nav
            .gap(tk::NAV_GAP)
            .padding(tk::TRACK_INSET)
            .radius(tk::RADIUS_CARD)
            .fill(color(p.pill_bg()));
        for &target in pages {
            let current = self.client.page;
            let active = if narrow {
                current.primary() == target
            } else {
                current == target
            };
            let label = target.title(self.strings);
            let mut tab = row()
                .key(format!("nav-{target:?}"))
                .role("tab")
                .checked(active)
                .focusable(true)
                .press_on_return()
                .label(label)
                .center_y()
                .h(tk::NAV_ITEM_H)
                .radius(tk::RADIUS)
                .hover_border(color(p.border))
                .on_press(move |s: &mut Client| s.navigate(target));
            tab = if narrow {
                tab.grow(1.).shrink().center()
            } else {
                tab.px(tk::CONTROL_PX).w_full()
            };
            if active {
                tab = tab.fill(color(p.surface));
            }
            nav = nav.child(
                tab.child(
                    text(label)
                        .shrink()
                        .truncate_fade()
                        .font(TextStyle::new(
                            if narrow { tk::TEXT_BODY } else { tk::TEXT_NAV },
                            if active { 600. } else { 500. },
                        ))
                        .color(color(if active {
                            self.colors.route_proxy
                        } else {
                            p.text_muted
                        })),
                ),
            );
        }
        nav
    }

    pub(super) fn section(&self, label: &'static str) -> El {
        text(label)
            .role("heading")
            .font(TextStyle::new(tk::TEXT_SECTION, 600.))
            .color(color(self.palette.text_primary))
    }

    pub(super) fn line(&self, label: impl Into<String>, value: impl Into<String>) -> El {
        let label: String = label.into();
        let value: String = value.into();
        row()
            .w_full()
            .center_y()
            .h(tk::TABLE_ROW_H)
            .gap(tk::GAP_COMPACT)
            .child(
                text(label)
                    .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                    .color(color(self.palette.text_muted)),
            )
            .child(el().grow(1.))
            .child(
                text(value)
                    .shrink()
                    .truncate_fade()
                    .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                    .color(color(self.palette.text_primary)),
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
        col()
            .key(format!("page-{:?}", self.client.page))
            .w_full()
            .grow(1.)
            .shrink()
            .gap(tk::GAP_COMPACT)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
    }

    fn home(&self, width: f32) -> El {
        let t = self.strings;
        let s = self.client;
        let mut body = self
            .scroll()
            .child(self.section(t.nav_home))
            .child(self.local_controls());
        if let Some(snapshot) = &s.snapshot {
            if s.session.capabilities.allow_runtime_config_patch {
                body = body.child(self.modes());
            }
            if let Some(group) = shared::primary_group(
                snapshot,
                s.config.mode,
                s.data.rules.catch_all_target(),
                &s.preferences,
            ) {
                body = body.child(self.line(group, snapshot.resolve_proxy(group).leaf()));
            }
            let data = &s.data;
            if let Some(sample) = data.traffic.latest() {
                body = body
                    .child(self.line(t.home_upload, format_speed(sample.up)))
                    .child(self.line(t.home_download, format_speed(sample.down)));
                let mut chart = row()
                    .key("traffic")
                    .w_full()
                    .h(tk::TRAFFIC_CHART_H)
                    .label(t.home_traffic_chart)
                    .role("img");
                let peak = data.traffic.peak_bps().max(1) as f32;
                let unit = width / rclash_core::buffers::TRAFFIC_HISTORY_CAP as f32;
                for sample in data.traffic.samples() {
                    for (value, ink) in [
                        (sample.up, self.colors.chart_upload),
                        (sample.down, self.colors.chart_download),
                    ] {
                        let height = value as f32 / peak * tk::TRAFFIC_CHART_H;
                        chart = chart.child(
                            col()
                                .h_full()
                                .w(unit / 2.)
                                .child(el().grow(1.))
                                .child(el().w_full().h(height).fill(color(ink))),
                        );
                    }
                }
                body = body.child(chart);
            }
            if let Some(memory) = data.memory {
                body = body.child(self.line(t.home_memory, format_bytes(memory.inuse)));
            }
            body = body.child(self.line(
                t.home_active_connections,
                data.connections.active_count().to_string(),
            ));
        }
        body.child(
            row()
                .gap(tk::GAP_COMPACT)
                .child(self.link(NavPage::Connections))
                .child(self.link(NavPage::Proxies)),
        )
    }

    fn diff_preview(&self) -> El {
        let Some(diff) = self.client.diff_preview.as_ref() else {
            return el();
        };
        let summary = format!(
            "+{} / -{} · {} hunks",
            diff.added_lines, diff.removed_lines, diff.total_hunks
        );
        let mut panel = col()
            .w_full()
            .gap(tk::GAP_INLINE)
            .padding(tk::GAP_COMPACT)
            .radius(tk::RADIUS_CARD)
            .fill(color(self.palette.surface))
            .border(1., color(self.palette.border))
            .child(self.line(self.strings.profiles_preview_diff, summary))
            .child(
                text(diff.unified_patch.clone())
                    .w_full()
                    .wrap()
                    .font(TextStyle::new(tk::TEXT_SMALL, 400.).mono())
                    .color(color(self.palette.text_primary)),
            );
        if diff.truncated {
            panel = panel.child(
                text(self.strings.profiles_diff_truncated)
                    .w_full()
                    .color(color(self.palette.text_muted)),
            );
        }
        panel
    }

    fn profiles(&self) -> El {
        let t = self.strings;
        let s = self.client;
        let mut body = self
            .scroll()
            .child(self.local_profiles())
            .child(self.diff_preview())
            .child(self.endpoints());
        if let Some(version) = &s.session.version {
            body = body
                .child(self.section(t.profiles_runtime_config))
                .child(self.line(t.settings_core_version, version.version.clone()));
            if s.config.mixed_port > 0 {
                body =
                    body.child(self.line(t.profiles_mixed_port, s.config.mixed_port.to_string()));
            }
        }
        body.child(self.providers(ProviderKind::Proxy))
            .child(self.link(NavPage::Rules))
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
        let mut list = col()
            .w_full()
            .gap(tk::GAP_INLINE)
            .child(self.section(title));
        for name in names {
            let busy = self.client.data.refreshing.contains(&(kind, name.clone()));
            let target = name.clone();
            list = list.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(tk::GAP_COMPACT)
                    .child(
                        text(name.clone())
                            .shrink()
                            .truncate_fade()
                            .color(color(self.palette.text_primary)),
                    )
                    .child(el().grow(1.))
                    .child(self.action(
                        format!("update-{name}"),
                        if busy {
                            self.strings.proxies_refreshing
                        } else {
                            self.strings.proxies_refresh
                        },
                        busy,
                        move |s| s.refresh_provider(kind, target.clone()),
                    )),
            );
        }
        list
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

    fn command_palette(&self) -> El {
        if !self.client.command_palette_open {
            return el();
        }
        let t = self.strings;
        let query = self.client.command_query.text.trim().to_ascii_lowercase();
        let mut panel = col()
            .key("rune-command-palette")
            .w(tk::SIDEBAR_MIN_EXPANDED_W * 2.4)
            .max_w(tk::SIDEBAR_MIN_EXPANDED_W * 3.0)
            .padding(tk::GAP_COMPACT)
            .gap(tk::GAP_INLINE)
            .radius(tk::RADIUS_CARD)
            .fill(color(self.palette.surface))
            .border(1., color(self.palette.border))
            .child(
                self.input(
                    &self.client.command_query,
                    "command-query",
                    t.command_palette_placeholder,
                )
                .on_edit(|s: &mut Client| &mut s.command_query),
            );
        let commands: Vec<(String, fn(&mut Client))> = vec![
            ("Home".into(), command_home),
            ("Proxies".into(), command_proxies),
            ("Profiles".into(), command_profiles),
            ("Settings".into(), command_settings),
            (t.command_action_refresh_proxies.into(), command_refresh),
            (t.settings_geodb_update.into(), command_geodb),
            (t.profiles_preview_diff.into(), command_diff),
            ("Clash Verge".into(), command_verge),
        ];
        for (label, action) in commands {
            if !query.is_empty() && !label.to_ascii_lowercase().contains(&query) {
                continue;
            }
            panel = panel.child(self.action(
                format!("command-{label}"),
                label.clone(),
                false,
                move |s| {
                    action(s);
                    s.close_command_palette();
                },
            ));
        }
        col()
            .key("rune-command-overlay")
            .w_full()
            .h_full()
            .center()
            .child(panel)
    }

    pub(super) fn input(
        &self,
        edit: &rune::TextEdit,
        key: &'static str,
        label: &'static str,
    ) -> El {
        let p = self.palette;
        text_input(edit, TextStyle::new(tk::TEXT_LABEL, 400.))
            .key(key)
            .single_line()
            .label(label)
            .placeholder(label, color(p.text_muted))
            .color(color(p.text_primary))
            .grow(1.)
            .shrink()
            .h(tk::CONTROL_H)
            .px(tk::CONTROL_PX)
            .radius(tk::RADIUS)
            .fill(color(p.surface))
            .border(1., color(p.border))
            .focus_border(color(p.accent))
    }

    fn footer(&self) -> El {
        let t = self.strings;
        let s = self.client;
        let health = match s.session.health {
            EndpointHealth::Connected => t.status_connected,
            EndpointHealth::Disconnected => t.status_disconnected,
            EndpointHealth::Reconnecting => t.status_reconnecting,
            EndpointHealth::RequiresSecret => t.status_requires_secret,
            EndpointHealth::Error(_) => t.status_error,
        };
        let label = if s.session.backend.is_some() {
            t.home_action_disconnect
        } else {
            t.home_action_connect
        };
        let mut status = col()
            .grow(1.)
            .shrink()
            .gap(tk::GAP_INLINE)
            .child(
                text(format!("{}  {health}", t.profiles_tab_endpoints))
                    .font(TextStyle::new(tk::TEXT_LABEL, 500.))
                    .color(color(self.palette.text_primary)),
            )
            .child(
                text(format!("{}  {}", t.home_local_core, self.local_status()))
                    .font(TextStyle::new(tk::TEXT_BODY, 400.))
                    .color(color(self.palette.text_muted)),
            );
        if let Some(error) = s
            .error
            .as_deref()
            .or(s.data.error.as_deref())
            .or(s.local.session.error())
        {
            status = status.child(
                text(error.to_owned())
                    .truncate_fade()
                    .font(TextStyle::new(tk::TEXT_BODY, 400.))
                    .color(color(self.colors.health_error)),
            );
        }
        row()
            .w_full()
            .center_y()
            .gap(tk::GAP_COMPACT)
            .child(status)
            .child(self.action("toggle-endpoint".into(), label, false, |s| {
                if s.session.backend.is_some() {
                    s.disconnect();
                } else {
                    s.connect(s.active);
                }
            }))
    }
}

pub(super) fn view(client: &Client, cx: &mut Cx<Client>) -> El {
    let prefs = &client.preferences;
    cx.zoom(prefs.clamped_zoom());
    cx.reduced_motion(prefs.reduce_motion);
    let dark = match prefs.theme_mode {
        ThemeMode::System => cx.system_dark(),
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    };
    let palette = PaletteSpec::resolve_with_custom(&prefs.palette, dark, &prefs.custom_theme);
    let page = Page {
        client,
        palette,
        colors: palette.network_colors(),
        strings: I18nStrings::for_locale(prefs.effective_locale()),
    };
    let [top, right, bottom, left] = cx.safe_area();
    let width = cx.window_size().0 - left - right;
    let narrow = width < tk::BOTTOM_NAV_BREAKPOINT;
    let pad = if narrow {
        tk::NARROW_CONTENT_PAD
    } else {
        tk::CONTENT_PAD
    };
    let gap = if narrow {
        tk::GAP_COMPACT
    } else {
        tk::SECTION_GAP
    };
    let inner = width
        - 2. * pad
        - if narrow {
            0.
        } else {
            tk::SIDEBAR_MIN_EXPANDED_W + gap
        };
    let content = match client.page {
        NavPage::Home => page.home(inner),
        NavPage::Proxies => page.proxies(inner),
        NavPage::Profiles => page.profiles(),
        NavPage::Settings => page.settings(),
        NavPage::Connections | NavPage::Rules | NavPage::Logs => page.diagnostics(),
    };
    let mut main = row().grow(1.).shrink().w_full().gap(gap);
    if !narrow {
        main = main.child(page.navigation(false));
    }
    main = main.child(
        col()
            .grow(1.)
            .shrink()
            .w(inner)
            .h_full()
            .gap(gap)
            .child(content)
            .child(page.footer()),
    );
    let mut root = col()
        .w_full()
        .h_full()
        .pl(pad + left)
        .pr(pad + right)
        .pt(if cfg!(target_os = "macos") {
            top.max(tk::HEADER_H)
        } else {
            top + pad
        })
        .pb(pad + bottom.max(cx.keyboard_inset()))
        .gap(gap)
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
        .child(page.header())
        .child(main);
    if narrow {
        root = root.child(page.navigation(true));
    }
    root = root.child(page.command_palette());
    root
}
