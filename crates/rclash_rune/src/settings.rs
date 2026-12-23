use crate::{
    icons,
    shell::{tk, Page},
    ui::{button, setting_card, setting_row, switch, ButtonKind},
    Client,
};
use rclash_core::{config::SupportedLocale, formatting::format_bytes, navigation::NavPage};
use rune::{col, el, row, El};

impl Page<'_> {
    pub(super) fn settings(&self, width: f32) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let prefs = &s.preferences;
        let zh = prefs.effective_locale() == SupportedLocale::ZhCn;
        let launch_at_login = s.launch_at_login;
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
            .gap(tk::SECTION_GAP)
            .child(self.appearance())
            .child(self.palette_section(width))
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
}

mod appearance;
pub(super) use appearance::ThemeDrafts;

impl Page<'_> {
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
