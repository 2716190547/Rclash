use crate::ui::{press_feel, switch};
use crate::{
    icons,
    profiles::ProfilesTab,
    shell::{tk, Page},
    ui::{
        self, button, button_base, color, icon_button, label, mono_label, setting_card,
        setting_row, ButtonKind,
    },
    Client,
};
use rclash_core::formatting::format_bytes;
use rclash_core::{
    config::Preferences, hotkeys::HotkeyAction, models::CoreConfigPatch, navigation::NavPage,
};
use rune::{col, el, row, El, TextEdit};

mod appearance;
#[cfg(rclash_desktop)]
mod core;
mod dns;
pub(super) use appearance::ThemeDrafts;
pub(super) use dns::DnsDraft;
#[cfg(rclash_desktop)]
pub(super) use core::CoreSettings;

#[cfg(rclash_desktop)]
fn format_hotkey_display(spec: &str) -> String {
    rune::Chord::parse(spec)
        .map(|chord| chord.label())
        .unwrap_or_else(|_| spec.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Appearance,
    #[cfg(rclash_desktop)]
    Tray,
    Network,
    #[cfg(rclash_desktop)]
    Core,
    #[cfg(rclash_desktop)]
    Service,
    Dns,
    About,
}

impl Client {
    pub(super) fn open_settings(&mut self, section: Section) {
        self.navigate(NavPage::Settings);
        self.settings_section = Some(section);
        #[cfg(rclash_desktop)]
        if self.visible && section == Section::Core {
            if !self.geodb_busy {
                self.geodb_statuses =
                    rclash_backend::GeoDbManager::new(self.profiles.paths()).statuses();
            }
            self.refresh_core_source_async();
        }
    }

    fn commit_settings(&mut self, prefs: Preferences) {
        self.preferences = prefs;
        self.settings_error = None;
        self.save_preferences();
        self.sync_desktop_chrome();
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
        self.commit_settings(prefs);
        self.delay_url = TextEdit::new(&self.preferences.delay_test_url);
        self.delay_timeout = TextEdit::new(timeout.to_string());
        self.session.chain_delays.invalidate();
    }

    pub(super) fn refresh_lan_ip_async(&self) {
        let app = self.app.clone();
        self.runtime.spawn(async move {
            let ip = tokio::task::spawn_blocking(|| {
                let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
                sock.connect("8.8.8.8:80").ok()?;
                let ip = sock.local_addr().ok()?.ip();
                if ip.is_loopback() || ip.is_unspecified() {
                    return None;
                }
                Some(ip.to_string())
            })
            .await
            .ok()
            .flatten();
            app.update_if(move |s, _| {
                if s.lan_ip == ip {
                    return false;
                }
                s.lan_ip = ip;
                true
            });
        });
    }

    fn toggle_allow_lan(&mut self) {
        if !self.session.capabilities.allow_runtime_config_patch {
            return;
        }
        let prev = self.config.allow_lan;
        let next = !prev;
        self.config.allow_lan = next;
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let epoch = self.session.epoch;
        let is_managed = self.session.capabilities.is_managed;
        let app = self.app.clone();
        self.runtime.spawn(async move {
            let res = backend
                .patch_configs(CoreConfigPatch {
                    allow_lan: Some(next),
                    ..Default::default()
                })
                .await;
            app.update_if(move |s, _| {
                if s.session.epoch != epoch {
                    return false;
                }
                match res {
                    Ok(()) => {
                        if is_managed && s.preferences.managed_allow_lan != next {
                            s.preferences.managed_allow_lan = next;
                            s.save_preferences();
                        }
                    }
                    Err(err) => {
                        s.config.allow_lan = prev;
                        s.settings_error = Some(err.to_string());
                    }
                }
                true
            });
        });
    }

    pub(super) fn set_hotkey_binding(&mut self, action: HotkeyAction, spec: Option<String>) {
        self.hotkey_recording = None;
        self.hotkey_conflict = None;
        self.change_appearance(|prefs| prefs.hotkeys.set_binding(action, spec));
    }

    pub(super) fn record_hotkey_binding(&mut self, action: HotkeyAction, spec: String) {
        self.hotkey_recording = None;
        if let Some(conflicting) = self.preferences.hotkeys.find_conflict(action, &spec) {
            self.hotkey_conflict = Some((action, spec, conflicting));
            return;
        }
        self.set_hotkey_binding(action, Some(spec));
    }

    fn replace_hotkey_conflict(
        &mut self,
        target: HotkeyAction,
        spec: String,
        conflicting: HotkeyAction,
    ) {
        self.hotkey_conflict = None;
        self.change_appearance(|prefs| {
            prefs.hotkeys.set_binding(conflicting, None);
            prefs.hotkeys.set_binding(target, Some(spec));
        });
    }

    #[cfg(rclash_desktop)]
    pub(super) fn refresh_service_status_async(&self) {
        if self.local.host.is_none() {
            return;
        }
        let app = self.app.clone();
        self.runtime.spawn(async move {
            let status = rclash_backend::DualTrackTunManager::default()
                .detect_available_track()
                .await;
            app.update_if(move |s, _| {
                if s.service_busy || s.service_running == status.service_reachable {
                    return false;
                }
                s.service_running = status.service_reachable;
                if s.service_running {
                    s.service_notice = None;
                }
                true
            });
        });
    }

    #[cfg(rclash_desktop)]
    fn can_manage_service(&self) -> bool {
        self.local.host.as_ref().is_some_and(|host| {
            !cfg!(windows) || (!self.local.session.busy() && !host.service_elevated())
        })
    }

    #[cfg(rclash_desktop)]
    fn install_service(&mut self) {
        if !self.can_manage_service() || self.service_busy {
            return;
        }
        let service_bin = std::env::current_exe()
            .ok()
            .and_then(|e| {
                e.parent().map(|d| {
                    d.join(if cfg!(windows) {
                        "rclash_service.exe"
                    } else {
                        "rclash_service"
                    })
                })
            })
            .unwrap_or_else(|| std::path::PathBuf::from("rclash_service"));
        if !service_bin.is_file() {
            self.service_notice = Some(format!(
                "Service binary not found: {}",
                service_bin.display()
            ));
            return;
        }
        let engine = self.preferences.core_engine;
        let core_bin = rclash_backend::resolve_core_binary_for_engine(
            &self.profiles.paths(),
            engine,
            self.preferences.core_channel,
            self.preferences.custom_core_path.as_deref(),
        )
        .map(|r| r.path);
        let cmd_args = rclash_backend::service_install_command_for_engine(
            &service_bin,
            engine,
            core_bin.as_deref(),
        );
        self.service_busy = true;
        self.service_notice = None;
        let app = self.app.clone();
        self.runtime.spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                rclash_backend::desktop::run_elevated_command(&cmd_args)
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            let status = match &res {
                Ok(()) => Some(
                    rclash_backend::DualTrackTunManager::default()
                        .detect_available_track()
                        .await,
                ),
                Err(_) => None,
            };
            app.update_if(move |s, _| {
                s.service_busy = false;
                match res {
                    Ok(()) => {
                        s.service_running = status.as_ref().is_some_and(|st| st.service_reachable);
                        s.service_notice = status
                            .filter(|st| !st.service_reachable)
                            .map(|st| st.guidance);
                    }
                    Err(err) => s.service_notice = Some(err),
                }
                true
            });
        });
    }

    #[cfg(rclash_desktop)]
    fn uninstall_service(&mut self) {
        if !self.can_manage_service() || self.service_busy {
            return;
        }
        let cmd_args = rclash_backend::service_uninstall_command();
        self.service_busy = true;
        self.service_notice = None;
        let app = self.app.clone();
        self.runtime.spawn(async move {
            let res = tokio::task::spawn_blocking(move || {
                rclash_backend::desktop::run_elevated_command(&cmd_args)
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            app.update_if(move |s, _| {
                s.service_busy = false;
                match res {
                    Ok(()) => {
                        s.service_running = false;
                        s.service_notice = None;
                    }
                    Err(err) => s.service_notice = Some(err),
                }
                true
            });
        });
    }
}

impl Page<'_> {
    pub(super) fn settings(&self, width: f32) -> El {
        let page = col().w_full().gap(tk::SECTION_GAP).children(
            self.client
                .settings_error
                .as_ref()
                .map(|err| self.settings_message(err)),
        );
        match self.client.settings_section {
            None => page.child(self.settings_index()),
            Some(Section::Appearance) => page
                .child(self.appearance(width))
                .child(self.palette_section(width)),
            #[cfg(rclash_desktop)]
            Some(Section::Tray) => page
                .child(self.tray_settings())
                .child(self.hotkeys_settings()),
            Some(Section::Network) => page.child(self.delay_settings(width)),
            #[cfg(rclash_desktop)]
            Some(Section::Core) => page
                .child(self.core_settings(width))
                .child(self.geodb_settings(width)),
            #[cfg(rclash_desktop)]
            Some(Section::Service) => page.child(self.service_settings()),
            Some(Section::Dns) => page.child(self.dns_settings(width)),
            Some(Section::About) => page.child(self.about_settings(width)),
        }
    }

    pub(super) fn section_title(&self, section: Section) -> &'static str {
        let t = self.strings;
        let zh = self.client.preferences.effective_locale()
            == rclash_core::config::SupportedLocale::ZhCn;
        match section {
            Section::Appearance => t.settings_appearance,
            #[cfg(rclash_desktop)]
            Section::Tray => t.settings_tray_section,
            Section::Network => {
                if zh {
                    "网络与测速"
                } else {
                    t.settings_delay_test
                }
            }
            #[cfg(rclash_desktop)]
            Section::Core => t.home_local_core,
            #[cfg(rclash_desktop)]
            Section::Service => t.settings_service_section,
            Section::Dns => {
                if zh {
                    "DNS 与防泄漏"
                } else {
                    "DNS & privacy"
                }
            }
            Section::About => t.settings_about,
        }
    }

    fn settings_index(&self) -> El {
        let t = self.strings;
        let p = self.palette;
        let link = |section, description: &[&str]| {
            let title = self.section_title(section);
            let details = description.join(" · ");
            let arrow = ui::icon_el(
                &icons::CHEVRON_RIGHT,
                p.sizes.sidebar_nav_icon,
                color(p.text_muted),
            );
            setting_row(title, &details, arrow, p)
                .key(format!("settings-{section:?}"))
                .role("button")
                .label(format!("{title} · {details}"))
                .focusable(true)
                .hover_fill(p.control_hover_bg())
                .on_press(move |s: &mut Client| s.open_settings(section))
        };
        ui::setting_group(
            vec![
                link(
                    Section::Appearance,
                    &[
                        t.settings_theme_mode,
                        t.settings_palette,
                        t.settings_ui_zoom,
                        t.settings_language,
                    ],
                ),
                #[cfg(rclash_desktop)]
                link(
                    Section::Tray,
                    &[
                        t.settings_launch_at_login,
                        t.settings_silent_start,
                        t.settings_hotkeys_section,
                    ],
                ),
                link(
                    Section::Network,
                    &[
                        t.auto_best_node,
                        t.settings_delay_url,
                        t.home_lan_proxy,
                        t.settings_manage_endpoints,
                    ],
                ),
                #[cfg(rclash_desktop)]
                link(
                    Section::Core,
                    &[
                        t.settings_core_engine,
                        t.settings_core_channel,
                        t.settings_geodb_section,
                    ],
                ),
                #[cfg(rclash_desktop)]
                link(Section::Service, &[t.settings_service_install, t.home_tun]),
                link(Section::Dns, &["DNS", "DoH", "DoT", "TUN"]),
                link(
                    Section::About,
                    &[t.settings_app_version, t.update_check, t.nav_logs],
                ),
            ],
            p,
        )
        .clip_soft(0.)
        .clip_rounded(p.sizes.radius_card)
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

        let lan_ip_text = s.lan_ip.as_deref().unwrap_or("—");
        let lan_copied = s.lan_ip_copied_until.is_some();
        let can_patch = s.session.capabilities.allow_runtime_config_patch
            && !(cfg!(any(target_os = "android", rclash_ios_device))
                && s.session.capabilities.is_managed);
        let lan_copy = if let Some(ip) = s.lan_ip.clone() {
            icon_button(
                "settings-copy-lan-ip",
                if lan_copied {
                    &icons::CHECK
                } else {
                    &icons::COPY
                },
                if lan_copied {
                    t.home_copied
                } else {
                    t.home_lan_ip
                },
                p.sizes.control_h,
                14.0,
                if lan_copied {
                    p.selection_text()
                } else {
                    color(p.text_muted)
                },
                p,
            )
            .on_press(move |_: &mut Client, tx: &mut rune::Tx| {
                tx.copy_then(ip.clone(), |s: &mut Client, res, tx| {
                    if res.is_ok() {
                        let until = tx.clock() + 1.5;
                        s.lan_ip_copied_until = Some(until);
                        tx.wake_at(until);
                    }
                });
            })
        } else {
            icon_button(
                "settings-copy-lan-ip",
                &icons::COPY,
                t.home_lan_ip,
                p.sizes.control_h,
                14.0,
                color(p.text_muted),
                p,
            )
            .disabled(true)
            .opacity(0.4)
        };
        let lan_toggle = ui::toggle_track(
            "settings-lan-toggle",
            s.config.allow_lan,
            t.home_lan_proxy,
            p,
            false,
            can_patch,
        );
        let lan_toggle = if can_patch {
            lan_toggle.on_press(Client::toggle_allow_lan)
        } else {
            lan_toggle.disabled(true)
        };
        let ep_label = s
            .session
            .active_endpoint
            .as_ref()
            .map(|e| format!("{} ({})", e.short_label(), e.transport.transport_badge()))
            .unwrap_or_else(|| t.status_disconnected.to_owned());
        let manage_ep = button::<Client>(
            "settings-manage-endpoints",
            None,
            t.settings_manage_endpoints,
            p.sizes.control_h,
            ButtonKind::Secondary,
            p,
            |s| {
                s.profiles_tab = ProfilesTab::Endpoints;
                s.navigate(NavPage::Profiles);
            },
        );
        ui::setting_group(
            vec![
                setting_row(
                    t.auto_best_node,
                    if s.preferences.effective_locale()
                        == rclash_core::config::SupportedLocale::ZhCn
                    {
                        "在托管 Concord 的代理组中显示自动优选节点，选中后生效"
                    } else {
                        "Show an automatic option in managed Concord groups. Select it to activate."
                    },
                    switch(
                        "auto-best-node",
                        s.preferences.auto_best_node,
                        t.auto_best_node,
                        p,
                        Client::toggle_auto_best,
                    )
                    .disabled(!s.can_toggle_auto_best()),
                    p,
                ),
                setting_row(t.settings_delay_url, "", url, p),
                setting_row(
                    t.settings_delay_timeout,
                    if timeout_valid { "" } else { "500–30000 ms" },
                    controls,
                    p,
                ),
                setting_row(
                    t.home_lan_proxy,
                    format!(
                        "{} ({}: {lan_ip_text})",
                        t.settings_lan_proxy_desc, t.home_lan_ip
                    ),
                    row()
                        .items_center()
                        .gap(tk::GAP_COMPACT)
                        .child(lan_copy)
                        .child(lan_toggle),
                    p,
                ),
                setting_row(t.settings_endpoints_section, ep_label, manage_ep, p),
            ],
            p,
        )
    }

    #[cfg(rclash_desktop)]
    fn tray_settings(&self) -> El {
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
            login.on_press(|s: &mut Client| {
                if s.toggle_launch_at_login() {
                    let next = s.launch_at_login;
                    s.change_appearance(|prefs| prefs.launch_at_login = next);
                }
            })
        } else {
            login.disabled(true)
        };
        ui::setting_group(
            vec![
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
                setting_row(
                    t.settings_silent_start,
                    t.settings_silent_start_desc,
                    switch::<Client>(
                        "settings-silent-start",
                        s.preferences.silent_start,
                        t.settings_silent_start,
                        p,
                        |s| s.change_appearance(|p| p.silent_start = !p.silent_start),
                    ),
                    p,
                ),
                #[cfg(target_os = "macos")]
                setting_row(
                    t.settings_menubar_speed,
                    format!("↑ {}   ↓ {}", t.home_upload, t.home_download),
                    switch::<Client>(
                        "settings-menubar-speed",
                        s.preferences.macos_menubar_speed,
                        t.settings_menubar_speed,
                        p,
                        |s| s.change_appearance(|p| p.macos_menubar_speed = !p.macos_menubar_speed),
                    ),
                    p,
                ),
                #[cfg(target_os = "macos")]
                setting_row(
                    t.settings_hide_dock_when_closed,
                    "",
                    switch::<Client>(
                        "settings-hide-dock",
                        s.preferences.macos_hide_dock_when_closed,
                        t.settings_hide_dock_when_closed,
                        p,
                        |s| {
                            s.change_appearance(|p| {
                                p.macos_hide_dock_when_closed = !p.macos_hide_dock_when_closed
                            })
                        },
                    ),
                    p,
                ),
            ],
            p,
        )
    }

    #[cfg(rclash_desktop)]
    fn hotkeys_settings(&self) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let prefs = &s.preferences.hotkeys;
        let mut header_ctrl = row().items_center().gap(tk::GAP_COMPACT);
        if prefs.has_bindings() {
            header_ctrl = header_ctrl.child(button::<Client>(
                "hotkeys-reset-all",
                None,
                t.settings_hotkeys_reset_all,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                |s| {
                    s.hotkey_recording = None;
                    s.hotkey_conflict = None;
                    s.change_appearance(|p| p.hotkeys.reset_all());
                },
            ));
        }
        header_ctrl = header_ctrl.child(switch::<Client>(
            "toggle-global-hotkeys",
            prefs.enabled,
            t.settings_hotkeys_enable,
            p,
            |s| s.change_appearance(|p| p.hotkeys.enabled = !p.hotkeys.enabled),
        ));
        let mut rows = vec![setting_row(
            t.settings_hotkeys_enable,
            t.settings_hotkeys_desc,
            header_ctrl,
            p,
        )];
        for action in HotkeyAction::ALL {
            let recording = s.hotkey_recording == Some(action);
            let raw = prefs.binding(action);
            let has_binding = !raw.trim().is_empty();
            let key_label = if recording {
                t.settings_hotkeys_recording.to_owned()
            } else if has_binding {
                format_hotkey_display(raw)
            } else {
                t.settings_hotkeys_unbound.to_owned()
            };
            let mut ctrl = row().items_center().gap(tk::TITLE_GAP);
            if has_binding && !recording {
                ctrl = ctrl.child(ui::text_action::<Client>(
                    format!("hotkey-clear-{}", action.id()),
                    t.settings_hotkeys_clear,
                    p,
                    move |s| s.set_hotkey_binding(action, None),
                ));
            }
            let ctrl = ctrl.child(
                press_feel(
                    row()
                        .key(format!("hotkey-btn-{}", action.id()))
                        .role("button")
                        .focusable(true)
                        .label(action.label(t))
                        .help(t.settings_hotkeys_edit_hint)
                        .h(p.sizes.control_h)
                        .min_w(116.0)
                        .px(tk::CONTROL_PX)
                        .radius(p.sizes.radius)
                        .continuous_corners()
                        .center()
                        .fill(if recording || has_binding {
                            color(p.selection_bg())
                        } else {
                            p.control_bg()
                        })
                        .hover_fill(p.control_hover_bg())
                        .child(mono_label(
                            key_label,
                            p.sizes.text_body,
                            if recording { 500. } else { 400. },
                            if recording || has_binding {
                                p.selection_text()
                            } else {
                                color(p.text_muted)
                            },
                        )),
                )
                .on_press(move |s: &mut Client| {
                    s.hotkey_conflict = None;
                    s.hotkey_recording = if s.hotkey_recording == Some(action) {
                        None
                    } else {
                        Some(action)
                    };
                }),
            );
            let mut item = col()
                .w_full()
                .child(setting_row(action.label(t), "", ctrl, p));
            if let Some((target, new_spec, conflicting)) = s
                .hotkey_conflict
                .as_ref()
                .filter(|(target, _, _)| *target == action)
                .cloned()
            {
                let msg = format!(
                    "{} ({})",
                    t.settings_hotkeys_conflict
                        .replace("{action}", conflicting.label(t)),
                    format_hotkey_display(&new_spec)
                );
                item = item.child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .px(14.0)
                        .pb(tk::GAP_COMPACT)
                        .gap(tk::GAP_COMPACT)
                        .child(label(msg, p.sizes.text_small, 400., color(p.text_muted)).wrap())
                        .child(
                            row()
                                .items_center()
                                .gap(tk::TITLE_GAP)
                                .child(ui::text_action::<Client>(
                                    format!("hotkey-cancel-{}", target.id()),
                                    t.cancel,
                                    p,
                                    |s| s.hotkey_conflict = None,
                                ))
                                .child(button::<Client>(
                                    format!("hotkey-replace-{}", target.id()),
                                    None,
                                    t.settings_hotkeys_replace,
                                    p.sizes.control_h,
                                    ButtonKind::Secondary,
                                    p,
                                    move |s| {
                                        s.replace_hotkey_conflict(
                                            target,
                                            new_spec.clone(),
                                            conflicting,
                                        )
                                    },
                                )),
                        ),
                );
            }
            rows.push(item);
        }
        setting_card(t.settings_hotkeys_section, rows, p)
    }

    #[cfg(rclash_desktop)]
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
                .radius(p.sizes.radius)
                .fill(color(p.bg))
                .border(1., p.hairline())
                .child(
                    label(&asset.name, p.sizes.text_body, 500., color(p.text_primary))
                        .shrink()
                        .truncate_fade(),
                )
                .child(mono_label(value, p.sizes.text_small, 500., ink))
        });
        let update = if s.geodb_busy {
            self.settings_loading("settings-geodb-busy", t.settings_geodb_update)
        } else {
            button(
                "settings-update-geodb",
                Some(&icons::REFRESH),
                t.settings_geodb_update,
                p.sizes.control_h,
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

    #[cfg(rclash_desktop)]
    fn service_settings(&self) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let desktop = s.local.host.is_some();
        let status_desc = if !desktop {
            t.local_unavailable
        } else if s.service_running {
            t.settings_service_installed
        } else {
            t.settings_service_not_installed
        };
        let install_btn = if s.service_busy {
            ui::loading_button_base(
                "settings-install-service",
                &icons::LOADER,
                t.settings_service_installing,
                p.sizes.control_h,
                ButtonKind::Primary,
                p,
            )
            .opacity(0.75)
        } else if !s.can_manage_service() {
            button_base(
                "settings-install-service",
                Some(&icons::SHIELD),
                t.settings_service_install,
                p.sizes.control_h,
                ButtonKind::Primary,
                p,
            )
            .disabled(true)
            .opacity(0.5)
        } else {
            button(
                "settings-install-service",
                Some(&icons::SHIELD),
                t.settings_service_install,
                p.sizes.control_h,
                ButtonKind::Primary,
                p,
                Client::install_service,
            )
            .help(t.settings_service_install_tip)
        };
        let uninstall_btn = if !s.can_manage_service() || s.service_busy {
            button_base(
                "settings-uninstall-service",
                Some(&icons::TRASH),
                if s.service_busy {
                    t.settings_service_uninstalling
                } else {
                    t.settings_service_uninstall
                },
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
            )
            .disabled(true)
            .opacity(0.5)
        } else {
            button(
                "settings-uninstall-service",
                Some(&icons::TRASH),
                t.settings_service_uninstall,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                Client::uninstall_service,
            )
            .help(t.settings_service_uninstall_tip)
        };
        let port = if s.config.mixed_port > 0 {
            s.config.mixed_port
        } else {
            s.preferences.managed_mixed_port
        };
        let snippet = rclash_backend::shell_proxy_export_snippet(
            "127.0.0.1",
            port,
            &s.preferences.sysproxy_bypass,
        );
        let copied = s.shell_export_copied_until.is_some();
        let copy_snippet = snippet.clone();
        let copy_btn = press_feel(button_base(
            "copy-shell-export-btn",
            Some(if copied { &icons::CHECK } else { &icons::COPY }),
            if copied {
                t.home_copied
            } else {
                t.settings_copy_shell_proxy
            },
            p.sizes.control_h,
            ButtonKind::Secondary,
            p,
        ))
        .on_press(move |_: &mut Client, tx: &mut rune::Tx| {
            tx.copy_then(copy_snippet.clone(), |s: &mut Client, res, tx| {
                if res.is_ok() {
                    let until = tx.clock() + 1.5;
                    s.shell_export_copied_until = Some(until);
                    tx.wake_at(until);
                }
            });
        })
        .help(t.settings_copy_shell_tip);

        let mut rows = vec![setting_row(
            t.settings_service_section,
            status_desc,
            row()
                .flex_wrap()
                .items_center()
                .gap(tk::GAP_COMPACT)
                .child(install_btn)
                .child(uninstall_btn),
            p,
        )];
        if desktop && s.session.capabilities.is_managed {
            if let rclash_state::managed::LocalStatus::Running(takeover) = s.local.session.status()
            {
                let zh =
                    s.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
                let status = match (takeover.tun, zh) {
                    (true, true) => "内核已启用 TUN。配置检查无法确认实际流量走向。",
                    (false, true) => "未确认 TUN 已启用，请检查特权服务和内核配置。",
                    (true, false) => "The core reports TUN enabled. A config check cannot verify actual traffic routing.",
                    (false, false) => "TUN is unconfirmed. Check the privileged service and core settings.",
                };
                let detail = s
                    .runtime_report
                    .as_ref()
                    .map_or_else(|| status.to_owned(), |report| format!("{status}\n{report}"));
                rows.push(setting_row(
                    t.home_tun,
                    detail,
                    button(
                        "inspect-tun",
                        None,
                        if zh {
                            "检查运行配置"
                        } else {
                            "Inspect runtime config"
                        },
                        p.sizes.control_h,
                        ButtonKind::Secondary,
                        p,
                        Client::inspect_runtime,
                    )
                    .disabled(s.local.session.busy()),
                    p,
                ));
            }
        }
        if let Some(notice) = &s.service_notice {
            rows.push(
                row()
                    .w_full()
                    .px(14.0)
                    .py(tk::GAP_COMPACT)
                    .child(self.settings_message(notice)),
            );
        }
        rows.push(
            row()
                .w_full()
                .flex_wrap()
                .items_center()
                .justify_between()
                .px(14.0)
                .py(11.0)
                .gap(tk::GAP_COMPACT)
                .child(
                    mono_label(snippet, p.sizes.text_small, 400., color(p.text_muted))
                        .flex_basis(0.)
                        .grow(1.)
                        .min_w(0.)
                        .truncate_fade(),
                )
                .child(copy_btn),
        );
        ui::setting_group(rows, p)
    }

    #[cfg(rclash_desktop)]
    fn desktop_about_rows(&self) -> Vec<El> {
        use rclash_backend::app_update;
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let enabled = s.local.host.is_some() && app_update::configured();
        let update = if s.app_update_busy {
            self.settings_loading(
                "settings-update-busy",
                if s.app_update_package.is_some() {
                    t.update_installing
                } else if s.app_update_status.is_some() {
                    t.settings_core_downloading
                } else {
                    t.update_checking
                },
            )
        } else if !enabled {
            button_base(
                "settings-check-app-update",
                Some(&icons::REFRESH),
                t.update_check,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
            )
            .disabled(true)
            .opacity(0.6)
        } else {
            let (title, icon, action): (_, _, fn(&mut Client)) = if s.app_update_package.is_some() {
                (t.update_install, &icons::CHECK, Client::install_app_update)
            } else if s.app_update_release.is_some() && rclash_backend::app_updater::can_install() {
                (
                    t.update_download_package,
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
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                action,
            )
        };
        let mut version = crate::build_label();
        if let Some(status) = &s.app_update_status {
            version.push('\n');
            version.push_str(status);
        }
        let mut rows = vec![setting_row(t.settings_app_version, version, update, p)];
        if enabled {
            rows.push(setting_row(
                t.update_beta_channel,
                "",
                switch::<Client>(
                    "toggle-beta-updates",
                    s.preferences.beta_updates,
                    t.update_beta_channel,
                    p,
                    |s| {
                        if s.app_update_busy {
                            return;
                        }
                        s.app_update_release = None;
                        s.app_update_package = None;
                        s.app_update_status = None;
                        s.change_appearance(|p| p.beta_updates = !p.beta_updates);
                        s.restore_app_update();
                    },
                )
                .disabled(s.app_update_busy),
                p,
            ));
        }
        let link = |key: &str, title: &str, url: String| {
            press_feel(button_base(
                key,
                Some(&icons::ARROW_UP_RIGHT),
                title,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
            ))
            .on_press(move |_: &mut Client, tx: &mut rune::Tx| {
                let _ = tx.open_url(&url);
            })
        };
        let candidate = s
            .app_update_package
            .as_ref()
            .map(|(v, _)| v.as_str())
            .or_else(|| s.app_update_release.as_ref().map(|r| r.version.as_str()));
        rows.push(setting_row(
            t.update_notes,
            candidate.map_or_else(|| "GitHub Releases".to_owned(), |v| format!("Rclash v{v}")),
            link(
                "app-update-manual",
                t.update_download,
                app_update::releases_url(candidate, s.preferences.beta_updates),
            ),
            p,
        ));
        let website = app_update::website_url(s.preferences.effective_locale());
        rows.push(setting_row(
            t.settings_website,
            website.trim_start_matches("https://").trim_end_matches('/'),
            link(
                "settings-open-website",
                t.menu_help_open_website,
                website.to_owned(),
            ),
            p,
        ));
        rows.push(setting_row(
            "GitHub",
            app_update::GITHUB_REPO.trim_start_matches("https://"),
            link(
                "settings-open-github",
                t.menu_help_open_github,
                app_update::GITHUB_REPO.to_owned(),
            ),
            p,
        ));
        rows
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub(super) fn mobile_update_notice(&self) -> Option<El> {
        let t = self.strings;
        let p = self.palette;
        #[cfg(target_os = "android")]
        if self.client.preferences.android_vpn_reminder.as_deref()
            == Some(env!("CARGO_PKG_VERSION"))
        {
            return Some(setting_row(
                "VPN",
                t.update_vpn,
                button(
                    "update-vpn-ack",
                    Some(&icons::CHECK),
                    "OK",
                    p.sizes.control_h,
                    ButtonKind::Secondary,
                    p,
                    |s: &mut Client| {
                        s.preferences.android_vpn_reminder = None;
                        s.save_preferences();
                    },
                ),
                p,
            ));
        }
        let (version, size) = self.client.updates.candidate()?;
        Some(setting_row(
            format!("Rclash v{version}"),
            format_bytes(size),
            button(
                "update-settings",
                Some(&icons::DOWNLOAD),
                t.nav_settings,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                |s: &mut Client| s.open_settings(Section::About),
            ),
            p,
        ))
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn mobile_about_rows(&self) -> Vec<El> {
        use rclash_backend::app_update;
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let update = &s.updates;
        let candidate = update.candidate();
        let mut version = crate::build_label();
        let check = if update.busy {
            self.settings_loading(
                "settings-update-busy",
                update.message.unwrap_or(t.update_checking),
            )
        } else {
            if let Some(message) = update.message {
                version.push('\n');
                version.push_str(message);
            }
            button(
                "settings-check-app-update",
                Some(&icons::REFRESH),
                t.update_check,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                |s: &mut Client| {
                    s.check_mobile();
                },
            )
            .disabled(!app_update::configured())
        };
        #[cfg(target_os = "android")]
        let check =
            if !update.busy && matches!(update.candidate, crate::mobile::Candidate::Ready(..)) {
                button(
                    "settings-discard-apk",
                    None,
                    t.profiles_delete,
                    p.sizes.control_h,
                    ButtonKind::Secondary,
                    p,
                    Client::discard_apk,
                )
            } else {
                check
            };
        let mut rows = vec![setting_row(t.settings_app_version, version, check, p)];
        #[cfg(target_os = "android")]
        if let Some((version, size)) = candidate {
            let (title, action): (_, fn(&mut Client)) = match update.candidate {
                crate::mobile::Candidate::Ready(..) => (t.update_install, Client::install_apk),
                _ => (t.update_download_package, Client::download_apk),
            };
            rows.push(setting_row(
                format!("Rclash v{version} · {}", format_bytes(size)),
                t.update_apk,
                button(
                    "settings-apk-action",
                    Some(&icons::DOWNLOAD),
                    title,
                    p.sizes.control_h,
                    ButtonKind::Secondary,
                    p,
                    action,
                )
                .disabled(update.busy),
                p,
            ));
        }
        rows.push(setting_row(
            t.update_auto_check,
            "",
            switch::<Client>(
                "toggle-auto-updates",
                s.preferences.auto_update,
                t.update_auto_check,
                p,
                |s| s.change_appearance(|prefs| prefs.auto_update = !prefs.auto_update),
            ),
            p,
        ));
        rows.push(setting_row(
            t.update_beta_channel,
            "",
            switch::<Client>(
                "toggle-beta-updates",
                s.mobile_beta(),
                t.update_beta_channel,
                p,
                Client::change_mobile_channel,
            )
            .disabled(update.busy),
            p,
        ));
        let url = app_update::releases_url(candidate.map(|(v, _)| v), s.mobile_beta());
        let mut details = candidate.map_or_else(
            || "GitHub Releases".to_owned(),
            |(v, bytes)| format!("Rclash v{v} · {}", format_bytes(bytes)),
        );
        if cfg!(target_os = "ios") {
            details.push('\n');
            details.push_str(t.update_ios);
        }
        let link = press_feel(button_base(
            "app-update-manual",
            Some(&icons::ARROW_UP_RIGHT),
            t.update_download,
            p.sizes.control_h,
            ButtonKind::Secondary,
            p,
        ))
        .on_press(move |_: &mut Client, tx: &mut rune::Tx| {
            let _ = tx.open_url(&url);
        });
        rows.push(setting_row(t.update_notes, details, link, p));
        rows
    }

    fn about_settings(&self, width: f32) -> El {
        let t = self.strings;
        let p = self.palette;
        let core_version = self
            .client
            .session
            .version
            .as_ref()
            .map(|v| v.version.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or("—");
        let logs = button::<Client>(
            "settings-open-logs",
            Some(&icons::TERMINAL),
            t.nav_logs,
            p.sizes.control_h,
            ButtonKind::Secondary,
            p,
            |s| s.navigate(NavPage::Logs),
        );
        let diag_item = |title: &'static str, value: String| {
            row()
                .min_w(0.)
                .items_center()
                .justify_between()
                .gap(tk::GAP_TOOLBAR)
                .py(2.)
                .child(label(title, p.sizes.text_body, 400., color(p.text_muted)))
                .child(
                    mono_label(
                        value.clone(),
                        p.sizes.text_small,
                        400.,
                        color(p.text_primary),
                    )
                    .shrink()
                    .truncate_fade()
                    .help(value),
                )
        };
        #[cfg(rclash_desktop)]
        let mut rows = self.desktop_about_rows();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let mut rows = self.mobile_about_rows();
        #[cfg(not(any(rclash_desktop, target_os = "android", target_os = "ios")))]
        let mut rows = vec![];
        if let Some(error) = &self.client.bootstrap_error {
            let zh = self.client.preferences.effective_locale()
                == rclash_core::config::SupportedLocale::ZhCn;
            rows.push(setting_row(
                if zh {
                    "启动时未能加载托管内核"
                } else {
                    "Managed core failed at startup"
                },
                error,
                el(),
                p,
            ));
        }
        rows.push(setting_row(t.nav_logs, "", logs, p));
        let details = el()
            .w_full()
            .px(tk::GAP_CARD)
            .py(tk::ROW_PY)
            .equal_columns(if width >= tk::HOME_CONTROLS_INLINE_W {
                2
            } else {
                1
            })
            .gap(tk::GAP_COMPACT)
            .child(diag_item(t.settings_core_version, core_version.to_owned()));
        #[cfg(rclash_desktop)]
        let details = {
            let paths = self.client.profiles.paths();
            details
                .child(diag_item(
                    t.settings_config_dir,
                    paths.config_dir.display().to_string(),
                ))
                .child(diag_item(
                    t.settings_data_dir,
                    paths.data_dir.display().to_string(),
                ))
        };
        rows.push(details);
        ui::setting_group(rows, p)
    }

    fn settings_message(&self, message: &str) -> El {
        label(
            message,
            self.palette.sizes.text_body,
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
            .h(p.sizes.control_h)
            .gap(tk::TITLE_GAP)
            .children(
                (!self.client.reduce_motion())
                    .then(|| ui::spinner(key, p.sizes.text_nav, color(p.accent))),
            )
            .child(label(title, p.sizes.text_body, 500., color(p.text_muted)))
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
                p.sizes.control_h,
                ButtonKind::Primary,
                p,
                save,
            )
        } else {
            button_base(
                key,
                icon,
                title,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
            )
            .disabled(true)
            .opacity(0.6)
        }
    }
}
