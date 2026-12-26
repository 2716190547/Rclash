use crate::{
    icons,
    shell::{tk, Page},
    ui::{
        badge, button, button_base, color, icon_button, label, mono_label, press_feel, segmented,
        setting_group, setting_row, ButtonKind,
    },
    Client,
};
use rclash_backend::{resolve_core_binary_for_engine, CoreBinarySource, ResolvedCoreBinary};
use rclash_core::{
    config::{CoreChannel, CoreEngine, Preferences},
    navigation::NavPage,
};
use rclash_state::managed::{HostCommand, LocalStatus};
use rune::{row, El, TextEdit};
use std::path::Path;

pub(crate) struct CoreSettings {
    engine: CoreEngine,
    channel: CoreChannel,
    path: TextEdit,
    port: TextEdit,
    bypass: TextEdit,
    resolved: Option<ResolvedCoreBinary>,
    pub(crate) error: Option<String>,
}

impl CoreSettings {
    pub(crate) fn new(prefs: &Preferences) -> Self {
        Self {
            engine: prefs.core_engine,
            channel: prefs.core_channel,
            path: TextEdit::new(
                prefs
                    .custom_core_path
                    .as_deref()
                    .and_then(Path::to_str)
                    .unwrap_or_default(),
            ),
            port: TextEdit::new(prefs.managed_mixed_port.to_string()),
            bypass: TextEdit::new(prefs.sysproxy_bypass.join(", ")),
            resolved: None,
            error: None,
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn preview_custom(&mut self) {
        self.channel = CoreChannel::Custom;
        self.port = TextEdit::new("65536");
    }

    fn port(&self) -> Option<u16> {
        self.port.text.trim().parse().ok().filter(|&v| v != 0)
    }

    fn changed(&self, prefs: &Preferences) -> bool {
        self.engine != prefs.core_engine
            || self.channel != prefs.core_channel
            || self.port() != Some(prefs.managed_mixed_port)
            || (self.channel == CoreChannel::Custom
                && Some(Path::new(self.path.text.trim())) != prefs.custom_core_path.as_deref())
    }
}

impl Client {
    pub(crate) fn refresh_core_source_async(&self) {
        let paths = self.profiles.paths();
        let engine = self.preferences.core_engine;
        let channel = self.preferences.core_channel;
        let custom_path = self.preferences.custom_core_path.clone();
        let app = self.app.clone();
        self.runtime.spawn(async move {
            let resolved_custom = custom_path.clone();
            let (resolved, tag) = tokio::task::spawn_blocking(move || {
                let resolved = resolve_core_binary_for_engine(
                    &paths,
                    engine,
                    channel,
                    resolved_custom.as_deref(),
                );
                let tag = resolved
                    .as_ref()
                    .filter(|_| engine == CoreEngine::Concord && channel == CoreChannel::Stable)
                    .and_then(|b| rclash_backend::concord::installed_tag(&paths, &b.path));
                (resolved, tag)
            })
            .await
            .unwrap_or_default();
            app.update_if(move |state, _| {
                if state.preferences.core_engine != engine
                    || state.preferences.core_channel != channel
                    || state.preferences.custom_core_path != custom_path
                {
                    return false;
                }
                if let Some(tag) = tag {
                    state.concord.current = Some(tag);
                } else if state.core_settings.resolved == resolved {
                    return false;
                }
                state.core_settings.resolved = resolved;
                true
            });
        });
    }

    fn can_edit_core(&self) -> bool {
        self.local.can_edit() && !self.core_download_busy && !self.profiles.is_busy()
    }

    fn select_engine(&mut self, engine: CoreEngine) {
        if !self.can_edit_core() || engine == self.core_settings.engine {
            return;
        }
        if self.preferences.dns.strategy != rclash_core::config::DnsStrategy::Follow
            && !rclash_backend::override_pipeline::dns::supported(engine)
        {
            let zh =
                self.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
            self.core_settings.error = Some(
                if zh {
                    "请先将 DNS 策略切换为跟随配置"
                } else {
                    "Set DNS to Follow profile before switching cores"
                }
                .into(),
            );
            return;
        }
        let draft = &mut self.core_settings;
        draft.error = None;
        draft.engine = engine;
        // A binary selected for one engine must never be reused for another.
        draft.path = TextEdit::default();
        if draft.channel == CoreChannel::Custom || !engine.uses_manifest_downloader() {
            draft.channel = CoreChannel::Stable;
        }
    }

    fn select_channel(&mut self, channel: CoreChannel) {
        if self.can_edit_core() {
            self.core_settings.error = None;
            self.core_settings.channel = channel;
        }
    }

    fn reload_core_settings(&mut self) {
        self.core_settings = CoreSettings::new(&self.preferences);
        self.refresh_core_source_async();
    }

    fn save_sysproxy_bypass(&mut self) {
        let parsed: Vec<String> = self
            .core_settings
            .bypass
            .text
            .split([',', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let next = if parsed.is_empty() {
            rclash_core::config::default_sysproxy_bypass()
        } else {
            parsed
        };
        self.core_settings.bypass = TextEdit::new(next.join(", "));
        self.change_appearance(|prefs| prefs.sysproxy_bypass = next);
    }

    fn reset_sysproxy_bypass(&mut self) {
        let next = rclash_core::config::default_sysproxy_bypass();
        self.core_settings.bypass = TextEdit::new(next.join(", "));
        self.change_appearance(|prefs| prefs.sysproxy_bypass = next);
    }

    fn save_core_settings(&mut self) {
        if !self.can_edit_core() {
            return;
        }
        let draft = &self.core_settings;
        let Some(port) = draft.port() else {
            return;
        };
        let mut prefs = self.preferences.clone();
        if draft.channel == CoreChannel::Custom {
            let path = Path::new(draft.path.text.trim());
            if draft.path.text.trim().is_empty() {
                return;
            }
            if !path.is_absolute() || !path.is_file() {
                let t = rclash_core::i18n::I18nStrings::for_locale(prefs.effective_locale());
                self.core_settings.error = Some(format!(
                    "{} · {}",
                    t.settings_custom_core_path, t.settings_core_source_missing
                ));
                return;
            }
            prefs.custom_core_path = Some(path.to_owned());
        } else if draft.engine != prefs.core_engine {
            prefs.custom_core_path = None;
        }
        prefs.core_engine = draft.engine;
        prefs.core_channel = draft.channel;
        prefs.managed_mixed_port = port;
        if let Err(error) = self.prefs_writer.save_now(&prefs) {
            self.core_settings.error = Some(error.to_string());
            return;
        }
        self.preferences = prefs;
        self.session.chain_delays.invalidate();
        self.core_download_status = None;
        self.concord = Default::default();
        self.reload_core_settings();
    }
}

impl Page<'_> {
    pub(super) fn core_settings(&self, width: f32) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let prefs = &s.preferences;
        let draft = &s.core_settings;
        let editable = s.can_edit_core();
        let changed = editable && draft.changed(prefs);
        let status = setting_row(
            t.home_status,
            s.local.session.error().unwrap_or_default(),
            self.core_actions(),
            p,
        );
        let engines = [
            (
                "engine-mihomo",
                CoreEngine::Mihomo,
                t.settings_engine_mihomo,
            ),
            ("engine-meow", CoreEngine::Meow, t.settings_engine_meow),
            (
                "engine-clash",
                CoreEngine::ClashRs,
                t.settings_engine_clash_rs,
            ),
            (
                "engine-concord",
                CoreEngine::Concord,
                CoreEngine::Concord.display_name(),
            ),
        ];
        let channels = [
            (
                "channel-stable",
                CoreChannel::Stable,
                t.settings_channel_stable,
            ),
            (
                "channel-alpha",
                CoreChannel::Alpha,
                t.settings_channel_alpha,
            ),
            (
                "channel-custom",
                CoreChannel::Custom,
                t.settings_channel_custom,
            ),
        ];
        let engine = self.core_choice(
            "settings-engine",
            t.settings_core_engine,
            if editable {
                draft.engine
            } else {
                prefs.core_engine
            },
            engines,
            width,
            320.,
            Client::select_engine,
        );
        let selected_channel = if editable {
            draft.channel
        } else {
            prefs.core_channel
        };
        let channel =
            if draft.engine == CoreEngine::Concord && selected_channel != CoreChannel::Alpha {
                self.core_choice(
                    "settings-channel",
                    t.settings_core_channel,
                    selected_channel,
                    [channels[0], channels[2]],
                    width,
                    240.,
                    Client::select_channel,
                )
            } else {
                self.core_choice(
                    "settings-channel",
                    t.settings_core_channel,
                    selected_channel,
                    channels,
                    width,
                    240.,
                    Client::select_channel,
                )
            };
        let mut rows = vec![
            status,
            setting_row(t.settings_core_engine, "", engine, p),
            setting_row(t.settings_core_channel, "", channel, p),
        ];
        if editable && draft.channel == CoreChannel::Custom {
            let mut path = row().w_full().items_center().gap(tk::GAP_COMPACT).child(
                self.input(
                    &draft.path,
                    "settings-custom-path",
                    t.settings_custom_core_path,
                )
                .on_edit(|s: &mut Client| &mut s.core_settings.path),
            );
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            {
                path = path.child(
                    icon_button(
                        "settings-browse-core",
                        &icons::FOLDER,
                        t.settings_custom_core_path,
                        p.sizes.control_h,
                        p.sizes.text_section,
                        color(p.text_muted),
                        p,
                    )
                    .on_press(move |_: &mut Client, tx: &mut rune::Tx| {
                        let options = rune::FileDialogOptions {
                            title: t.settings_custom_core_path.into(),
                            ..Default::default()
                        };
                        tx.open_file(options, |s: &mut Client, result, _| match result {
                            Ok(Some(file)) if s.can_edit_core() => {
                                s.core_settings.error = None;
                                s.core_settings.path =
                                    TextEdit::new(file.to_string_lossy().as_ref())
                            }
                            Err(error) => s.core_settings.error = Some(error.to_string()),
                            _ => {}
                        });
                    }),
                );
            }
            rows.push(setting_row(t.settings_custom_core_path, "", path, p));
        }
        let invalid = editable && draft.port().is_none();
        let port = if editable {
            let input = self
                .input(&draft.port, "settings-port", t.settings_managed_port)
                .on_edit(|s: &mut Client| &mut s.core_settings.port);
            row().w(104.).child(self.validated_input(input, !invalid))
        } else {
            mono_label(
                prefs.managed_mixed_port.to_string(),
                p.sizes.text_label,
                500.,
                color(p.text_primary),
            )
        };
        rows.push(setting_row(
            t.settings_managed_port,
            if invalid { t.settings_invalid_port } else { "" },
            port,
            p,
        ));
        if changed {
            let controls = row()
                .items_center()
                .gap(tk::GAP_COMPACT)
                .flex_wrap()
                .child(button(
                    "settings-core-cancel",
                    None,
                    t.cancel,
                    p.sizes.control_h,
                    ButtonKind::Ghost,
                    p,
                    Client::reload_core_settings,
                ));
            let valid = !invalid
                && (draft.channel != CoreChannel::Custom || !draft.path.text.trim().is_empty());
            let controls = controls.child(self.settings_save(
                "settings-core-save",
                valid,
                Client::save_core_settings,
            ));
            rows.push(
                row()
                    .w_full()
                    .justify_end()
                    .px(tk::GAP_CARD)
                    .py(tk::GAP_COMPACT)
                    .child(controls),
            );
        }
        if let Some(message) = &draft.error {
            rows.push(
                label(message, p.sizes.text_body, 500., p.destructive_text())
                    .w_full()
                    .px(tk::GAP_CARD)
                    .py(tk::GAP_COMPACT)
                    .wrap(),
            );
        }
        rows.push(self.core_source(changed));
        if !changed && s.concord_enabled() {
            rows.push(self.concord_release());
        }
        let bypass_input = self
            .input(
                &draft.bypass,
                "settings-sysproxy-bypass",
                t.settings_sysproxy_bypass,
            )
            .min_w(200.)
            .max_w(280.)
            .on_edit(|s: &mut Client| &mut s.core_settings.bypass);
        let bypass_controls = row()
            .max_w_full()
            .flex_wrap()
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(bypass_input)
            .child(button(
                "settings-reset-bypass",
                None,
                t.settings_sysproxy_reset_default,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                Client::reset_sysproxy_bypass,
            ))
            .child(button(
                "settings-save-bypass",
                Some(&icons::CHECK),
                t.settings_save,
                p.sizes.control_h,
                ButtonKind::Primary,
                p,
                Client::save_sysproxy_bypass,
            ));
        rows.push(setting_row(
            t.settings_sysproxy_bypass,
            t.settings_sysproxy_bypass_desc,
            bypass_controls,
            p,
        ));
        setting_group(rows, p)
    }

    fn core_choice<T: Copy + Eq + 'static, const N: usize>(
        &self,
        key: &'static str,
        title: &'static str,
        selected: T,
        choices: [(&'static str, T, &'static str); N],
        width: f32,
        control_width: f32,
        select: fn(&mut Client, T),
    ) -> El {
        let p = self.palette;
        if !self.client.can_edit_core() {
            let name = choices
                .iter()
                .find(|(_, value, _)| *value == selected)
                .map_or("—", |option| option.2);
            label(name, p.sizes.text_label, 500., color(p.text_primary))
        } else if width < tk::HOME_CONTROLS_INLINE_W {
            self.picker(
                key,
                title,
                selected,
                choices.map(|(_, value, name)| (value, name)),
                select,
            )
        } else {
            segmented(key, selected, choices, true, p, select)
                .w(control_width)
                .shrink()
        }
    }

    fn concord_release(&self) -> El {
        let s = self.client;
        let p = self.palette;
        let t = self.strings;
        let u = &s.concord;
        let zh = s.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
        let current = u
            .current
            .as_deref()
            .or_else(|| {
                s.session
                    .version
                    .as_ref()
                    .filter(|_| s.session.capabilities.is_managed)
                    .map(|v| v.version.as_str())
            })
            .filter(|version| !version.is_empty());
        let mut description = current
            .map(|v| format!("{} {v}", t.settings_core_version))
            .unwrap_or_default();
        let installing = matches!(
            s.local.session.pending_command(),
            Some(HostCommand::InstallConcord(_))
        );
        let mut actions = row()
            .max_w_full()
            .items_center()
            .flex_wrap()
            .gap(tk::GAP_COMPACT);
        if let Some(release) = &u.latest {
            if !description.is_empty() {
                description.push_str(" · ");
            }
            description.push_str(&format!(
                "{} {}",
                if zh { "最新" } else { "Latest" },
                release.tag
            ));
            let url = rclash_backend::concord::notes_url(release);
            actions = actions.child(
                press_feel(button_base(
                    "concord-notes",
                    Some(&icons::ARROW_UP_RIGHT),
                    t.update_notes,
                    p.sizes.control_h,
                    ButtonKind::Secondary,
                    p,
                ))
                .on_press(move |_: &mut Client, tx: &mut rune::Tx| {
                    let _ = tx.open_url(&url);
                }),
            );
        }
        let running = matches!(s.local.session.status(), LocalStatus::Running(_));
        let status = if let Some(error) = &u.error {
            error.as_str()
        } else if installing {
            t.update_installing
        } else if u.ready && !running {
            if zh {
                "已下载，启动本机内核后可安装"
            } else {
                "Downloaded. Start the local core to install."
            }
        } else if u.ready {
            if zh {
                "已验证，安装会短暂重启内核，可能需要管理员授权"
            } else {
                "Verified. Installing briefly restarts the core and may require administrator access."
            }
        } else if u.latest.is_some() && !u.available() {
            t.update_current
        } else if zh {
            "每 6 小时自动检查稳定版"
        } else {
            "Checks for stable releases every 6 hours"
        };
        if !description.is_empty() {
            description.push('\n');
        }
        description.push_str(status);
        if !u.notes.is_empty() && u.available() {
            description.push('\n');
            description.push_str(&u.notes);
        }
        if u.checking || installing {
            actions = actions.child(self.settings_loading(
                "concord-checking",
                if installing {
                    t.update_installing
                } else {
                    t.update_checking
                },
            ));
        } else if !s.core_download_busy {
            actions = actions.child(button(
                "concord-check",
                None,
                t.update_check,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                |s: &mut Client| {
                    s.check_concord(false);
                },
            ));
            if u.available() {
                actions = actions.child(
                    button(
                        "concord-install",
                        Some(&icons::DOWNLOAD),
                        if u.ready {
                            t.update_install
                        } else {
                            t.update_download_package
                        },
                        p.sizes.control_h,
                        ButtonKind::Secondary,
                        p,
                        |s: &mut Client| s.download_concord(false),
                    )
                    .disabled(
                        u.ready
                            && (!running
                                || s.local.session.busy()
                                || s.service_busy
                                || s.app_update_busy
                                || s.profiles.is_busy()),
                    ),
                );
            }
        }
        setting_row("Concord", description, actions, p)
    }

    fn core_source(&self, changed: bool) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let prefs = &s.preferences;
        let draft = &s.core_settings;
        let (source, path) = match &draft.resolved {
            Some(binary) => (
                match binary.source {
                    CoreBinarySource::Bundled => t.settings_core_source_bundled,
                    CoreBinarySource::Downloaded(_) => t.settings_core_source_downloaded,
                    CoreBinarySource::EnvOverride => t.settings_core_source_env,
                    CoreBinarySource::Custom => t.settings_core_source_custom,
                },
                binary.path.display().to_string(),
            ),
            None => (t.settings_core_source_missing, String::new()),
        };
        let mut actions = row()
            .max_w_full()
            .items_center()
            .flex_wrap()
            .gap(tk::GAP_COMPACT)
            .child(badge(p, source, p.control_bg(), color(p.text_muted)));
        if s.core_download_busy {
            actions = actions
                .child(self.settings_loading("settings-core-busy", t.settings_core_downloading));
        } else if !changed
            && !s.local.session.busy()
            && !s.profiles.is_busy()
            && prefs.core_engine.uses_manifest_downloader()
            && prefs.core_channel != CoreChannel::Custom
        {
            actions = actions.child(button(
                "settings-download-core",
                Some(&icons::DOWNLOAD),
                t.settings_core_download,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                Client::download_core,
            ));
        }
        let mut description = prefs.core_engine.display_name().to_string();
        if changed {
            let channel = match prefs.core_channel {
                CoreChannel::Stable => t.settings_channel_stable,
                CoreChannel::Alpha => t.settings_channel_alpha,
                CoreChannel::Custom => t.settings_channel_custom,
            };
            description.push_str(&format!(" · {channel} · {}", prefs.managed_mixed_port));
        }
        if let Some(version) = &s.core_download_status {
            description.push_str(&format!(" · {} {version}", t.settings_core_updated));
        }
        let info = setting_row(t.settings_core_source, description, actions, p);
        if path.is_empty() {
            return info;
        }
        rune::col().w_full().child(info).child(
            mono_label(&path, p.sizes.text_small, 400., color(p.text_muted))
                .w_full()
                .px(tk::GAP_CARD)
                .pb(tk::GAP_COMPACT)
                .help(path)
                .truncate_fade(),
        )
    }

    fn core_actions(&self) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let local = &s.local;
        if local.host.is_some() && local.session.busy() {
            return self.settings_loading("settings-host-busy", self.local_status());
        }
        let running = matches!(local.session.status(), LocalStatus::Running(_));
        let mut actions = row()
            .max_w_full()
            .flex_wrap()
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(badge(
                p,
                self.local_status(),
                if running {
                    color(p.selection_bg())
                } else {
                    p.control_bg()
                },
                if running {
                    p.selection_text()
                } else {
                    color(p.text_muted)
                },
            ));
        if local.host.is_some() && !s.profiles.is_busy() {
            if running {
                actions = actions.child(button::<Client>(
                    "settings-core-stop",
                    Some(&icons::POWER),
                    t.settings_managed_stop,
                    p.sizes.control_h,
                    ButtonKind::Secondary,
                    p,
                    |s| s.local_command(HostCommand::Stop),
                ));
            } else if local.session.status() == LocalStatus::Unknown {
                actions = actions.child(button(
                    "settings-core-query",
                    Some(&icons::REFRESH),
                    t.proxies_refresh,
                    p.sizes.control_h,
                    ButtonKind::Secondary,
                    p,
                    Client::sync_local,
                ));
            } else if s.can_edit_core()
                && !s.core_settings.changed(&s.preferences)
                && s.core_settings.resolved.is_some()
            {
                if let Some(id) = s.profiles.active_for_host() {
                    actions = actions.child(button::<Client>(
                        "settings-core-start",
                        Some(&icons::PLAY),
                        t.settings_managed_start,
                        p.sizes.control_h,
                        ButtonKind::Primary,
                        p,
                        move |s| {
                            if s.profiles.active_for_host().as_ref() == Some(&id) {
                                s.local_command(HostCommand::Start(id.clone()));
                            }
                        },
                    ));
                } else {
                    actions = actions.child(self.link(NavPage::Profiles));
                }
            }
        }
        actions
    }
}
