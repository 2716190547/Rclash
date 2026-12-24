use super::*;
use rclash_backend::proxy_chain::{ChainEdit, PreparedChain};

impl AppStore {
    pub(crate) fn chain_profile(&self) -> Option<&rclash_core::models::Profile> {
        if !self.session.capabilities.can_manage_profiles || self.managed_backend.is_none() {
            return None;
        }
        self.profile_index.active_profile_or_first()
    }

    pub(crate) fn preview_chain(&self, edit: &ChainEdit) -> Result<PreparedChain, CoreError> {
        self.chain_profile()
            .ok_or_else(|| CoreError::Validation("The managed profile changed".into()))?;
        edit.prepare(
            &OverridePipeline::new(ProfileStore::new(self.paths.clone())),
            &self.profile_index,
            self.preferences.core_engine,
            Some(&self.proxies),
        )
    }

    pub(crate) fn apply_chain(
        &mut self,
        edit: &ChainEdit,
        expected: &Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) -> Result<(), CoreError> {
        let t = I18nStrings::for_locale(self.preferences.effective_locale());
        if let Some(reason) = self.profile_delete_blocker(false, t) {
            return Err(CoreError::Validation(reason.into()));
        }
        let prepared = self.preview_chain(edit)?;
        if prepared.route != *expected {
            return Err(CoreError::Validation(
                "The proxy route changed. Preview it again before applying.".into(),
            ));
        }
        self.reload_profile(Some(prepared.index), cx);
        Ok(())
    }
    pub fn set_profiles_tab(&mut self, tab: ProfilesTab, cx: &mut Context<Self>) {
        if self.profiles_tab != tab {
            self.profiles_tab = tab;
            cx.notify();
        }
    }

    pub fn toggle_diff_preview(&mut self, cx: &mut Context<Self>) {
        self.show_diff_preview = !self.show_diff_preview;
        cx.notify();
    }

    pub fn select_profile(&mut self, id: String, cx: &mut Context<Self>) {
        self.selected_profile_id = Some(id.clone());
        self.open_editor_target(EditorTarget::Profile(id), cx);
    }

    fn save_profile_index(&mut self, index: ProfileIndex, cx: &mut Context<Self>) -> bool {
        if self.importing_profiles || self.activating_profile {
            return false;
        }
        if let Err(err) = ProfileStore::new(self.paths.clone()).save_index(&index) {
            self.last_error = Some(err.to_string());
            cx.notify();
            return false;
        }
        self.profile_index = index;
        true
    }

    pub fn save_subscription_options(
        &mut self,
        id: &str,
        mode: SubscriptionProxyMode,
        ua: &str,
        cx: &mut Context<Self>,
    ) {
        if self.subscription_task.is_some() || self.reload_running {
            return;
        }
        let mut index = self.profile_index.clone();
        let Some(rclash_core::models::ProfileKind::Subscription {
            user_agent,
            proxy_mode,
            ..
        }) = index
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .map(|p| &mut p.kind)
        else {
            return;
        };
        let ua = ua.trim();
        if ua.chars().any(|c| c.is_control()) {
            self.last_error = Some("Invalid User-Agent".into());
            cx.notify();
            return;
        }
        *user_agent = (!ua.is_empty()).then(|| ua.to_owned());
        *proxy_mode = Some(mode);
        if self.save_profile_index(index, cx) {
            self.profile_details = None;
            cx.notify();
        }
    }

    pub fn set_active_profile(&mut self, id: String, cx: &mut Context<Self>) {
        let mut index = self.profile_index.clone();
        if let Err(err) = index.activate(&id) {
            self.last_error = Some(err.to_string());
            cx.notify();
            return;
        }
        let t = I18nStrings::for_locale(self.preferences.effective_locale());
        if let Some(reason) = self.profile_delete_blocker(false, t) {
            self.last_error = Some(reason.into());
            cx.notify();
            return;
        }
        if self.managed_backend.is_some() {
            if self.session.capabilities.can_manage_profiles {
                self.reload_profile(Some(index), cx);
            } else {
                self.last_error = Some(t.profiles_delete_in_use.into());
                cx.notify();
            }
        } else if let Some(profile) = index.active_profile_or_first() {
            let pipeline = OverridePipeline::new(ProfileStore::new(self.paths.clone()));
            if let Err(err) = pipeline.validate_offline(&index, profile, true) {
                self.last_error = Some(err.to_string());
                cx.notify();
            } else if self.save_profile_index(index, cx) {
                self.select_profile(id, cx);
            }
        }
    }

    pub fn profile_delete_blocker(&self, active: bool, i18n: &I18nStrings) -> Option<&'static str> {
        if self.importing_profiles
            || self.activating_profile
            || self.subscription_task.is_some()
            || self.reload_running
            || self.tun_busy
            || self.managed_stopping
            || self.managed_core_status.as_deref() == Some("Starting...")
        {
            return Some(i18n.profiles_delete_busy);
        }
        if active && (self.managed_backend.is_some() || self.managed_core_status.is_some()) {
            return Some(i18n.profiles_delete_in_use);
        }
        None
    }

    pub fn confirm_delete_profile(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let i18n = I18nStrings::for_locale(self.preferences.effective_locale());
        let active = self
            .profile_index
            .active_profile_or_first()
            .is_some_and(|p| p.id == id);
        if self.profile_delete_blocker(active, i18n).is_some() {
            return;
        }
        let Some(profile) = self
            .profile_index
            .profiles
            .iter()
            .find(|p| p.id == id)
            .cloned()
        else {
            return;
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &i18n
                .profiles_delete_confirm
                .replace("{name}", &profile.name),
            Some(i18n.profiles_delete_detail),
            &[
                PromptButton::cancel(i18n.cancel),
                PromptButton::new(i18n.profiles_delete),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |store, cx| {
                    if store.profile_index.profiles.contains(&profile) {
                        store.delete_profile(&profile.id, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub fn delete_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let i18n = I18nStrings::for_locale(self.preferences.effective_locale());
        let active = self
            .profile_index
            .active_profile_or_first()
            .is_some_and(|p| p.id == id);
        if let Some(reason) = self.profile_delete_blocker(active, i18n) {
            self.last_error = Some(reason.into());
            cx.notify();
            return;
        }
        let Ok(_guard) = self.config_lock.clone().try_lock_owned() else {
            self.last_error = Some(i18n.profiles_delete_busy.into());
            cx.notify();
            return;
        };
        let mut index = self.profile_index.clone();
        let Some(removed) = index.remove_profile(id) else {
            return;
        };
        if !self.save_profile_index(index, cx) {
            return;
        }

        if self.selected_profile_id.as_deref() == Some(id) {
            self.selected_profile_id = self.profile_index.active_profile_id.clone();
        }
        if matches!(&self.editing_target,
            Some(EditorTarget::Profile(pid) | EditorTarget::ProfileOverride { profile_id: pid, .. })
                if pid == id
        ) {
            self.editing_target = None;
            self.editing_content.clear();
            self.editing_language = "yaml";
            self.editing_revision = self.editing_revision.wrapping_add(1);
            if let Some(next) = self.selected_profile_id.clone() {
                self.open_editor_target(EditorTarget::Profile(next), cx);
            }
        }
        self.last_diff_preview = None;
        self.last_pipeline_outcome = None;
        self.show_diff_preview = false;
        self.diff_revision = self.diff_revision.wrapping_add(1);

        let files = ProfileStore::new(self.paths.clone());
        self.last_error = files
            .remove_profile_files(&removed, &self.profile_index)
            .err()
            .map(|err| format!("{} {err}", i18n.profiles_delete_cleanup_failed));
        cx.notify();
    }

    pub fn create_local_profile(&mut self, name: String, cx: &mut Context<Self>) {
        if self.importing_profiles || self.activating_profile {
            return;
        }
        let store = ProfileStore::new(self.paths.clone());
        let default_yaml = "mixed-port: 7890\nallow-lan: false\nmode: rule\nlog-level: info\nproxies: []\nproxy-groups: []\nrules:\n  - MATCH,DIRECT\n";
        match store.create_local_profile(&mut self.profile_index, name, default_yaml) {
            Ok(prof) => {
                self.profiles_tab = ProfilesTab::Managed;
                self.selected_profile_id = Some(prof.id.clone());
                self.open_editor_target(EditorTarget::Profile(prof.id), cx);
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
                cx.notify();
            }
        }
    }

    pub fn add_override(
        &mut self,
        global: bool,
        name: String,
        kind: OverrideKind,
        cx: &mut Context<Self>,
    ) {
        if self.importing_profiles || self.activating_profile {
            return;
        }
        let store = ProfileStore::new(self.paths.clone());
        let template = match kind {
            OverrideKind::YamlMerge => "prepend-rules:\n  - DOMAIN-SUFFIX,example.com,DIRECT\n",
            OverrideKind::JsScript => "function main(config, profileName) {\n  console.log('override', profileName);\n  return config;\n}\n",
        };
        let res = if global {
            store
                .add_global_override(&mut self.profile_index, name, kind, template)
                .map(|ov| EditorTarget::GlobalOverride(ov.id))
        } else if let Some(pid) = self.selected_profile_id.clone() {
            store
                .add_profile_override(&mut self.profile_index, &pid, name, kind, template)
                .map(|ov| EditorTarget::ProfileOverride {
                    profile_id: pid,
                    override_id: ov.id,
                })
        } else {
            return;
        };
        match res {
            Ok(target) => self.open_editor_target(target, cx),
            Err(err) => {
                self.last_error = Some(err.to_string());
                cx.notify();
            }
        }
    }

    pub fn toggle_override(&mut self, global: bool, override_id: &str, cx: &mut Context<Self>) {
        let mut index = self.profile_index.clone();
        let overrides = if global {
            &mut index.global_overrides
        } else {
            let Some(profile) = index
                .profiles
                .iter_mut()
                .find(|p| Some(&p.id) == self.selected_profile_id.as_ref())
            else {
                return;
            };
            &mut profile.overrides
        };
        let Some(ov) = overrides.iter_mut().find(|o| o.id == override_id) else {
            return;
        };
        ov.enabled = !ov.enabled;
        if !self.save_profile_index(index, cx) {
            return;
        }
        cx.notify();
        let affects_active = global
            || self.selected_profile_id.as_deref()
                == self.profile_index.active_profile_id.as_deref();
        if affects_active && self.session.capabilities.is_managed && self.managed_backend.is_some()
        {
            self.reload_managed_core_config(cx);
        }
    }

    pub fn confirm_delete_override(
        &self,
        global: bool,
        profile_id: Option<&str>,
        override_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let i18n = I18nStrings::for_locale(self.preferences.effective_locale());
        if self.profile_delete_blocker(false, i18n).is_some() {
            return;
        }
        let overrides = if global {
            &self.profile_index.global_overrides
        } else {
            let Some(profile) = self
                .profile_index
                .profiles
                .iter()
                .find(|p| Some(p.id.as_str()) == profile_id)
            else {
                return;
            };
            &profile.overrides
        };
        let Some(override_item) = overrides.iter().find(|item| item.id == override_id) else {
            return;
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("{} · {}", i18n.profiles_delete, override_item.name),
            None,
            &[
                PromptButton::cancel(i18n.cancel),
                PromptButton::new(i18n.profiles_delete),
            ],
            cx,
        );
        let override_id = override_id.to_owned();
        let profile_id = profile_id.map(str::to_owned);
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |store, cx| {
                    store.delete_override(global, profile_id.as_deref(), &override_id, cx);
                });
            }
        })
        .detach();
    }

    pub fn delete_override(
        &mut self,
        global: bool,
        profile_id: Option<&str>,
        override_id: &str,
        cx: &mut Context<Self>,
    ) {
        let i18n = I18nStrings::for_locale(self.preferences.effective_locale());
        if let Some(reason) = self.profile_delete_blocker(false, i18n) {
            self.last_error = Some(reason.into());
            cx.notify();
            return;
        }
        let Ok(_guard) = self.config_lock.clone().try_lock_owned() else {
            self.last_error = Some(i18n.profiles_delete_busy.into());
            cx.notify();
            return;
        };
        let mut index = self.profile_index.clone();
        let overrides = if global {
            &mut index.global_overrides
        } else {
            let Some(profile) = index
                .profiles
                .iter_mut()
                .find(|p| Some(p.id.as_str()) == profile_id)
            else {
                return;
            };
            &mut profile.overrides
        };
        let Some(position) = overrides.iter().position(|item| item.id == override_id) else {
            return;
        };
        let removed = overrides.remove(position);
        if !self.save_profile_index(index, cx) {
            return;
        }
        if matches!(
            &self.editing_target,
            Some(EditorTarget::GlobalOverride(id)) if global && id == override_id
        ) || matches!(
            &self.editing_target,
            Some(EditorTarget::ProfileOverride { profile_id: id, override_id: oid })
                if !global && Some(id.as_str()) == profile_id && oid == override_id
        ) {
            self.editing_target = None;
            self.editing_content.clear();
            self.editing_language = "yaml";
            self.editing_revision = self.editing_revision.wrapping_add(1);
        }
        if global || profile_id == self.selected_profile_id.as_deref() {
            self.last_diff_preview = None;
            self.last_pipeline_outcome = None;
            self.show_diff_preview = false;
            self.diff_revision = self.diff_revision.wrapping_add(1);
        }
        let store = ProfileStore::new(self.paths.clone());
        self.last_error = store
            .remove_override_file(&removed, &self.profile_index)
            .err()
            .map(|err| format!("{} {err}", i18n.profiles_delete_cleanup_failed));
        let affects_active =
            global || profile_id == self.profile_index.active_profile_id.as_deref();
        drop(_guard);
        if removed.enabled
            && affects_active
            && self.session.capabilities.is_managed
            && self.managed_backend.is_some()
        {
            self.reload_managed_core_config(cx);
        }
        cx.notify();
    }

    pub fn open_editor_target(&mut self, target: EditorTarget, cx: &mut Context<Self>) {
        let store = ProfileStore::new(self.paths.clone());
        let loaded = match &target {
            EditorTarget::Profile(pid) => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .and_then(|p| store.read_profile_yaml(p).ok())
                .map(|text| ("yaml", text)),
            EditorTarget::GlobalOverride(oid) => self
                .profile_index
                .global_overrides
                .iter()
                .find(|o| &o.id == oid)
                .and_then(|o| {
                    let lang = match o.kind {
                        OverrideKind::YamlMerge => "yaml",
                        OverrideKind::JsScript => "javascript",
                    };
                    store.read_override_source(o).ok().map(|t| (lang, t))
                }),
            EditorTarget::ProfileOverride {
                profile_id,
                override_id,
            } => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == profile_id)
                .and_then(|p| p.overrides.iter().find(|o| &o.id == override_id))
                .and_then(|o| {
                    let lang = match o.kind {
                        OverrideKind::YamlMerge => "yaml",
                        OverrideKind::JsScript => "javascript",
                    };
                    store.read_override_source(o).ok().map(|t| (lang, t))
                }),
        };

        if let Some((lang, text)) = loaded {
            self.profile_section = target.section();
            self.editing_target = Some(target);
            self.editing_language = lang;
            self.editing_content = text;
            self.editing_revision = self.editing_revision.wrapping_add(1);
            cx.notify();
        }
    }

    pub fn save_editing_content(&mut self, new_content: String, cx: &mut Context<Self>) {
        if self.importing_profiles || self.activating_profile {
            return;
        }
        let Some(target) = self.editing_target.clone() else {
            return;
        };
        let store = ProfileStore::new(self.paths.clone());
        let res = match &target {
            EditorTarget::Profile(pid) => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .ok_or_else(|| CoreError::NotFound(pid.clone()))
                .and_then(|p| store.write_profile_yaml(p, &new_content)),
            EditorTarget::GlobalOverride(oid) => self
                .profile_index
                .global_overrides
                .iter()
                .find(|o| &o.id == oid)
                .ok_or_else(|| CoreError::NotFound(oid.clone()))
                .and_then(|o| store.write_override_source(o, &new_content)),
            EditorTarget::ProfileOverride {
                profile_id,
                override_id,
            } => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == profile_id)
                .and_then(|p| p.overrides.iter().find(|o| &o.id == override_id))
                .ok_or_else(|| CoreError::NotFound(override_id.clone()))
                .and_then(|o| store.write_override_source(o, &new_content)),
        };
        if let Err(err) = res {
            self.last_error = Some(err.to_string());
        } else {
            self.editing_content = new_content;
            self.editing_revision = self.editing_revision.wrapping_add(1);
            let affects_active = match &target {
                EditorTarget::GlobalOverride(_) => true,
                EditorTarget::Profile(pid)
                | EditorTarget::ProfileOverride {
                    profile_id: pid, ..
                } => self.profile_index.active_profile_id.as_deref() == Some(pid.as_str()),
            };
            if affects_active
                && self.session.capabilities.is_managed
                && self.managed_backend.is_some()
            {
                self.reload_managed_core_config(cx);
            }
        }
        cx.notify();
    }

    pub fn run_override_pipeline(&mut self, cx: &mut Context<Self>) {
        if self.managed_core_status.as_deref() == Some("Starting...") || self.managed_stopping {
            return;
        }
        let Some(prof) = self
            .selected_profile_id
            .as_deref()
            .and_then(|id| self.profile_index.profiles.iter().find(|p| p.id == id))
            .or_else(|| {
                self.profile_index
                    .active_profile_id
                    .as_deref()
                    .and_then(|id| self.profile_index.profiles.iter().find(|p| p.id == id))
            })
            .cloned()
        else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };

        let store = ProfileStore::new(self.paths.clone());
        let index = self.profile_index.clone();
        let resolved_bin = self.resolved_core_binary().map(|r| r.path);
        let paths = self.paths.clone();
        let injection =
            if self.session.capabilities.is_managed || self.session.active_endpoint.is_none() {
                RuntimeInjection::managed(&self.preferences, self.tun_enabled)
            } else {
                RuntimeInjection {
                    engine: self.preferences.core_engine,
                    mixed_port: self.proxy_port(),
                    allow_lan: self.core_config.allow_lan,
                    ipv6: self.core_config.ipv6,
                    log_level: self.core_config.log_level,
                    ..Default::default()
                }
            }
            .with_controller(
                self.managed_backend
                    .as_ref()
                    .filter(|m| !m.is_service_elevated())
                    .and_then(|m| m.endpoint()),
            );

        let epoch = (self.session.epoch, self.window_epoch);
        let config_lock = self.config_lock.clone();
        let task = bridge.spawn(async move {
            let guard = config_lock.lock().await;
            let geodb = GeoDbManager::new(paths);
            let _ = geodb.initialize_from_bundled(None);
            let outcome = prepare_runtime(
                &OverridePipeline::new(store),
                &index,
                &prof,
                &injection,
                resolved_bin.as_deref(),
            )
            .await;
            drop(guard);
            let mut outcome = outcome;
            let base = std::mem::take(&mut outcome.base_yaml);
            let diff = if let Some(rt) = outcome.runtime_yaml.take() {
                compute_yaml_diff_async(base, rt).await.ok()
            } else {
                None
            };
            (prof, outcome, diff)
        });

        cx.spawn(async move |this, cx| {
            if let Ok((profile, outcome, diff)) = task.await {
                let _ = this.update(cx, |store, cx| {
                    if !store.window_open
                        || epoch != (store.session.epoch, store.window_epoch)
                        || !store.profile_index.profiles.contains(&profile)
                    {
                        return;
                    }
                    store.last_pipeline_outcome = Some(outcome);
                    store.last_diff_preview = diff;
                    store.diff_revision = store.diff_revision.wrapping_add(1);
                    store.show_diff_preview = true;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn open_managed_profiles(&mut self, cx: &mut Context<Self>) {
        self.profiles_tab = ProfilesTab::Managed;
        self.set_nav_page(NavPage::Profiles, cx);
    }

    pub fn can_import_profiles(&self) -> bool {
        !self.importing_profiles
            && !self.activating_profile
            && self.subscription_task.is_none()
            && !self.geodb_busy
    }

    pub fn choose_import_directory(&mut self, cx: &mut Context<Self>) {
        if !self.can_import_profiles() {
            return;
        }
        let i18n = I18nStrings::for_locale(self.preferences.effective_locale());
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(i18n.profiles_import.into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = selection.await else { return };
            let _ = this.update(cx, |store, cx| match result {
                Ok(Some(mut paths)) => {
                    if let Some(path) = paths.pop() {
                        store.import_profiles(path, cx);
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    store.last_error = Some(error.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn import_profiles(&mut self, dir: std::path::PathBuf, cx: &mut Context<Self>) {
        if !self.can_import_profiles() {
            return;
        }
        self.importing_profiles = true;
        self.last_import_report = None;
        self.last_error = None;
        self.open_managed_profiles(cx);
        cx.notify();

        let paths = self.paths.clone();
        let task =
            cx.background_spawn(
                async move { rclash_backend::importer::import_profiles(&dir, &paths) },
            );
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |store, cx| {
                store.importing_profiles = false;
                match result {
                    Ok((report, index)) => {
                        if !report.imported_profiles.is_empty() {
                            let initial = store.profile_index.profiles.is_empty();
                            store.profile_index = index;
                            if initial {
                                report
                                    .imported_settings
                                    .apply_to(&mut store.preferences, false);
                                store.save_preferences();
                                if let Some(id) = report.active_profile_id.clone() {
                                    store.select_profile(id, cx);
                                }
                            }
                            store.refresh_geodb_statuses();
                        }
                        store.last_import_report = Some(report);
                    }
                    Err(err) => store.last_error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_editing_in_external_editor(&self) {
        let store = ProfileStore::new(self.paths.clone());
        let path = match &self.editing_target {
            Some(EditorTarget::Profile(pid)) => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .map(|p| store.profile_file_path(p)),
            Some(EditorTarget::GlobalOverride(oid)) => self
                .profile_index
                .global_overrides
                .iter()
                .find(|o| &o.id == oid)
                .map(|o| store.override_file_path(o)),
            Some(EditorTarget::ProfileOverride {
                profile_id,
                override_id,
            }) => self
                .profile_index
                .profiles
                .iter()
                .find(|p| &p.id == profile_id)
                .and_then(|p| p.overrides.iter().find(|o| &o.id == override_id))
                .map(|o| store.override_file_path(o)),
            None => None,
        };
        let Some(path) = path else {
            return;
        };
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&path).spawn();
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _ = std::process::Command::new("cmd")
                .args(["/C", "start", ""])
                .arg(&path)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
    }
}
