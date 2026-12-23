use crate::{
    icons,
    shell::{tk, Page},
    ui::{self, button, color, label, mono_label, setting_card, setting_row, ButtonKind},
    Client,
};
use rclash_core::{config::Preferences, formatting::format_bytes, navigation::NavPage};
use rune::{col, el, row, El, TextEdit};

mod appearance;
mod core;
pub(super) use appearance::ThemeDrafts;
pub(super) use core::CoreSettings;

impl Client {
    // Keep draft inputs editable on write failure. A failed save must not silently
    // become part of a later, unrelated preference write.
    fn commit_settings(&mut self, prefs: Preferences) -> bool {
        match prefs.save_atomic(&self.preferences_path) {
            Ok(()) => {
                self.preferences = prefs;
                self.settings_error = None;
                true
            }
            Err(err) => {
                self.settings_error = Some(err.to_string());
                false
            }
        }
    }

    fn change_appearance(&mut self, edit: impl FnOnce(&mut Preferences)) {
        let mut prefs = self.preferences.clone();
        edit(&mut prefs);
        self.commit_settings(prefs);
    }

    fn delay_timeout_ms(&self) -> Option<u32> {
        self.delay_timeout
            .text
            .trim()
            .parse()
            .ok()
            .filter(|ms| (500..=30_000).contains(ms))
    }

    fn save_delay(&mut self) {
        let url = self.delay_url.text.trim();
        let Some(timeout) = self.delay_timeout_ms().filter(|_| !url.is_empty()) else {
            return;
        };
        let mut prefs = self.preferences.clone();
        prefs.delay_test_url = url.to_owned();
        prefs.delay_test_timeout_ms = timeout;
        if self.commit_settings(prefs) {
            self.delay_url = TextEdit::new(&self.preferences.delay_test_url);
            self.delay_timeout = TextEdit::new(timeout.to_string());
            self.session.chain_delays.invalidate();
        }
    }
}

impl Page<'_> {
    pub(super) fn settings(&self, width: f32) -> El {
        col()
            .w_full()
            .gap(tk::SECTION_GAP)
            .children(
                self.client
                    .settings_error
                    .as_ref()
                    .map(|err| self.settings_message(err)),
            )
            .child(self.appearance(width))
            .child(self.palette_section(width))
            .child(self.delay_settings(width))
            .child(self.core_settings(width))
            .child(self.geodb_settings(width))
            .child(self.about_settings())
    }

    fn delay_settings(&self, width: f32) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let url = self
            .input(&s.delay_url, "delay-url", t.settings_delay_url)
            .on_edit(|s: &mut Client| &mut s.delay_url);
        let has_url = !s.delay_url.text.trim().is_empty();
        let url = self.validated_input(url, has_url);
        let url = if width < tk::HOME_CONTROLS_INLINE_W {
            row().w_full()
        } else {
            row().w(320.)
        }
        .child(url);
        let timeout = self
            .input(&s.delay_timeout, "delay-timeout", t.settings_delay_timeout)
            .on_edit(|s: &mut Client| &mut s.delay_timeout);
        let ms = s.delay_timeout_ms();
        let timeout_valid = ms.is_some();
        let changed = has_url
            && ms.is_some_and(|ms| {
                s.delay_url.text.trim() != s.preferences.delay_test_url
                    || ms != s.preferences.delay_test_timeout_ms
            });
        let controls = row()
            .max_w_full()
            .flex_wrap()
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(
                row()
                    .w(104.)
                    .child(self.validated_input(timeout, timeout_valid)),
            )
            .child(self.settings_save("settings-save-delay-url", changed, Client::save_delay));
        setting_card(
            t.settings_delay_test,
            vec![
                setting_row(t.settings_delay_url, "", url, p),
                setting_row(
                    t.settings_delay_timeout,
                    if timeout_valid { "" } else { "500–30000 ms" },
                    controls,
                    p,
                ),
            ],
            p,
        )
    }

    fn geodb_settings(&self, width: f32) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let assets = s.geodb_statuses.iter().map(|asset| {
            let (value, ink) = if asset.exists {
                (format_bytes(asset.size_bytes), color(p.text_muted))
            } else {
                (
                    t.settings_geodb_missing.to_owned(),
                    color(p.colors.health_reconnecting),
                )
            };
            row()
                .min_w(0.)
                .px(tk::CONTROL_PX)
                .py(tk::GAP_COMPACT)
                .items_center()
                .justify_between()
                .gap(tk::GAP_COMPACT)
                .radius(tk::RADIUS)
                .fill(color(p.bg))
                .border(1., p.hairline())
                .child(
                    label(&asset.name, tk::TEXT_BODY, 500., color(p.text_primary))
                        .shrink()
                        .truncate_fade(),
                )
                .child(mono_label(value, tk::TEXT_SMALL, 500., ink))
        });
        let update = if s.geodb_busy {
            self.settings_loading("settings-geodb-busy", t.settings_geodb_update)
        } else {
            button(
                "settings-update-geodb",
                Some(&icons::REFRESH),
                t.settings_geodb_update,
                tk::CONTROL_H,
                ButtonKind::Secondary,
                p,
                Client::update_geodb,
            )
            .help(t.settings_geodb_update_tip)
        };
        let content = col()
            .w_full()
            .padding(tk::GAP_CARD)
            .gap(tk::GAP_TOOLBAR)
            .child(
                el().w_full()
                    .equal_columns(if width >= 720. { 2 } else { 1 })
                    .gap(tk::GAP_COMPACT)
                    .children(assets),
            )
            .children(s.geodb_error.as_ref().map(|err| self.settings_message(err)))
            .child(row().w_full().justify_end().child(update));
        setting_card(t.settings_geodb_section, vec![content], p)
    }

    fn about_settings(&self) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let desktop = s.local.host.is_some();
        let login = ui::toggle_track(
            "settings-launch-at-login",
            s.launch_at_login,
            t.settings_launch_at_login,
            p,
            false,
            desktop,
        );
        let login = if desktop {
            login.on_press(Client::toggle_launch_at_login)
        } else {
            login.disabled(true)
        };
        let update = if s.app_update_busy {
            self.settings_loading(
                "settings-update-busy",
                if s.app_update_status.is_some() {
                    t.update_installing
                } else {
                    t.update_checking
                },
            )
        } else if !desktop {
            ui::button_base(
                "settings-check-app-update",
                Some(&icons::REFRESH),
                t.update_check,
                tk::CONTROL_H,
                ButtonKind::Secondary,
                p,
            )
            .disabled(true)
            .opacity(0.6)
        } else {
            let (title, icon, action): (_, _, fn(&mut Client)) = if s.app_update_package.is_some() {
                (t.update_install, &icons::CHECK, Client::install_app_update)
            } else if s.app_update_release.is_some() {
                (
                    t.update_download,
                    &icons::DOWNLOAD,
                    Client::download_app_update,
                )
            } else {
                (t.update_check, &icons::REFRESH, Client::check_app_update)
            };
            button(
                "settings-check-app-update",
                Some(icon),
                title,
                tk::CONTROL_H,
                ButtonKind::Secondary,
                p,
                action,
            )
        };
        let endpoint = s
            .session
            .active_endpoint
            .as_ref()
            .map(|ep| ep.short_label())
            .unwrap_or_else(|| t.status_disconnected.to_owned());
        let version = match &s.session.version {
            Some(v) if !v.version.is_empty() => {
                format!("{endpoint} · {} {}", t.settings_core_version, v.version)
            }
            _ => endpoint,
        };
        let mut app_version = format!("{} · Rune", env!("CARGO_PKG_VERSION"));
        if let Some(status) = &s.app_update_status {
            app_version.push_str(&format!(" · {status}"));
        }
        let logs = button::<Client>(
            "settings-open-logs",
            Some(&icons::TERMINAL),
            t.nav_logs,
            tk::CONTROL_H,
            ButtonKind::Secondary,
            p,
            |s| s.navigate(NavPage::Logs),
        );
        setting_card(
            t.settings_about,
            vec![
                setting_row(t.settings_app_version, app_version, update, p),
                setting_row(t.settings_endpoints_section, version, logs, p),
                setting_row(
                    t.settings_launch_at_login,
                    if desktop {
                        t.settings_launch_at_login_desc
                    } else {
                        t.local_unavailable
                    },
                    login,
                    p,
                ),
            ],
            p,
        )
    }

    fn settings_message(&self, message: &str) -> El {
        label(
            message,
            tk::TEXT_BODY,
            500.,
            self.palette.destructive_text(),
        )
        .w_full()
        .wrap()
    }

    fn settings_loading(&self, key: &'static str, title: &str) -> El {
        let p = self.palette;
        row()
            .items_center()
            .h(tk::CONTROL_H)
            .gap(tk::TITLE_GAP)
            .children(
                (!self.client.reduce_motion())
                    .then(|| ui::spinner(key, tk::TEXT_NAV, color(p.accent))),
            )
            .child(label(title, tk::TEXT_BODY, 500., color(p.text_muted)))
    }

    fn validated_input(&self, input: El, valid: bool) -> El {
        if valid {
            return input;
        }
        let ink = self.palette.destructive_text();
        input.border(1., ink).focus_border(ink).invalid(true)
    }

    fn settings_save(
        &self,
        key: &'static str,
        enabled: bool,
        save: impl Fn(&mut Client) + 'static,
    ) -> El {
        let p = self.palette;
        let icon = Some(&icons::CHECK);
        let title = self.strings.settings_save;
        if enabled {
            button(
                key,
                icon,
                title,
                tk::CONTROL_H,
                ButtonKind::Primary,
                p,
                save,
            )
        } else {
            crate::ui::button_base(key, icon, title, tk::CONTROL_H, ButtonKind::Secondary, p)
                .disabled(true)
                .opacity(0.6)
        }
    }

    // Use the platform picker for small, finite settings. On platforms without
    // popup menus, keep the same choices available via a cycle button.
    fn picker<T: Copy + Eq + 'static, const N: usize>(
        &self,
        key: &'static str,
        title: &'static str,
        selected: T,
        choices: [(T, &'static str); N],
        select: fn(&mut Client, T),
    ) -> El {
        use crate::ui::{color, icon_el, label, press_feel};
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
                .h(tk::CONTROL_H)
                .px(tk::GAP_COMPACT)
                .gap(tk::TITLE_GAP)
                .items_center()
                .justify_between()
                .radius(tk::RADIUS)
                .fill(p.control_bg())
                .hover_fill(p.control_hover_bg())
                .child(
                    label(current, tk::TEXT_LABEL, 500., color(p.text_primary))
                        .shrink()
                        .truncate_fade(),
                )
                .child(icon_el(
                    if native {
                        &icons::CHEVRON_DOWN
                    } else {
                        &icons::CHEVRON_RIGHT
                    },
                    tk::TEXT_LABEL,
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
}
