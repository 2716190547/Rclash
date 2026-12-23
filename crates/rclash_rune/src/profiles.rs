//! The local library belongs to the host. Controller changes never cancel an import
//! or send a local profile to an external endpoint.
use super::{
    shell::{color, tk, Page},
    Client,
};
use rclash_backend::profile_sync::schedule::{self, ScheduleChange};
use rclash_backend::proxy_chain::{self, ChainEdit, PreparedChain};
use rclash_backend::{
    profile_sync::{
        remove_subscription_secret, SubscriptionRequest, SubscriptionSecrets, SubscriptionTask,
    },
    ClashVergeImporter, ImportReport, OverridePipeline, ProfileStore,
};
use rclash_core::{
    config::{AppPaths, ProfileIndex, SubscriptionProxyMode},
    models::{OverrideKind, Profile},
    CoreError,
};
use rclash_state::managed::{HostCommand, LocalStatus};
use rune::{col, row, text, text_input, El, TextEdit, TextStyle};
use std::sync::Arc;
use tokio::task::JoinSet;

const SCRIPTS_SUPPORTED: bool = cfg!(any(
    target_os = "macos",
    target_os = "windows",
    target_os = "linux"
));

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Local,
    Subscription,
}

pub(super) struct Library {
    store: ProfileStore,
    pub(super) index: ProfileIndex,
    secrets: Arc<dyn SubscriptionSecrets>,
    tasks: JoinSet<()>,
    locked: bool,
    busy: bool,
    pub(super) error: Option<String>,
    confirm: Option<String>,
    form: Option<Form>,
    name: TextEdit,
    url: TextEdit,
    yaml: TextEdit,
    pub(super) chain: Option<ChainDraft>,
    pub(super) import_report: Option<ImportReport>,
    pub(super) editing: Option<EditTarget>,
}

#[derive(Clone)]
pub(super) enum EditTarget {
    Profile(String),
    Override(Option<String>, String),
}

pub(super) struct ChainDraft {
    pub(super) landing: String,
    pub(super) candidates: Vec<String>,
    pub(super) input: TextEdit,
    profile_id: String,
    epoch: u64,
    pub(super) preview: Option<(ChainEdit, Option<Vec<String>>)>,
}

impl Library {
    pub(super) fn is_busy(&self) -> bool {
        self.busy
    }
    pub(super) fn open(paths: AppPaths, secrets: Arc<dyn SubscriptionSecrets>) -> Self {
        let store = ProfileStore::new(paths);
        let result = rclash_backend::profile_sync::open_library(&store);
        Self {
            locked: result.is_err(),
            error: result.as_ref().err().map(ToString::to_string),
            index: result.unwrap_or_default(),
            store,
            secrets,
            tasks: JoinSet::new(),
            busy: false,
            confirm: None,
            form: None,
            name: TextEdit::default(),
            url: TextEdit::default().secure(),
            yaml: TextEdit::default(),
            chain: None,
            import_report: None,
            editing: None,
        }
    }

    pub(super) fn paths(&self) -> rclash_core::config::AppPaths {
        self.store.paths().clone()
    }

    pub(super) fn active_for_host(&self) -> Option<String> {
        if self.busy || self.locked {
            return None;
        }
        let active = self.index.active_profile_or_first()?;
        if !SCRIPTS_SUPPORTED
            && self
                .index
                .global_overrides
                .iter()
                .chain(&active.overrides)
                .any(|o| o.enabled && o.kind == OverrideKind::JsScript)
        {
            return None;
        }
        Some(active.id.clone())
    }

    pub(super) fn restore_index(&mut self, index: ProfileIndex) -> Result<(), CoreError> {
        self.store.save_index(&index)?;
        self.index = index;
        Ok(())
    }

    fn close_form(&mut self) {
        self.form = None;
        self.name = TextEdit::default();
        self.url = TextEdit::default().secure();
        self.yaml = TextEdit::default();
    }

    fn close_editor(&mut self) {
        self.editing = None;
        self.yaml = TextEdit::default();
    }
}

enum Change {
    Chain(Box<PreparedChain>),
    Schedule(String, ScheduleChange),
    Import(String, String),
    Download(SubscriptionRequest),
    Activate(String),
    Delete(String),
    DisableScript(Option<String>, String),
}

impl Change {
    async fn apply(
        self,
        store: &ProfileStore,
        index: &mut ProfileIndex,
        secrets: Arc<dyn SubscriptionSecrets>,
        host: Option<Arc<dyn rclash_state::managed::ManagedHost>>,
    ) -> Result<(), CoreError> {
        match self {
            Self::Schedule(id, change) => change.save(store, index, &id)?,
            Self::Import(name, yaml) => {
                store.import_yaml(index, &name, &yaml)?;
            }
            Self::Download(request) => {
                let download = request.download(Some(secrets)).await?;
                if let Some(host) = host {
                    let candidate = download.candidate(store, index)?;
                    let id = candidate.id.clone();
                    if candidate.changed
                        && index
                            .active_profile_or_first()
                            .is_some_and(|profile| profile.id == id)
                    {
                        if !matches!(
                            host.status().await?,
                            rclash_state::managed::LocalStatus::Running(_)
                        ) {
                            return Err(CoreError::Validation(
                                "Host changed during refresh".into(),
                            ));
                        }
                        let profile = candidate.index.active_profile_or_first().unwrap();
                        if profile.proxy_chains.is_empty() {
                            host.apply_candidate(id.clone(), candidate.yaml.clone())
                                .await?;
                        } else {
                            let yaml = OverridePipeline::new(store.clone()).prepare_static_chain(
                                &candidate.index,
                                profile,
                                &candidate.yaml,
                            )?;
                            host.apply_chain_config(id.clone(), yaml).await?;
                        }
                        if let Err(error) = candidate.publish(store, index) {
                            host.apply(id).await?;
                            return Err(error);
                        }
                    } else {
                        candidate.publish(store, index)?;
                    }
                } else {
                    download.publish(store, index)?;
                }
            }
            Self::Chain(prepared) => {
                if store.try_load_index()? != *index {
                    return Err(CoreError::Validation("Profile library changed".into()));
                }
                let profile = prepared
                    .index
                    .active_profile_or_first()
                    .ok_or_else(|| CoreError::NotFound("Active profile".into()))?;
                if let Some(host) = host.as_ref() {
                    if !matches!(
                        host.status().await?,
                        rclash_state::managed::LocalStatus::Running(_)
                    ) {
                        return Err(CoreError::Validation(
                            "Host changed during proxy chain edit".into(),
                        ));
                    }
                    host.apply_chain_config(profile.id.clone(), prepared.yaml()?)
                        .await?;
                }
                let saved = store.try_load_index().and_then(|current| {
                    if current != *index {
                        return Err(CoreError::Validation("Profile library changed".into()));
                    }
                    store.save_index(&prepared.index)
                });
                if let Err(error) = saved {
                    if let Some(host) = host {
                        host.apply(profile.id.clone()).await?;
                    }
                    return Err(error);
                }
                *index = prepared.index;
            }
            Self::Activate(id) => {
                let mut next = index.clone();
                next.activate(&id)?;
                let profile = next
                    .active_profile_or_first()
                    .ok_or(CoreError::NotFound(id))?;
                OverridePipeline::new(store.clone()).validate_offline(
                    &next,
                    profile,
                    SCRIPTS_SUPPORTED,
                )?;
                store.save_index(&next)?;
                *index = next;
            }
            Self::Delete(id) => {
                let mut next = index.clone();
                let was_active = next.active_profile_or_first().is_some_and(|p| p.id == id);
                let removed = next.remove_profile(&id).ok_or(CoreError::NotFound(id))?;
                if was_active {
                    if let Some(profile) = next.active_profile_or_first() {
                        OverridePipeline::new(store.clone()).validate_offline(
                            &next,
                            profile,
                            SCRIPTS_SUPPORTED,
                        )?;
                    }
                }
                store.save_index(&next)?;
                *index = next;
                let secret = remove_subscription_secret(secrets.as_ref(), &removed, index);
                store.remove_profile_files(&removed, index)?;
                secret?;
            }
            Self::DisableScript(profile_id, id) => {
                let mut next = index.clone();
                let overrides = match profile_id {
                    Some(pid) => {
                        &mut next
                            .profiles
                            .iter_mut()
                            .find(|p| p.id == pid)
                            .ok_or(CoreError::NotFound(pid))?
                            .overrides
                    }
                    None => &mut next.global_overrides,
                };
                let ov = overrides
                    .iter_mut()
                    .find(|o| o.id == id && o.kind == OverrideKind::JsScript)
                    .ok_or(CoreError::NotFound(id))?;
                ov.enabled = false;
                store.save_index(&next)?;
                *index = next;
            }
        }
        Ok(())
    }
}

impl Client {
    pub(super) fn import_clash_verge(&mut self) {
        if self.profiles.busy || self.profiles.locked || !self.local.can_edit() {
            return;
        }
        let Some(source) = ClashVergeImporter::detect_source_dir() else {
            self.error = Some("Clash Verge profiles.yaml was not found".into());
            return;
        };
        self.profiles.busy = true;
        self.profiles.error = None;
        let store = self.profiles.store.clone();
        let app = self.app.clone();
        self.profiles.tasks.spawn_on(
            async move {
                let target = store.paths().clone();
                let result = tokio::task::spawn_blocking(move || {
                    ClashVergeImporter::import_from_dir(&source, &target)
                })
                .await
                .map_err(|error| CoreError::Transport(error.to_string()))
                .and_then(|result| result);
                app.update(move |s, _| {
                    s.profiles.busy = false;
                    match result {
                        Ok(report) => {
                            s.profiles.import_report = Some(report);
                            match rclash_backend::profile_sync::open_library(&s.profiles.store) {
                                Ok(index) => s.profiles.index = index,
                                Err(error) => s.profiles.error = Some(error.to_string()),
                            }
                            s.sync_local();
                        }
                        Err(error) => s.profiles.error = Some(error.to_string()),
                    }
                });
            },
            &self.runtime,
        );
    }

    pub(super) fn begin_profile_edit(&mut self, id: String) {
        let Some(profile) = self.profiles.index.profiles.iter().find(|p| p.id == id) else {
            return;
        };
        match self.profiles.store.read_profile_yaml(profile) {
            Ok(content) => {
                self.profiles.yaml = TextEdit::new(&content);
                self.profiles.editing = Some(EditTarget::Profile(id));
                self.profiles.form = None;
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    pub(super) fn begin_override_edit(&mut self, profile_id: Option<String>, id: String) {
        let override_item = profile_id
            .as_deref()
            .and_then(|pid| self.profiles.index.profiles.iter().find(|p| p.id == pid))
            .and_then(|p| p.overrides.iter().find(|o| o.id == id))
            .or_else(|| {
                self.profiles
                    .index
                    .global_overrides
                    .iter()
                    .find(|o| o.id == id)
            });
        let Some(override_item) = override_item else {
            return;
        };
        match self.profiles.store.read_override_source(override_item) {
            Ok(content) => {
                self.profiles.yaml = TextEdit::new(&content);
                self.profiles.editing = Some(EditTarget::Override(profile_id, id));
                self.profiles.form = None;
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    pub(super) fn save_profile_edit(&mut self) {
        let Some(target) = self.profiles.editing.clone() else {
            return;
        };
        let content = self.profiles.yaml.text.clone();
        let result = match target {
            EditTarget::Profile(id) => self
                .profiles
                .index
                .profiles
                .iter()
                .find(|p| p.id == id)
                .ok_or_else(|| CoreError::NotFound(id.clone()))
                .and_then(|p| self.profiles.store.write_profile_yaml(p, &content)),
            EditTarget::Override(profile_id, id) => profile_id
                .as_deref()
                .and_then(|pid| self.profiles.index.profiles.iter().find(|p| p.id == pid))
                .and_then(|p| p.overrides.iter().find(|o| o.id == id))
                .or_else(|| {
                    self.profiles
                        .index
                        .global_overrides
                        .iter()
                        .find(|o| o.id == id)
                })
                .ok_or_else(|| CoreError::NotFound(id))
                .and_then(|o| self.profiles.store.write_override_source(o, &content)),
        };
        match result {
            Ok(()) => {
                self.profiles.close_editor();
                self.sync_local();
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    pub(super) fn chain_profile(&self) -> Option<&Profile> {
        if !self.session.capabilities.can_manage_profiles
            || self.local.host.is_none()
            || self.profiles.locked
        {
            return None;
        }
        self.profiles.index.active_profile_or_first()
    }

    pub(super) fn open_chain(&mut self, landing: String) {
        let Some(profile) = self.chain_profile() else {
            return;
        };
        let candidates = match proxy_chain::upstream_candidates(
            &OverridePipeline::new(self.profiles.store.clone()),
            &self.profiles.index,
            &landing,
        ) {
            Ok(names) => names,
            Err(err) => {
                self.error = Some(err.to_string());
                return;
            }
        };
        self.profiles.chain = Some(ChainDraft {
            candidates,
            input: TextEdit::new(
                profile
                    .proxy_chains
                    .get(&landing)
                    .map_or("", String::as_str),
            ),
            profile_id: profile.id.clone(),
            landing,
            epoch: self.session.epoch,
            preview: None,
        });
    }

    fn chain_preview(&self, edit: &ChainEdit) -> Result<PreparedChain, CoreError> {
        self.chain_profile()
            .ok_or_else(|| CoreError::Validation("The managed profile changed".into()))?;
        edit.prepare(
            &OverridePipeline::new(self.profiles.store.clone()),
            &self.profiles.index,
            self.preferences.core_engine,
            self.snapshot.as_ref(),
        )
    }

    pub(super) fn preview_chain(&mut self, remove: bool) {
        let Some(draft) = &self.profiles.chain else {
            return;
        };
        if draft.epoch != self.session.epoch || self.profiles.busy {
            return;
        }
        let edit = ChainEdit {
            profile_id: draft.profile_id.clone(),
            landing: draft.landing.clone(),
            upstream: (!remove).then(|| draft.input.text.clone()),
        };
        match self.chain_preview(&edit) {
            Ok(prepared) => {
                self.profiles.chain.as_mut().unwrap().preview = Some((edit, prepared.route));
                self.error = None;
            }
            Err(err) => {
                self.profiles.chain.as_mut().unwrap().preview = None;
                self.error = Some(err.to_string());
            }
        }
    }

    pub(super) fn apply_chain(&mut self) {
        let Some(draft) = &self.profiles.chain else {
            return;
        };
        let Some((edit, expected)) = draft.preview.clone() else {
            return;
        };
        if draft.epoch != self.session.epoch || self.profiles.busy || !self.local.can_activate() {
            return;
        }
        match self.chain_preview(&edit) {
            Ok(prepared) if prepared.route == expected => {
                self.change_profiles(Change::Chain(Box::new(prepared)))
            }
            Ok(_) => {
                self.error =
                    Some("The proxy route changed. Preview it again before applying.".into())
            }
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    pub(super) fn start_subscription_updates(&mut self) {
        let app = self.app.clone();
        self.profiles.tasks.spawn_on(
            async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    app.update_if(|client, _| {
                        let library = &client.profiles;
                        if library.locked
                            || library.busy
                            || library.form.is_some()
                            || !client.local.can_activate()
                        {
                            return false;
                        }
                        if let Some(id) = schedule::due(&library.index, schedule::now(), None) {
                            if let Some(request) = SubscriptionRequest::refresh(
                                &library.index,
                                id,
                                &client.preferences,
                            ) {
                                client.begin_change(Change::Download(request), true);
                                return true;
                            }
                        }
                        client.foreground
                            && client.page == rclash_core::navigation::NavPage::Profiles
                    });
                }
            },
            &self.runtime,
        );
    }

    fn change_profiles(&mut self, change: Change) {
        self.begin_change(change, false);
    }

    fn begin_change(&mut self, change: Change, background: bool) {
        let change = match change {
            Change::Download(request) => Change::Download(
                request.with_proxy(
                    self.session
                        .local_proxy_addr(&self.config, self.preferences.managed_mixed_port),
                ),
            ),
            other => other,
        };
        let library = &mut self.profiles;
        let activating = match &change {
            Change::Activate(id) => Some(id.clone()),
            _ => None,
        };
        let refreshing = match &change {
            Change::Download(request) => match &request.task {
                SubscriptionTask::Refresh(id) => Some(id.clone()),
                _ => None,
            },
            _ => None,
        };
        let chaining = matches!(&change, Change::Chain(..));
        let allowed = self.local.can_edit()
            || ((activating.is_some()
                || refreshing.is_some()
                || chaining
                || matches!(&change, Change::Schedule(..)))
                && self.local.can_activate());
        let host = if (refreshing.is_some() || chaining) && !self.local.can_edit() {
            self.local.host.clone()
        } else {
            None
        };
        if library.locked || library.busy || !allowed {
            return;
        }
        if chaining || activating.is_some() || (refreshing.is_some() && host.is_some()) {
            self.session.chain_delays.invalidate();
        }
        let creating = matches!(&change, Change::Import(..))
            || matches!(&change, Change::Download(request) if matches!(request.task, SubscriptionTask::Add(_)));
        library.busy = true;
        library.confirm = None;
        library.error = None;
        let previous_index = library.index.clone();
        let mut index = previous_index.clone();
        let store = library.store.clone();
        let secrets = library.secrets.clone();
        let app = self.app.clone();
        while library.tasks.try_join_next().is_some() {}
        library.tasks.spawn_on(
            async move {
                let result = change.apply(&store, &mut index, secrets, host).await;
                if let (Err(_), Some(id)) = (&result, &refreshing) {
                    let _ = ScheduleChange::Failed(schedule::now()).save(&store, &mut index, id);
                }
                app.update(move |s, _| {
                    let library = &mut s.profiles;
                    library.busy = false;
                    // Deletion may commit the index and then fail to clean up files.
                    library.index = index;
                    match result {
                        Ok(()) => {
                            if creating {
                                library.close_form();
                            }
                            if chaining {
                                library.chain = None;
                                s.error = None;
                                s.refresh_snapshot();
                            }
                            if let Some(id) = &activating {
                                let host_running = s.local.host.is_some()
                                    && matches!(
                                        s.local.session.status(),
                                        LocalStatus::Running(_)
                                    );
                                if host_running {
                                    if s.try_local_command(HostCommand::Apply(id.clone())) {
                                        s.profile_rollback = Some(previous_index);
                                    } else {
                                        let reason =
                                            "Local host changed before the profile could be applied"
                                                .to_owned();
                                        match s.profiles.restore_index(previous_index) {
                                            Ok(()) => s.error = Some(reason),
                                            Err(restore) => {
                                                let message = format!(
                                                    "{reason}; could not restore the previous profile selection: {}",
                                                    rclash_core::buffers::redact_secrets(
                                                        &restore.to_string()
                                                    )
                                                );
                                                s.profiles.error = Some(message.clone());
                                                s.error = Some(message);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Err(err) if chaining => s.error = Some(err.to_string()),
                        Err(err) if !background => library.error = Some(err.to_string()),
                        Err(_) => (),
                    }
                });
            },
            &self.runtime,
        );
    }
}

impl Page<'_> {
    pub(super) fn local_profiles(&self) -> El {
        let t = self.strings;
        let lib = &self.client.profiles;
        let mut body = col()
            .w_full()
            .gap(tk::GAP_COMPACT)
            .child(self.section(t.profiles_tab_managed))
            .child(
                text(t.profiles_local_only)
                    .w_full()
                    .font(TextStyle::new(tk::TEXT_BODY, 400.))
                    .color(color(self.palette.text_muted)),
            );
        if let Some(error) = &lib.error {
            body = body.child(
                text(error.clone())
                    .w_full()
                    .color(color(self.colors.health_error)),
            );
        }
        if let Some(report) = &lib.import_report {
            body = body.child(
                text(format!(
                    "{}: {} profiles, {} overrides, {} GeoDB",
                    t.profiles_import_report,
                    report.imported_profiles.len(),
                    report.imported_overrides.len(),
                    report.imported_geodb.len()
                ))
                .w_full()
                .color(color(self.palette.text_muted)),
            );
        }
        if lib.locked {
            return body;
        }
        let can_edit = self.client.local.can_edit();
        let can_activate = self.client.local.can_activate();
        if !can_edit && !can_activate {
            return body
                .child(self.line(t.home_local_core, self.local_status()))
                .child(self.link(rclash_core::navigation::NavPage::Home));
        }
        if !can_edit {
            body = body.child(self.line(t.home_local_core, self.local_status()));
        } else if lib.busy {
            body = body.child(
                text(if lib.form.is_some() {
                    t.profiles_importing
                } else {
                    t.proxies_refreshing
                })
                .color(color(self.palette.text_muted)),
            );
        } else if lib.editing.is_some() {
            body = body.child(self.editor_form());
        } else if let Some(form) = lib.form {
            body = body.child(self.import_form(form));
        } else {
            for (mode, label) in [
                (Form::Local, t.profiles_new_local),
                (Form::Subscription, t.profiles_sub_add),
            ] {
                body = body.child(self.action(format!("new-{label}"), label, false, move |s| {
                    s.profiles.form = Some(mode);
                    s.profiles.confirm = None;
                    s.profiles.error = None;
                }));
            }
            if ClashVergeImporter::detect_source_dir().is_some() {
                let label = t.profiles_import_from.replace("{}", "Clash Verge");
                body = body.child(self.action("import-clash-verge".into(), label, false, |s| {
                    s.import_clash_verge()
                }));
            }
        }
        let index = &lib.index;
        let editing = lib.busy || lib.form.is_some() || lib.editing.is_some();
        if can_edit && !editing {
            body = self.script_controls(body, None, &index.global_overrides);
        }
        for profile in &index.profiles {
            let id = &profile.id;
            let active = index.active_profile_or_first().is_some_and(|p| p.id == *id);
            body = body.child(self.line(
                if active { t.profiles_active_badge } else { "" },
                profile.name.clone(),
            ));
            if !editing && can_edit {
                let target = id.clone();
                let diff_target = id.clone();
                body = body.child(
                    row()
                        .gap(tk::GAP_INLINE)
                        .child(
                            self.action(format!("edit-yaml-{id}"), "YAML", false, move |s| {
                                s.begin_profile_edit(target.clone())
                            }),
                        )
                        .child(self.action(
                            format!("diff-{id}"),
                            t.profiles_preview_diff,
                            false,
                            move |s| {
                                let _ = &diff_target;
                                s.preview_diff();
                            },
                        )),
                );
            }
            if !editing && can_activate {
                if let Some(labels) =
                    schedule::labels(profile, self.client.preferences.effective_locale())
                {
                    let toggle = id.clone();
                    let cycle = id.clone();
                    let target = id.clone();
                    body = body.child(self.line(labels.toggle, labels.details)).child(
                        row()
                            .gap(tk::GAP_COMPACT)
                            .child(self.action(
                                format!("toggle-{id}"),
                                labels.toggle,
                                false,
                                move |client| {
                                    client.change_profiles(Change::Schedule(
                                        toggle.clone(),
                                        ScheduleChange::Toggle,
                                    ))
                                },
                            ))
                            .child(self.action(
                                format!("cycle-{id}"),
                                labels.cycle,
                                false,
                                move |client| {
                                    client.change_profiles(Change::Schedule(
                                        cycle.clone(),
                                        ScheduleChange::Cycle,
                                    ))
                                },
                            ))
                            .child(self.action(
                                format!("refresh-{id}"),
                                t.profiles_sub_refresh,
                                false,
                                move |client| {
                                    if let Some(request) = SubscriptionRequest::refresh(
                                        &client.profiles.index,
                                        target.clone(),
                                        &client.preferences,
                                    ) {
                                        client.change_profiles(Change::Download(request));
                                    }
                                },
                            )),
                    );
                }
            }
            if !can_edit {
                if !active && can_activate && !lib.busy {
                    let target = id.clone();
                    body = body.child(self.action(
                        format!("activate-{id}"),
                        t.profiles_activate,
                        false,
                        move |s| s.change_profiles(Change::Activate(target.clone())),
                    ));
                }
                continue;
            }
            if editing {
                continue;
            }
            body = self.script_controls(body, Some(id), &profile.overrides);
            if lib.confirm.as_ref() == Some(id) {
                let target = id.clone();
                body = body
                    .child(
                        text(t.profiles_delete_confirm.replace("{name}", &profile.name))
                            .w_full()
                            .color(color(self.palette.text_primary)),
                    )
                    .child(
                        text(t.profiles_delete_detail)
                            .w_full()
                            .color(color(self.palette.text_muted)),
                    )
                    .child(
                        row()
                            .gap(tk::GAP_COMPACT)
                            .child(self.action(format!("cancel-{id}"), t.cancel, false, |s| {
                                s.profiles.confirm = None
                            }))
                            .child(self.action(
                                format!("confirm-{id}"),
                                t.profiles_delete,
                                true,
                                move |s| s.change_profiles(Change::Delete(target.clone())),
                            )),
                    );
                continue;
            }
            let mut actions = row().gap(tk::GAP_INLINE);
            if !active {
                let target = id.clone();
                actions = actions.child(self.action(
                    format!("activate-{id}"),
                    t.profiles_activate,
                    false,
                    move |s| s.change_profiles(Change::Activate(target.clone())),
                ));
            }
            let target = id.clone();
            body = body.child(actions.child(self.action(
                format!("delete-{id}"),
                t.profiles_delete,
                false,
                move |s| {
                    s.profiles.confirm = Some(target.clone());
                },
            )));
        }
        body
    }

    fn script_controls(
        &self,
        mut body: El,
        profile: Option<&String>,
        overrides: &[rclash_core::models::Override],
    ) -> El {
        for ov in overrides
            .iter()
            .filter(|o| o.enabled && o.kind == OverrideKind::JsScript)
        {
            let scope = profile.cloned();
            let id = ov.id.clone();
            body = body
                .child(self.line("JavaScript", ov.name.clone()))
                .child(self.action(
                    format!("disable-{scope:?}-{id}"),
                    self.strings.profiles_disable_script,
                    false,
                    {
                        let disable_scope = scope.clone();
                        let disable_id = id.clone();
                        move |s| {
                            s.change_profiles(Change::DisableScript(
                                disable_scope.clone(),
                                disable_id.clone(),
                            ))
                        }
                    },
                ))
                .child(
                    self.action(format!("edit-js-{scope:?}-{id}"), "JS", false, move |s| {
                        s.begin_override_edit(scope.clone(), id.clone())
                    }),
                );
        }
        body
    }

    fn editor_form(&self) -> El {
        let p = self.palette;
        col()
            .w_full()
            .gap(tk::GAP_COMPACT)
            .child(
                text_input(
                    &self.client.profiles.yaml,
                    TextStyle::new(tk::TEXT_BODY, 400.).mono(),
                )
                .key("profile-editor")
                .w_full()
                .h(tk::TABLE_ROW_H * 7.)
                .label("YAML / JavaScript")
                .placeholder("YAML / JavaScript", color(p.text_muted))
                .return_inserts_newline(true)
                .color(color(p.text_primary))
                .fill(color(p.surface))
                .radius(tk::RADIUS)
                .padding(tk::GAP_COMPACT)
                .border(1., color(p.border))
                .focus_border(color(p.accent))
                .on_edit(|s: &mut Client| &mut s.profiles.yaml),
            )
            .child(
                row()
                    .gap(tk::GAP_COMPACT)
                    .child(self.action(
                        "save-profile-editor".into(),
                        self.strings.profiles_save,
                        true,
                        |s| s.save_profile_edit(),
                    ))
                    .child(self.action(
                        "cancel-profile-editor".into(),
                        self.strings.cancel,
                        false,
                        |s| s.profiles.close_editor(),
                    )),
            )
    }

    fn import_form(&self, mode: Form) -> El {
        let t = self.strings;
        let lib = &self.client.profiles;
        let p = self.palette;
        let mut form = col().w_full().gap(tk::GAP_COMPACT).child(
            row().w_full().child(
                self.input(&lib.name, "profile-name", t.profiles_endpoint_name)
                    .on_edit(|s: &mut Client| &mut s.profiles.name),
            ),
        );
        let submit = match mode {
            Form::Local => {
                form = form.child(
                    text_input(&lib.yaml, TextStyle::new(tk::TEXT_BODY, 400.).mono())
                        .key("profile-yaml")
                        .w_full()
                        .h(tk::TABLE_ROW_H * 4.)
                        .label("YAML")
                        .placeholder("YAML", color(p.text_muted))
                        .return_inserts_newline(true)
                        .color(color(p.text_primary))
                        .fill(color(p.surface))
                        .radius(tk::RADIUS)
                        .padding(tk::GAP_COMPACT)
                        .border(1., color(p.border))
                        .focus_border(color(p.accent))
                        .on_edit(|s: &mut Client| &mut s.profiles.yaml),
                );
                self.action("import-yaml".into(), t.profiles_import, true, |s| {
                    let name = s.profiles.name.text.trim();
                    let name = if name.is_empty() { "YAML" } else { name };
                    s.change_profiles(Change::Import(
                        name.to_owned(),
                        s.profiles.yaml.text.clone(),
                    ))
                })
            }
            Form::Subscription => {
                form = form.child(
                    row().w_full().child(
                        self.input(&lib.url, "subscription-url", t.profiles_sub_url_placeholder)
                            .on_edit(|s: &mut Client| &mut s.profiles.url),
                    ),
                );
                let mut modes = row().gap(tk::GAP_INLINE);
                for (mode, label) in [
                    (
                        SubscriptionProxyMode::AutoFallback,
                        t.profiles_sub_proxy_auto,
                    ),
                    (SubscriptionProxyMode::Direct, t.profiles_sub_proxy_direct),
                    (SubscriptionProxyMode::ViaProxy, t.profiles_sub_proxy_via),
                ] {
                    modes = modes.child(self.action(
                        format!("subscription-{mode:?}"),
                        label,
                        mode == self.client.preferences.subscription_proxy_mode,
                        move |s| {
                            s.preferences.subscription_proxy_mode = mode;
                            s.save_preferences();
                        },
                    ));
                }
                form = form.child(modes);
                self.action("add-subscription".into(), t.profiles_sub_add, true, |s| {
                    let request = SubscriptionRequest::add(
                        s.profiles.name.text.clone(),
                        &s.profiles.url.text,
                        &s.preferences,
                    );
                    s.change_profiles(Change::Download(request));
                })
            }
        };
        form.child(row().gap(tk::GAP_COMPACT).child(submit).child(self.action(
            "cancel-profile".into(),
            t.cancel,
            false,
            |s| {
                s.profiles.close_form();
                s.profiles.error = None;
            },
        )))
    }
}
