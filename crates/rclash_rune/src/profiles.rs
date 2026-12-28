//! The local library belongs to the host. Controller changes never cancel an import
//! or send a local profile to an external endpoint.
use super::{
    shell::{color, tk, Page},
    Client,
};
use crate::{
    icons,
    ui::{
        self, badge, button, button_base, card, icon_button, icon_el, label, mono_label, motion,
        press_feel, segmented, switch, ButtonKind,
    },
};
use rclash_backend::profile_sync::schedule::{self, ScheduleChange};
use rclash_backend::proxy_chain::{self, ChainEdit, PreparedChain};
use rclash_backend::{
    profile_sync::{
        remove_subscription_secret, SubscriptionRequest, SubscriptionSecrets, SubscriptionTask,
    },
    OverridePipeline, ProfileStore,
};
use rclash_core::{
    config::{AppPaths, ProfileIndex, SubscriptionProxyMode, SupportedLocale},
    formatting::format_bytes,
    models::{Override, OverrideKind, Profile, ProfileKind},
    CoreError,
};
use rclash_state::managed::{HostCommand, LocalStatus};
use rune::{col, el, row, text, text_input, El, TextEdit, TextStyle};
use rune_kit_core::{ScrollBar, ScrollBarStyle};
#[cfg(rclash_desktop)]
use std::path::PathBuf;
use std::sync::Arc;
use tokio::task::JoinSet;

#[cfg(any(target_os = "android", target_os = "ios"))]
pub(crate) mod scan;

const SCRIPTS_SUPPORTED: bool = cfg!(rclash_desktop);

const VERGE_UA: &str = "clash-verge/v2.2.3";
const CLASHX_UA: &str = "ClashX/1.118.0";

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum AgentPreset {
    #[default]
    Default,
    Verge,
    ClashX,
    Custom,
}

#[derive(Default)]
struct AgentDraft {
    preset: AgentPreset,
    custom: TextEdit,
}

impl AgentDraft {
    fn from_saved(value: &str, default: &str) -> Self {
        let preset = match value.trim() {
            "" => AgentPreset::Default,
            VERGE_UA => AgentPreset::Verge,
            CLASHX_UA => AgentPreset::ClashX,
            value if value == default.trim() => AgentPreset::Default,
            _ => AgentPreset::Custom,
        };
        Self {
            preset,
            custom: TextEdit::new(value),
        }
    }

    fn value(&self) -> &str {
        match self.preset {
            AgentPreset::Default => "",
            AgentPreset::Verge => VERGE_UA,
            AgentPreset::ClashX => CLASHX_UA,
            AgentPreset::Custom => self.custom.text.trim(),
        }
    }
}

#[test]
fn subscription_agent_preserves_custom_draft_when_switching_presets() {
    for value in ["", VERGE_UA, CLASHX_UA, "Example/1.0"] {
        assert_eq!(AgentDraft::from_saved(value, "Default/1").value(), value);
    }
    assert_eq!(AgentDraft::from_saved("Default/1", "Default/1").value(), "");
    let mut draft = AgentDraft::from_saved("Example/1.0", "Default/1");
    draft.preset = AgentPreset::Verge;
    assert_eq!(draft.value(), VERGE_UA);
    draft.preset = AgentPreset::Default;
    assert_eq!(draft.value(), "");
    draft.preset = AgentPreset::Custom;
    assert_eq!(draft.value(), "Example/1.0");
}

const DEFAULT_LOCAL_YAML: &str = "mixed-port: 7890\nallow-lan: false\nmode: rule\nlog-level: info\nproxies: []\nproxy-groups: []\nrules:\n  - MATCH,DIRECT\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProfilesTab {
    Managed,
    Endpoints,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum ProfileSection {
    #[default]
    File,
    LocalOverrides,
    GlobalOverrides,
}

impl EditTarget {
    pub(super) fn section(&self) -> ProfileSection {
        match self {
            Self::Profile(_) => ProfileSection::File,
            Self::Override(Some(_), _) => ProfileSection::LocalOverrides,
            Self::Override(None, _) => ProfileSection::GlobalOverrides,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum PendingTask {
    Import,
    AddSubscription,
    RefreshSubscription(String),
    Other,
}

#[derive(Clone, PartialEq, Eq)]
enum ConfirmDelete {
    Profile(String),
    Override(Option<String>, String),
}

// Rune can share Rc<str> with the text element on every view rebuild.
pub(super) struct DiffView {
    summary: String,
    patch: std::rc::Rc<str>,
    truncated: bool,
}

impl From<rclash_backend::DiffPreview> for DiffView {
    fn from(diff: rclash_backend::DiffPreview) -> Self {
        Self {
            summary: format!(
                "+{} / -{} · {} hunks",
                diff.added_lines, diff.removed_lines, diff.total_hunks
            ),
            patch: diff.unified_patch.into(),
            truncated: diff.truncated,
        }
    }
}

pub(super) struct Library {
    store: ProfileStore,
    pub(super) index: ProfileIndex,
    secrets: Arc<dyn SubscriptionSecrets>,
    tasks: JoinSet<()>,
    locked: bool,
    busy: bool,
    task: Option<PendingTask>,
    pub(super) error: Option<String>,
    pub(super) pipeline_notice: Option<(bool, String)>,
    confirm: Option<ConfirmDelete>,
    selected_profile_id: Option<String>,
    pub(super) show_diff: bool,
    pub(super) narrow: std::cell::Cell<bool>,
    pub(super) workspace_open: bool,
    add_advanced: bool,
    add_mode: Option<SubscriptionProxyMode>,
    #[cfg(target_os = "android")]
    cancel_add: Option<tokio::sync::oneshot::Sender<()>>,
    #[cfg(target_os = "android")]
    dns_retry: Option<(u64, u64)>,
    add_agent: AgentDraft,
    edit_agent: AgentDraft,
    sub_options: Option<(String, SubscriptionProxyMode)>,
    name: TextEdit,
    url: TextEdit,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    scanning: bool,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    scanned_origin: Option<(u64, String)>,
    yaml: TextEdit,
    yaml_dirty: bool,
    yaml_conflict: bool,
    pub(super) chain: Option<ChainDraft>,
    #[cfg(rclash_desktop)]
    pub(super) import_report: Option<rclash_backend::ImportReport>,
    pub(super) editing: Option<EditTarget>,
}

#[derive(Clone, PartialEq, Eq)]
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
        let locked = result.is_err();
        let error = result.as_ref().err().map(ToString::to_string);
        let index = result.unwrap_or_default();
        let selected_profile_id = index
            .active_profile_or_first()
            .map(|profile| profile.id.clone());
        let editing = None;
        let yaml = TextEdit::default();
        Self {
            locked,
            error,
            pipeline_notice: None,
            index,
            store,
            secrets,
            tasks: JoinSet::new(),
            busy: false,
            task: None,
            confirm: None,
            selected_profile_id,
            show_diff: false,
            narrow: std::cell::Cell::new(false),
            workspace_open: false,
            add_advanced: false,
            add_mode: None,
            #[cfg(target_os = "android")]
            cancel_add: None,
            #[cfg(target_os = "android")]
            dns_retry: None,
            add_agent: AgentDraft::default(),
            edit_agent: AgentDraft::default(),
            sub_options: None,
            name: TextEdit::default(),
            url: TextEdit::default().secure(),
            #[cfg(any(target_os = "android", target_os = "ios"))]
            scanning: false,
            #[cfg(any(target_os = "android", target_os = "ios"))]
            scanned_origin: None,
            yaml,
            yaml_dirty: false,
            yaml_conflict: false,
            chain: None,
            #[cfg(rclash_desktop)]
            import_report: None,
            editing,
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

    fn selected_profile(&self) -> Option<&Profile> {
        self.selected_profile_id
            .as_deref()
            .and_then(|id| self.index.profiles.iter().find(|p| p.id == id))
            .or_else(|| self.index.active_profile_or_first())
    }

    fn is_inactive(&self, id: &str) -> bool {
        self.index
            .active_profile_or_first()
            .is_some_and(|active| active.id != id)
    }

    fn editing_is_js(&self) -> bool {
        let Some(EditTarget::Override(profile_id, id)) = &self.editing else {
            return false;
        };
        let item = match profile_id.as_deref() {
            Some(pid) => self
                .index
                .profiles
                .iter()
                .find(|p| p.id == pid)
                .and_then(|p| p.overrides.iter().find(|o| o.id == *id)),
            None => self.index.global_overrides.iter().find(|o| o.id == *id),
        };
        item.is_some_and(|o| o.kind == OverrideKind::JsScript)
    }

    #[cfg(target_os = "android")]
    fn url_revision(&self) -> (u64, u64) {
        (self.url.model_id(), self.url.content_revision())
    }

    fn clear_sub_inputs(&mut self) {
        self.add_mode = None;
        self.add_agent = AgentDraft::default();
        self.name = TextEdit::default();
        self.url = TextEdit::default().secure();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            self.scanned_origin = None;
        }
    }

    pub(super) fn trim_editor_if_clean(&mut self) {
        self.show_diff = false;
        if !self.yaml_dirty {
            self.yaml = TextEdit::default();
            self.editing = None;
        }
    }

    pub(super) fn trim_for_lightweight_mode(&mut self) {
        #[cfg(rclash_desktop)]
        {
            self.import_report = None;
        }
        self.trim_editor_if_clean();
    }

    fn sync_editor_after_index_change(&mut self, changed: Option<&str>) {
        if let Some((target, _)) = &self.sub_options {
            if !self
                .index
                .profiles
                .iter()
                .any(|profile| &profile.id == target)
            {
                self.sub_options = None;
                self.edit_agent = AgentDraft::default();
            }
        }
        if let Some(EditTarget::Profile(id)) = &self.editing {
            if changed == Some(id.as_str()) {
                if self.yaml_dirty {
                    self.yaml_conflict = true;
                    self.error = Some(DRAFT_CONFLICT.into());
                    return;
                }
                self.trim_editor_if_clean();
            }
        }
        let keep = match &self.editing {
            Some(EditTarget::Profile(id)) => self.index.profiles.iter().any(|p| &p.id == id),
            Some(EditTarget::Override(Some(pid), id)) => self
                .index
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .is_some_and(|p| p.overrides.iter().any(|o| &o.id == id)),
            Some(EditTarget::Override(None, id)) => {
                self.index.global_overrides.iter().any(|o| &o.id == id)
            }
            None => false,
        };
        if !keep {
            self.selected_profile_id = self.selected_profile().map(|profile| profile.id.clone());
            self.yaml_dirty = false;
            self.yaml_conflict = false;
            self.trim_editor_if_clean();
        }
    }
}

const DRAFT_CONFLICT: &str = "订阅文件已更新。请复制草稿后重新打开配置，再合并修改。";

#[cfg(all(test, rclash_desktop))]
#[test]
fn refresh_invalidates_only_clean_editors_and_never_loads_yaml() {
    let temp = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: temp.path().into(),
        data_dir: temp.path().into(),
    };
    let secrets = Arc::new(crate::secrets::FileSecrets::load(&paths).unwrap());
    let mut library = Library::open(paths, secrets);
    let profile = library
        .store
        .create_local_profile(&mut library.index, "example", DEFAULT_LOCAL_YAML)
        .unwrap();
    library.sync_editor_after_index_change(Some(&profile.id));
    assert!(library.editing.is_none());
    assert!(library.yaml.text.is_empty());
    library.editing = Some(EditTarget::Profile(profile.id.clone()));
    library.yaml = TextEdit::new("draft");
    library.sync_editor_after_index_change(None);
    assert_eq!(library.yaml.text, "draft");
    library.yaml_dirty = true;
    library.sync_editor_after_index_change(Some(&profile.id));
    assert!(library.yaml_conflict);
    assert_eq!(library.yaml.text, "draft");
    library.yaml_dirty = false;
    library.sync_editor_after_index_change(Some(&profile.id));
    assert!(library.editing.is_none());
    assert!(library.yaml.text.is_empty());
}

#[cfg(all(test, rclash_desktop))]
#[tokio::test]
async fn deleting_an_inactive_subscription_keeps_the_original_with_the_same_name() {
    let temp = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: temp.path().into(),
        data_dir: temp.path().into(),
    };
    let secrets = Arc::new(crate::secrets::FileSecrets::load(&paths).unwrap());
    let mut library = Library::open(paths, secrets.clone());
    let add = |library: &mut Library| {
        library
            .store
            .create_subscription_profile(
                &mut library.index,
                "Subscription",
                "https://example.invalid/sub",
                DEFAULT_LOCAL_YAML,
                None,
                None,
                None,
            )
            .unwrap()
    };
    let first = add(&mut library);
    library.index.active_profile_id = None;
    let second = add(&mut library);
    assert!(!library.is_inactive(&first.id));
    assert!(library.is_inactive(&second.id));
    library.sub_options = Some((second.id.clone(), SubscriptionProxyMode::Direct));
    Change::Delete(second.id)
        .apply(&library.store, &mut library.index, secrets, None)
        .await
        .unwrap();
    library.sync_editor_after_index_change(None);
    assert!(library.sub_options.is_none());
    let saved = library.store.try_load_index().unwrap();
    assert_eq!(saved.active_profile_or_first(), Some(&first));
    assert_eq!(saved.profiles, [first]);
}

enum Change {
    Chain(Box<PreparedChain>),
    Schedule(String, ScheduleChange),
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
    ) -> Result<Option<String>, CoreError> {
        match self {
            Self::Schedule(id, change) => change.save(store, index, &id)?,
            Self::Download(request) => {
                let refresh = matches!(&request.task, SubscriptionTask::Refresh(_));
                let reapply_unchanged = request.reapply_unchanged;
                let download = request.download(Some(secrets)).await?;
                if refresh {
                    let candidate = download.candidate(store, index)?;
                    let id = candidate.id.clone();
                    let changed = candidate.changed;
                    if let Some(host) = host.filter(|_| {
                        (changed || reapply_unchanged)
                            && index
                                .active_profile_or_first()
                                .is_some_and(|profile| profile.id == id)
                    }) {
                        if !matches!(
                            host.status().await?,
                            rclash_state::managed::LocalStatus::Running(_)
                        ) {
                            return Err(CoreError::Validation(
                                "Host changed during refresh".into(),
                            ));
                        }
                        let profile = candidate.index.active_profile_or_first().unwrap();
                        if !candidate.changed {
                            host.apply(id.clone(), None).await?;
                        } else if profile.proxy_chains.is_empty() || !cfg!(rclash_desktop) {
                            // Mobile hosts inject the saved chain while parsing the download.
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
                            host.apply(id, None).await?;
                            return Err(error);
                        }
                    } else {
                        candidate.publish(store, index)?;
                    }
                    return Ok(changed.then_some(id));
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
                        host.apply(profile.id.clone(), None).await?;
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
        Ok(None)
    }
}

#[cfg(rclash_desktop)]
static IMPORT_SOURCES: std::sync::LazyLock<Vec<(&'static str, PathBuf)>> =
    std::sync::LazyLock::new(|| {
        let mut sources = Vec::new();
        if let Some(dir) = rclash_backend::ClashVergeImporter::detect_source_dir() {
            sources.push(("Clash Verge", dir));
        }
        if let Some(dir) = rclash_backend::importer::detect_flclash_dir() {
            sources.push(("FlClash", dir));
        }
        sources
    });

impl Client {
    #[cfg(rclash_desktop)]
    pub(super) fn import_clash_verge(&mut self) {
        let Some(source) = IMPORT_SOURCES
            .iter()
            .find(|(name, _)| *name == "Clash Verge")
            .map(|(_, path)| path.clone())
        else {
            self.profiles.error = Some("Clash Verge profiles.yaml was not found".into());
            return;
        };
        self.import_profiles_from(source);
    }

    #[cfg(rclash_desktop)]
    pub(super) fn import_profiles_from(&mut self, source: PathBuf) {
        if self.profiles.busy || !self.can_add_profiles() {
            return;
        }
        self.profiles.busy = true;
        self.profiles.task = Some(PendingTask::Import);
        self.profiles.error = None;
        let store = self.profiles.store.clone();
        let app = self.app.clone();
        self.profiles.tasks.spawn_on(
            async move {
                let target = store.paths().clone();
                let result = tokio::task::spawn_blocking(move || {
                    rclash_backend::importer::import_profiles(&source, &target)
                })
                .await
                .map_err(|error| CoreError::Transport(error.to_string()))
                .and_then(|result| result);
                app.update(move |s, _| {
                    s.profiles.busy = false;
                    s.profiles.task = None;
                    match result {
                        Ok((report, _)) => {
                            s.profiles.import_report = Some(report);
                            match rclash_backend::profile_sync::open_library(&s.profiles.store) {
                                Ok(index) => {
                                    s.profile_create_open = false;
                                    s.profiles.index = index;
                                    s.profiles.sync_editor_after_index_change(None);
                                    s.ensure_editor_loaded();
                                }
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

    fn can_manage_profiles(&self) -> bool {
        !self.profiles.locked
            && (self.local.can_edit()
                || (cfg!(any(target_os = "android", rclash_ios_device))
                    && self.local.can_activate()))
    }

    fn can_add_profiles(&self) -> bool {
        // Only the first profile automatically becomes active.
        self.can_manage_profiles()
            || (cfg!(rclash_desktop)
                && !self.profiles.locked
                && !self.profiles.index.profiles.is_empty()
                && self.local.can_activate())
    }

    pub(super) fn create_local_profile(&mut self) {
        if self.profiles.busy || !self.can_add_profiles() {
            return;
        }
        let next_idx = self.profiles.index.profiles.len() + 1;
        let name = format!("Profile {next_idx}");
        let mut index = self.profiles.index.clone();
        match self
            .profiles
            .store
            .create_local_profile(&mut index, name, DEFAULT_LOCAL_YAML)
        {
            Ok(profile) => {
                self.profiles.index = index;
                self.profiles.error = None;
                self.profiles_tab = ProfilesTab::Managed;
                if self.profiles.yaml_dirty {
                    self.profile_create_open = false;
                } else {
                    self.open_profile_workspace(profile.id);
                }
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    pub(super) fn add_override(&mut self, profile_id: Option<String>, kind: OverrideKind) {
        if self.profiles.busy || self.profiles.locked || !self.local.can_edit() {
            return;
        }
        let template = match kind {
            OverrideKind::YamlMerge => "prepend-rules:\n  - DOMAIN-SUFFIX,example.com,DIRECT\n",
            OverrideKind::JsScript => {
                "function main(config, profileName) {\n  console.log('override', profileName);\n  return config;\n}\n"
            }
        };
        let mut index = self.profiles.index.clone();
        let next_n = match profile_id.as_deref() {
            Some(pid) => index
                .profiles
                .iter()
                .find(|p| p.id == pid)
                .map_or(1, |p| p.overrides.len() + 1),
            None => index.global_overrides.len() + 1,
        };
        let name = match kind {
            OverrideKind::YamlMerge => format!("Merge {next_n}"),
            OverrideKind::JsScript => format!("Script {next_n}"),
        };
        let res = match profile_id.as_deref() {
            Some(pid) => self
                .profiles
                .store
                .add_profile_override(&mut index, pid, name, kind, template),
            None => self
                .profiles
                .store
                .add_global_override(&mut index, name, kind, template),
        };
        match res {
            Ok(ov) => {
                self.profiles.index = index;
                self.profiles.error = None;
                self.begin_override_edit(profile_id, ov.id);
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    pub(super) fn toggle_override(&mut self, profile_id: Option<String>, id: String) {
        if self.profiles.busy || self.profiles.locked || !self.local.can_edit() {
            return;
        }
        let mut index = self.profiles.index.clone();
        let overrides = match profile_id.as_deref() {
            Some(pid) => {
                let Some(profile) = index.profiles.iter_mut().find(|p| p.id == pid) else {
                    return;
                };
                &mut profile.overrides
            }
            None => &mut index.global_overrides,
        };
        let Some(ov) = overrides.iter_mut().find(|o| o.id == id) else {
            return;
        };
        ov.enabled = !ov.enabled;
        match self.profiles.store.save_index(&index) {
            Ok(()) => {
                self.profiles.index = index;
                self.profiles.error = None;
                self.reload_if_active_changed(profile_id.as_deref());
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    pub(super) fn delete_override(&mut self, profile_id: Option<String>, id: String) {
        if self.profiles.busy || self.profiles.locked || !self.local.can_edit() {
            return;
        }
        let mut index = self.profiles.index.clone();
        let overrides = match profile_id.as_deref() {
            Some(pid) => {
                let Some(profile) = index.profiles.iter_mut().find(|p| p.id == pid) else {
                    return;
                };
                &mut profile.overrides
            }
            None => &mut index.global_overrides,
        };
        let Some(pos) = overrides.iter().position(|o| o.id == id) else {
            return;
        };
        let removed = overrides.remove(pos);
        if let Err(error) = self.profiles.store.save_index(&index) {
            self.profiles.error = Some(error.to_string());
            return;
        }
        self.profiles.index = index;
        self.profiles.confirm = None;
        self.profiles.sync_editor_after_index_change(None);
        self.ensure_editor_loaded();
        if let Err(error) = self
            .profiles
            .store
            .remove_override_file(&removed, &self.profiles.index)
        {
            self.profiles.error = Some(format!(
                "{} {error}",
                rclash_core::i18n::I18nStrings::for_locale(self.preferences.effective_locale())
                    .profiles_delete_cleanup_failed
            ));
        } else {
            self.profiles.error = None;
        }
        self.reload_if_active_changed(profile_id.as_deref());
    }

    fn reload_if_active_changed(&mut self, profile_id: Option<&str>) {
        let affects_active = match profile_id {
            None => true,
            Some(pid) => self
                .profiles
                .index
                .active_profile_or_first()
                .is_some_and(|p| p.id == pid),
        };
        if affects_active
            && self.local.host.is_some()
            && matches!(self.local.session.status(), LocalStatus::Running(_))
        {
            if let Some(active_id) = self.profiles.active_for_host() {
                self.try_local_command(HostCommand::Apply(active_id, None));
            }
        }
    }

    pub(super) fn ensure_editor_loaded(&mut self) {
        if self.visible
            && self.page == super::NavPage::Profiles
            && self.profiles_tab == ProfilesTab::Managed
            && (!self.profiles.narrow.get() || self.profiles.workspace_open)
            && self.profile_section == ProfileSection::File
            && self.profiles.editing.is_none()
        {
            if let Some(profile) = self.profiles.selected_profile() {
                self.begin_profile_edit(profile.id.clone());
            }
        }
    }

    fn open_profile_workspace(&mut self, id: String) {
        self.profiles.workspace_open = self.profiles.narrow.get();
        self.profiles.confirm = None;
        self.profiles.sub_options = None;
        self.profile_create_open = false;
        // Returning from the list must not reload an unsaved draft.
        if self.profiles.yaml_dirty && self.profiles.selected_profile_id.as_ref() == Some(&id) {
            if let Some(target) = &self.profiles.editing {
                self.profile_section = target.section();
                return;
            }
        }
        self.begin_profile_edit(id);
    }

    pub(super) fn close_profile_workspace(&mut self) {
        self.profiles.workspace_open = false;
        self.profiles.trim_editor_if_clean();
        self.diff_preview = None;
    }

    pub(super) fn begin_profile_edit(&mut self, id: String) {
        let Some(profile) = self.profiles.index.profiles.iter().find(|p| p.id == id) else {
            return;
        };
        self.profiles.selected_profile_id = Some(id.clone());
        self.profile_section = ProfileSection::File;
        match self.profiles.store.read_profile_yaml(profile) {
            Ok(content) => {
                self.profiles.yaml = TextEdit::new(content);
                self.profiles.yaml_dirty = false;
                self.profiles.yaml_conflict = false;
                self.profiles.editing = Some(EditTarget::Profile(id));
                self.profiles.error = None;
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    pub(super) fn begin_override_edit(&mut self, profile_id: Option<String>, id: String) {
        self.profile_section = if profile_id.is_some() {
            ProfileSection::LocalOverrides
        } else {
            ProfileSection::GlobalOverrides
        };
        if let Some(pid) = &profile_id {
            self.profiles.selected_profile_id = Some(pid.clone());
        }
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
                self.profiles.yaml = TextEdit::new(content);
                self.profiles.yaml_dirty = false;
                self.profiles.yaml_conflict = false;
                self.profiles.editing = Some(EditTarget::Override(profile_id, id));
                self.profiles.error = None;
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    fn can_save_profile_edit(&self) -> bool {
        let library = &self.profiles;
        !library.busy
            && self.can_add_profiles()
            && (self.local.can_edit()
                || matches!(&library.editing, Some(EditTarget::Profile(id)) if library.is_inactive(id)))
    }

    pub(super) fn save_profile_edit(&mut self) {
        if !self.can_save_profile_edit() {
            return;
        }
        if self.profiles.yaml_conflict {
            self.profiles.error = Some(DRAFT_CONFLICT.into());
            return;
        }
        let Some(target) = self.profiles.editing.clone() else {
            return;
        };
        let content = &self.profiles.yaml.text;
        let affected_profile = match &target {
            EditTarget::Profile(id) => Some(id.clone()),
            EditTarget::Override(pid, _) => pid.clone(),
        };
        let result = match target {
            EditTarget::Profile(id) => self
                .profiles
                .index
                .profiles
                .iter()
                .find(|p| p.id == id)
                .ok_or_else(|| CoreError::NotFound(id.clone()))
                .and_then(|p| self.profiles.store.write_profile_yaml(p, content)),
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
                .and_then(|o| self.profiles.store.write_override_source(o, content)),
        };
        match result {
            Ok(()) => {
                self.profiles.yaml_dirty = false;
                self.profiles.error = None;
                self.profiles.pipeline_notice = Some((
                    true,
                    rclash_core::i18n::I18nStrings::for_locale(self.preferences.effective_locale())
                        .profiles_save
                        .to_owned(),
                ));
                self.reload_if_active_changed(affected_profile.as_deref());
                self.sync_local();
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    pub(super) fn run_override_pipeline(&mut self) {
        let Some(profile) = self.profiles.selected_profile().cloned() else {
            return;
        };
        if self.local.host.is_some()
            && matches!(self.local.session.status(), LocalStatus::Running(_))
            && self
                .profiles
                .index
                .active_profile_or_first()
                .is_some_and(|p| p.id == profile.id)
        {
            if self.try_local_command(HostCommand::Apply(profile.id, None)) {
                self.profiles.error = None;
                self.profiles.pipeline_notice = Some((
                    true,
                    rclash_core::i18n::I18nStrings::for_locale(self.preferences.effective_locale())
                        .profiles_run_pipeline
                        .to_owned(),
                ));
            }
            return;
        }
        let store = self.profiles.store.clone();
        let index = self.profiles.index.clone();
        let app = self.app.clone();
        self.runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                OverridePipeline::new(store).validate_offline(&index, &profile, SCRIPTS_SUPPORTED)
            })
            .await
            .map_err(|e| CoreError::Transport(e.to_string()))
            .and_then(|r| r);
            app.update_if(move |s, _| {
                match result {
                    Ok(()) => {
                        s.profiles.error = None;
                        s.profiles.pipeline_notice = Some((true, "YAML / JS 校验通过".into()));
                    }
                    Err(error) => {
                        s.profiles.pipeline_notice = Some((false, error.to_string()));
                    }
                }
                true
            });
        });
    }

    pub(super) fn toggle_diff_preview(&mut self) {
        if self.profiles.show_diff {
            self.profiles.show_diff = false;
            self.diff_preview = None;
            return;
        }
        self.profiles.show_diff = true;
        self.preview_diff();
    }

    #[cfg(rclash_desktop)]
    pub(super) fn open_editing_in_external_editor(&self) {
        let store = &self.profiles.store;
        let path = match &self.profiles.editing {
            Some(EditTarget::Profile(pid)) => self
                .profiles
                .index
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .map(|p| store.profile_file_path(p)),
            Some(EditTarget::Override(Some(pid), oid)) => self
                .profiles
                .index
                .profiles
                .iter()
                .find(|p| &p.id == pid)
                .and_then(|p| p.overrides.iter().find(|o| &o.id == oid))
                .map(|o| store.override_file_path(o)),
            Some(EditTarget::Override(None, oid)) => self
                .profiles
                .index
                .global_overrides
                .iter()
                .find(|o| &o.id == oid)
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

    pub(super) fn chain_profile(&self) -> Option<&Profile> {
        if !self.session.capabilities.can_manage_profiles
            || self.local.host.is_none()
            || self.profiles.locked
        {
            return None;
        }
        self.profiles.index.active_profile_or_first()
    }

    pub(super) fn chain_block_reason(&self, socks: bool) -> Option<&'static str> {
        let zh = self.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
        let Some(profile) = self.chain_profile() else {
            return Some(if zh {
                "请先启用托管 Concord 和本地配置"
            } else {
                "Start a managed Concord profile first"
            });
        };
        if proxy_chain::validate_engine(self.preferences.core_engine).is_err() {
            return Some(if zh {
                "链式代理仅支持托管 Concord"
            } else {
                "Chains require managed Concord"
            });
        }
        if rclash_backend::override_pipeline::has_script_overrides(&self.profiles.index, profile) {
            return Some(if zh {
                "无法静态预览链路，请先停用全局和当前配置中的 JS 覆写"
            } else {
                "Disable global and current profile JS overrides before previewing chains"
            });
        }
        if !socks {
            return Some(if zh {
                "落地节点仅支持静态 SOCKS5"
            } else {
                "Only static SOCKS5 destinations are supported"
            });
        }
        None
    }

    pub(super) fn close_chain_manager(&mut self) {
        self.chain_manager_open = false;
        self.chain_manager_candidates = Vec::new();
    }

    pub(super) fn toggle_chain_manager(&mut self) {
        if self.chain_manager_open {
            self.close_chain_manager();
            return;
        }
        self.chain_manager_open = true;
        if self.chain_block_reason(true).is_none() {
            let pipeline = OverridePipeline::new(self.profiles.store.clone());
            match proxy_chain::landing_candidates(&pipeline, &self.profiles.index) {
                Ok(names) => {
                    self.chain_manager_candidates = names;
                    self.error = None;
                }
                Err(err) => {
                    self.chain_manager_candidates.clear();
                    self.error = Some(err.to_string());
                }
            }
        } else {
            self.chain_manager_candidates.clear();
        }
    }

    pub(super) fn open_chain(&mut self, landing: String) {
        self.close_chain_manager();
        let Some((profile_id, existing_upstream)) = self.chain_profile().map(|profile| {
            (
                profile.id.clone(),
                profile.proxy_chains.get(&landing).cloned(),
            )
        }) else {
            return;
        };
        let is_socks = self
            .snapshot
            .as_ref()
            .and_then(|snap| snap.nodes.get(landing.as_str()))
            .is_some_and(|node| node.node_type.eq_ignore_ascii_case("socks5"));
        let candidates = if self.chain_block_reason(is_socks).is_none() {
            match proxy_chain::upstream_candidates(
                &OverridePipeline::new(self.profiles.store.clone()),
                &self.profiles.index,
                &landing,
            ) {
                Ok(names) => names,
                Err(err) => {
                    self.error = Some(err.to_string());
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        self.profiles.chain = Some(ChainDraft {
            candidates,
            input: TextEdit::new(existing_upstream.as_deref().unwrap_or("")),
            profile_id,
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

    pub(super) fn refresh_due_subscription(&mut self) -> bool {
        let library = &self.profiles;
        // Leave the publication slot free for the scanner's single result.
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if library.scanning {
            return false;
        }
        if library.locked || library.busy || !self.local.can_activate() {
            return false;
        }
        let Some(request) = schedule::due(&library.index, schedule::now(), None)
            .and_then(|id| SubscriptionRequest::refresh(&library.index, id, &self.preferences))
        else {
            return false;
        };
        self.begin_change(Change::Download(request), true);
        true
    }

    pub(super) fn start_subscription_updates(&mut self) {
        let app = self.app.clone();
        self.profiles.tasks.spawn_on(
            async move {
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    app.update_if(|client, _| {
                        #[cfg(any(target_os = "android", target_os = "ios"))]
                        let checking = {
                            client.updates.started = true;
                            client.auto_check_mobile()
                        };
                        #[cfg(not(any(target_os = "android", target_os = "ios")))]
                        let checking = false;
                        client.refresh_due_subscription()
                            || checking
                            || (client.visible
                                && client.foreground
                                && client.page == rclash_core::navigation::NavPage::Profiles)
                    });
                }
            },
            &self.runtime,
        );
    }

    fn toggle_subscription_options(&mut self, id: &str) {
        let lib = &mut self.profiles;
        lib.confirm = None;
        if lib
            .sub_options
            .take()
            .is_some_and(|(target, _)| target == id)
        {
            return;
        }
        let Some(ProfileKind::Subscription {
            proxy_mode,
            user_agent,
            ..
        }) = lib
            .index
            .profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| &p.kind)
        else {
            return;
        };
        lib.edit_agent = AgentDraft::from_saved(
            user_agent.as_deref().unwrap_or_default(),
            &self.preferences.subscription_user_agent,
        );
        lib.sub_options = Some((
            id.to_owned(),
            proxy_mode.unwrap_or(self.preferences.subscription_proxy_mode),
        ));
    }

    fn save_subscription_options(&mut self, id: String, mode: SubscriptionProxyMode) {
        if self.profiles.busy || !self.can_manage_profiles() {
            return;
        }
        let ua = self.profiles.edit_agent.value().to_owned();
        if ua.chars().any(|c| c.is_control()) {
            self.profiles.error = Some("Invalid User-Agent".into());
            return;
        }
        let mut index = self.profiles.index.clone();
        let Some(ProfileKind::Subscription {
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
        *user_agent = (!ua.is_empty()).then_some(ua);
        *proxy_mode = Some(mode);
        match self.profiles.store.save_index(&index) {
            Ok(()) => {
                self.profiles.index = index;
                self.profiles.sub_options = None;
                self.profiles.error = None;
            }
            Err(error) => self.profiles.error = Some(error.to_string()),
        }
    }

    pub(super) fn reactivate_current(&mut self) {
        let Some(id) = self.profiles.active_for_host() else {
            return;
        };
        if let Some(request) =
            SubscriptionRequest::reactivation(&self.profiles.index, id.clone(), &self.preferences)
        {
            self.change_profiles(Change::Download(request));
        } else {
            self.reload_if_active_changed(Some(&id));
        }
    }

    fn add_subscription(&mut self) {
        self.change_profiles(Change::Download(self.subscription_draft()));
    }

    fn subscription_draft(&self) -> SubscriptionRequest {
        SubscriptionRequest::add(
            self.profiles.name.text.clone(),
            &self.profiles.url.text,
            &self.preferences,
        )
        .with_options(
            self.profiles
                .add_mode
                .unwrap_or(self.preferences.subscription_proxy_mode),
            self.profiles.add_agent.value(),
        )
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
        let adding = matches!(
            &change,
            Change::Download(request) if matches!(request.task, SubscriptionTask::Add(_))
        );
        let chaining = matches!(&change, Change::Chain(..));
        let allowed = match &change {
            // Returning from the camera can start a read-only VPN status query.
            // Adding a profile doesn't modify the running core.
            Change::Download(_) if adding => {
                self.can_add_profiles()
                    || (cfg!(any(target_os = "android", rclash_ios_device))
                        && matches!(
                            self.local.session.pending_command(),
                            Some(HostCommand::Query)
                        ))
            }
            Change::Delete(id) if self.profiles.is_inactive(id) => self.can_manage_profiles(),
            Change::Delete(_) | Change::DisableScript(..) => self.local.can_edit(),
            Change::Activate(_) | Change::Download(_) | Change::Schedule(..) | Change::Chain(_) => {
                self.local.can_activate()
            }
        };
        let host = if (refreshing.is_some() || chaining) && !self.local.can_edit() {
            self.local.host.clone()
        } else {
            None
        };
        let library = &mut self.profiles;
        if library.locked || library.busy || !allowed {
            return;
        }
        if chaining || activating.is_some() || (refreshing.is_some() && host.is_some()) {
            self.session.chain_delays.invalidate();
        }
        library.busy = true;
        library.task = if adding {
            Some(PendingTask::AddSubscription)
        } else if let Some(id) = &refreshing {
            Some(PendingTask::RefreshSubscription(id.clone()))
        } else {
            Some(PendingTask::Other)
        };
        library.confirm = None;
        library.error = None;
        #[cfg(target_os = "android")]
        let add_request = {
            library.dns_retry = None;
            adding.then(|| {
                let (tx, rx) = tokio::sync::oneshot::channel();
                library.cancel_add = Some(tx);
                (rx, library.url_revision())
            })
        };
        let previous_index = library.index.clone();
        let mut index = previous_index.clone();
        let store = library.store.clone();
        let secrets = library.secrets.clone();
        let app = self.app.clone();
        while library.tasks.try_join_next().is_some() {}
        library.tasks.spawn_on(
            async move {
                let operation = change.apply(&store, &mut index, secrets, host);
                #[cfg(not(target_os = "android"))]
                let result = operation.await;
                #[cfg(target_os = "android")]
                let (result, revision) = if let Some((cancel, revision)) = add_request {
                    // Adding publishes synchronously after download. Cancellation can
                    // only win before publication, and leaves the form intact.
                    tokio::select! {
                        biased;
                        _ = cancel => {
                            app.update(|s, _| {
                                s.profiles.busy = false;
                                s.profiles.task = None;
                                s.profiles.cancel_add = None;
                            });
                            return;
                        }
                        result = operation => (result, Some(revision)),
                    }
                } else {
                    (operation.await, None)
                };
                if let (Err(_), Some(id)) = (&result, &refreshing) {
                    let _ = ScheduleChange::Failed(schedule::now()).save(&store, &mut index, id);
                }
                app.update(move |s, _| {
                    let library = &mut s.profiles;
                    library.busy = false;
                    library.task = None;
                    library.index = index;
                    #[cfg(target_os = "android")]
                    {
                        library.cancel_add = None;
                        if matches!(&result, Err(CoreError::SubscriptionDns { can_retry_encrypted: true, .. })) {
                            library.dns_retry = revision;
                        }
                    }
                    match result {
                        Ok(changed) => {
                            if adding {
                                library.clear_sub_inputs();
                                if library.narrow.get() {
                                    library.add_advanced = false;
                                    s.profile_create_open = false;
                                }
                            }
                            library.sync_editor_after_index_change(changed.as_deref());
                            if chaining {
                                library.chain = None;
                                s.error = None;
                                s.refresh_snapshot();
                            }
                            #[cfg(any(target_os = "android", target_os = "ios"))]
                            if s.visible {
                                let active = s.profiles.index.active_profile_or_first().map(|p| &p.id);
                                let previous = previous_index.active_profile_or_first().map(|p| &p.id);
                                let refreshed = changed.is_some() && changed.as_ref() == active;
                                if s.session.backend.is_none() && s.page == super::NavPage::Proxies
                                    && (active != previous || refreshed)
                                {
                                    s.sync_page();
                                } else if refreshed && s.session.capabilities.is_managed {
                                    s.refresh_snapshot();
                                }
                            }
                            s.ensure_editor_loaded();
                            if let Some(id) = &activating {
                                let host_running = s.local.host.is_some()
                                    && matches!(
                                        s.local.session.status(),
                                        LocalStatus::Running(_)
                                    );
                                if host_running {
                                    if s.try_local_command(HostCommand::Apply(id.clone(), None)) {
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

#[test]
fn profile_tabs_fit_beside_create_in_every_locale() {
    use rclash_core::{i18n::I18nStrings, theme::PaletteSpec};
    use rune::{Cx, Env, Runtime};

    fn view(locale: &SupportedLocale, _: &mut Cx<SupportedLocale>) -> El {
        let p = ui::Palette::from(PaletteSpec::resolve("default", false));
        let actions = Page::profile_controls(
            p,
            *locale,
            ProfilesTab::Managed,
            false,
            Some(ButtonKind::Secondary),
        );
        col().w_full().child(ui::page_header(
            I18nStrings::for_locale(*locale).nav_profiles,
            Some(actions),
            p,
            tk::NATIVE_SIZES.text_title,
            tk::NATIVE_SIZES.header_h,
        ))
    }

    let width = tk::NARROW_PAGE_W - 2. * tk::CONTENT_PAD;
    for locale in SupportedLocale::ALL {
        let mut rt = Runtime::new(locale, view, (width, 100.), Env::new(false, 1.));
        rt.frame(0.);
        let nodes = rt.elements();
        let rect = |key| {
            nodes
                .iter()
                .find(|n| n.key.as_deref() == Some(key))
                .unwrap()
                .rect
        };
        let [left, top, w, h] = rect("profile-create-menu");
        assert!((left + w - width).abs() < 0.01, "{locale:?}");
        assert_eq!(top + h / 2., tk::NATIVE_SIZES.header_h / 2., "{locale:?}");
        for key in ["profiles-tab-managed", "profiles-tab-endpoints"] {
            let [x, y, w, h] = rect(key);
            assert!(w > 0. && x + w <= left, "{locale:?} {key}");
            assert_eq!(
                y + h / 2.,
                tk::NATIVE_SIZES.header_h / 2.,
                "{locale:?} {key}"
            );
        }
    }
}

impl Page<'_> {
    fn subscription_agent(
        &self,
        (key, input_key): (&'static str, &'static str),
        draft: &AgentDraft,
        edit: fn(&mut Client) -> &mut AgentDraft,
    ) -> El {
        let t = self.strings;
        let picker = self.picker(
            key,
            "User-Agent",
            draft.preset,
            [
                (AgentPreset::Default, t.proxies_sort_default),
                (AgentPreset::Verge, VERGE_UA),
                (AgentPreset::ClashX, CLASHX_UA),
                (AgentPreset::Custom, t.settings_channel_custom),
            ],
            move |s, preset| edit(s).preset = preset,
        );
        let mut field = row()
            .w_full()
            .flex_wrap()
            .gap(tk::GAP_COMPACT)
            .items_center()
            .child(label(
                "User-Agent",
                self.palette.sizes.text_label,
                500.,
                color(self.palette.text_muted),
            ))
            .child(picker.max_w_full());
        if draft.preset == AgentPreset::Custom {
            field = field.child(
                self.input(&draft.custom, input_key, "User-Agent")
                    .min_w(tk::SETTINGS_LANGUAGE_W)
                    .max_w_full()
                    .on_edit(move |s: &mut Client| &mut edit(s).custom),
            );
        }
        field
    }

    pub(super) fn subscription_usage(
        &self,
        info: &rclash_core::models::SubscriptionUserinfo,
    ) -> Option<El> {
        let p = self.palette;
        let t = self.strings;
        let used = info.used_bytes();
        let expire = info
            .expire
            .filter(|&v| v > 0)
            .and_then(|v| time::OffsetDateTime::from_unix_timestamp(v).ok());
        if used == 0 && info.total == 0 && expire.is_none() {
            return None;
        }
        let mut block = col().w_full().gap(tk::GAP_INLINE);
        if used > 0 || info.total > 0 {
            let mut quota = format!("{} {}", t.profiles_quota_used, format_bytes(used));
            if info.total > 0 {
                quota.push_str(&format!(" / {}", format_bytes(info.total)));
            }
            block = block.child(
                label(quota, p.sizes.text_small, 400., color(p.text_muted))
                    .w_full()
                    .wrap(),
            );
        }
        if info.total > 0 {
            let pct = (used as f64 / info.total as f64).min(1.) as f32;
            block = block.child(
                row()
                    .w_full()
                    .h(tk::GAP_INLINE)
                    .radius(tk::GAP_INLINE / 2.)
                    .clip_rounded(tk::GAP_INLINE / 2.)
                    .fill(p.control_bg())
                    .children(
                        (pct > 0.)
                            .then(|| el().flex_basis(0.).grow(pct).h_full().fill(color(p.accent))),
                    )
                    .children((pct < 1.).then(|| el().flex_basis(0.).grow(1. - pct).h_full())),
            );
        }
        if let Some(expire) = expire {
            let (dt, zone) = match time::UtcOffset::local_offset_at(expire)
                .ok()
                .and_then(|offset| expire.checked_to_offset(offset))
            {
                Some(local) => (local, ""),
                None => (expire, " UTC"),
            };
            block = block.child(
                label(
                    format!(
                        "{} {} {:02}:{:02}{zone}",
                        t.profiles_expires,
                        dt.date(),
                        dt.hour(),
                        dt.minute()
                    ),
                    p.sizes.text_small,
                    400.,
                    color(p.text_muted),
                )
                .w_full()
                .wrap(),
            );
        }
        Some(block)
    }

    fn can_create_profile(&self) -> bool {
        let s = self.client;
        s.profiles_tab == ProfilesTab::Managed && s.can_add_profiles()
    }

    pub(super) fn profile_add_action(&self) -> Option<El> {
        let s = self.client;
        if !self.can_create_profile() || s.profiles.index.profiles.is_empty() {
            return None;
        }
        let p = self.palette;
        let open = s.profile_create_open;
        Some(
            icon_button(
                "profile-create-menu",
                if open { &icons::CLOSE } else { &icons::PLUS },
                if open {
                    self.strings.cancel
                } else if cfg!(rclash_desktop) {
                    if s.preferences.effective_locale() == SupportedLocale::ZhCn {
                        "新建 / 导入配置"
                    } else {
                        "New / Import"
                    }
                } else {
                    self.strings.profiles_sub_add
                },
                p.sizes.header_h,
                p.sizes.sidebar_nav_icon,
                p.selection_text(),
                p,
            )
            .on_press(|s: &mut Client| s.profile_create_open = !s.profile_create_open),
        )
    }

    pub(super) fn profiles_header_actions(&self, narrow: bool) -> El {
        let s = self.client;
        let create = (!narrow && self.can_create_profile()).then_some(if s.profile_create_open {
            ButtonKind::Primary
        } else {
            ButtonKind::Secondary
        });
        Self::profile_controls(
            self.palette,
            s.preferences.effective_locale(),
            s.profiles_tab,
            narrow,
            create,
        )
    }

    fn profile_controls(
        p: ui::Palette,
        locale: SupportedLocale,
        tab: ProfilesTab,
        narrow: bool,
        create: Option<ButtonKind>,
    ) -> El {
        let t = rclash_core::i18n::I18nStrings::for_locale(locale);
        let tabs = segmented::<Client, ProfilesTab>(
            "profiles-tabs",
            tab,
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
            narrow,
            p,
            |s, tab| {
                s.profiles_tab = tab;
                s.ensure_editor_loaded();
            },
        );
        if narrow {
            return tabs;
        }
        // Let long tab labels yield space to the title and create button.
        let actions = row()
            .items_center()
            .gap(tk::GAP_COMPACT)
            .flex_basis(0.)
            .grow(1.)
            .min_w(0.)
            .justify_end()
            .child(tabs.min_w(0.).shrink());
        let Some(kind) = create else { return actions };
        actions.child(button::<Client>(
            "profile-create-menu",
            None,
            if !cfg!(rclash_desktop) {
                t.profiles_new_local
            } else if locale == SupportedLocale::ZhCn {
                "+ 新建 / 导入"
            } else {
                "+ New / Import"
            },
            p.sizes.control_h,
            kind,
            p,
            |s| {
                if cfg!(rclash_desktop) {
                    s.profile_create_open = !s.profile_create_open;
                } else {
                    s.create_local_profile();
                }
            },
        ))
    }

    fn profiles_create_bar(&self) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let lib = &s.profiles;
        let mut bar = row()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(
                button::<Client>(
                    "new-local-profile",
                    None,
                    t.profiles_new_local,
                    p.sizes.control_h,
                    ButtonKind::Secondary,
                    p,
                    Client::create_local_profile,
                )
                .disabled(lib.busy),
            );
        if matches!(lib.task, Some(PendingTask::Import)) {
            bar = bar.child(ui::loading_button_base(
                "profiles-import-busy",
                &icons::LOADER,
                t.profiles_importing,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
            ));
        } else {
            #[cfg(rclash_desktop)]
            for &(name, ref dir) in IMPORT_SOURCES.iter() {
                let source = dir.clone();
                let title = t.profiles_import_from.replace("{}", name);
                let kind = if !lib.narrow.get() && lib.index.profiles.is_empty() {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                };
                bar = bar.child(
                    button::<Client>(
                        format!("import-{name}"),
                        Some(&icons::DOWNLOAD),
                        title,
                        p.sizes.control_h,
                        kind,
                        p,
                        move |s| s.import_profiles_from(source.clone()),
                    )
                    .disabled(lib.busy)
                    .help(dir.display().to_string()),
                );
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            {
                let title = t.profiles_import_dir;
                bar = bar.child(
                    press_feel(button_base(
                        "profiles-import-folder",
                        None,
                        title,
                        p.sizes.control_h,
                        ButtonKind::Secondary,
                        p,
                    ))
                    .disabled(lib.busy)
                    .on_press(move |s: &mut Client, tx: &mut rune::Tx| {
                        let options = rune::FileDialogOptions {
                            title: title.into(),
                            ..Default::default()
                        };
                        tx.open_folder(options, |s: &mut Client, result, _| match result {
                            Ok(Some(folder)) => s.import_profiles_from(folder),
                            Err(error) => s.profiles.error = Some(error.to_string()),
                            _ => {}
                        });
                    }),
                );
            }
        }
        bar
    }

    fn subscription_modes(
        &self,
        group: &'static str,
        keys: [&'static str; 3],
        selected: SubscriptionProxyMode,
        fill: bool,
        select: fn(&mut Client, SubscriptionProxyMode),
    ) -> El {
        let t = self.strings;
        let [auto, direct, via] = keys;
        segmented(
            group,
            selected,
            [
                (
                    auto,
                    SubscriptionProxyMode::AutoFallback,
                    t.profiles_sub_proxy_auto,
                ),
                (
                    direct,
                    SubscriptionProxyMode::Direct,
                    t.profiles_sub_proxy_direct,
                ),
                (
                    via,
                    SubscriptionProxyMode::ViaProxy,
                    t.profiles_sub_proxy_via,
                ),
            ],
            fill,
            self.palette,
            select,
        )
    }

    fn add_subscription_card(&self, card_px: f32, narrow: bool) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let lib = &s.profiles;
        let zh = s.preferences.effective_locale() == SupportedLocale::ZhCn;
        let adding = matches!(lib.task, Some(PendingTask::AddSubscription));
        let sub_url = self
            .input(&lib.url, "subscription-url", t.profiles_sub_url_placeholder)
            .min_w(200.0)
            .on_edit(|s: &mut Client| &mut s.profiles.url);
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let sub_url = sub_url.disabled(adding);
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let sub_url = row()
            .items_center()
            .gap(tk::GAP_INLINE)
            .grow(1.)
            .shrink()
            .min_w(0.)
            .child(sub_url.min_w(0.).flex_basis(0.))
            .child(
                icon_button(
                    "scan-subscription",
                    &icons::SCAN,
                    if zh {
                        "扫码并添加订阅"
                    } else {
                        "Scan and add subscription"
                    },
                    p.sizes.control_h,
                    p.sizes.sidebar_nav_icon,
                    p.selection_text(),
                    p,
                )
                .on_press(Client::scan_subscription)
                .disabled(lib.busy || !s.can_manage_profiles()),
            );
        let advanced_btn = button::<Client>(
            "subscription-advanced",
            None,
            if zh { "高级设置" } else { "Advanced" },
            p.sizes.control_h,
            if lib.add_advanced {
                ButtonKind::Tinted
            } else {
                ButtonKind::Secondary
            },
            p,
            |s| {
                s.profiles.add_advanced = !s.profiles.add_advanced;
            },
        );
        #[cfg(target_os = "android")]
        let advanced_btn = if adding {
            button::<Client>(
                "cancel-subscription-add",
                None,
                t.cancel,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                |s| {
                    if let Some(cancel) = s.profiles.cancel_add.take() {
                        let _ = cancel.send(());
                    }
                },
            )
        } else {
            advanced_btn
        };
        let add_btn = if adding {
            ui::loading_button_base(
                "add-subscription-btn",
                &icons::LOADER,
                if cfg!(any(target_os = "android", target_os = "ios")) {
                    if zh {
                        "正在获取订阅…"
                    } else {
                        "Fetching…"
                    }
                } else {
                    t.profiles_sub_add
                },
                p.sizes.control_h,
                ButtonKind::Primary,
                p,
            )
        } else {
            let btn = button::<Client>(
                "add-subscription-btn",
                Some(&icons::PLUS),
                t.profiles_sub_add,
                p.sizes.control_h,
                ButtonKind::Primary,
                p,
                Client::add_subscription,
            );
            if lib.busy || !s.can_add_profiles() {
                btn.disabled(true).opacity(0.5)
            } else {
                btn
            }
        };
        let actions = row()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap(tk::GAP_COMPACT);
        let mut add_bar = card(p).px(card_px).py(tk::ROW_PY).gap(tk::GAP_COMPACT);
        if narrow {
            add_bar = add_bar
                .child(sub_url.w_full())
                .child(actions.child(advanced_btn).child(add_btn.grow(1.)));
        } else {
            add_bar = add_bar.child(actions.child(sub_url).child(advanced_btn).child(add_btn));
        }
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if let Some((_, origin)) = lib
            .scanned_origin
            .as_ref()
            .filter(|(revision, _)| *revision == lib.url.content_revision())
        {
            add_bar = add_bar.child(
                label(
                    origin.clone(),
                    p.sizes.text_small,
                    500.,
                    color(p.text_muted),
                )
                .w_full()
                .wrap(),
            );
        }
        #[cfg(target_os = "android")]
        if lib.dns_retry == Some(lib.url_revision())
            && lib.error.is_some()
            && lib
                .add_mode
                .unwrap_or(s.preferences.subscription_proxy_mode)
                != SubscriptionProxyMode::ViaProxy
            && !lib.busy
            && s.can_manage_profiles()
        {
            add_bar = add_bar
                .child(
                    button::<Client>(
                        "subscription-dns-retry",
                        None,
                        if zh {
                            "用阿里公共 DNS 重试一次"
                        } else {
                            "Retry once with AliDNS"
                        },
                        p.sizes.control_h,
                        ButtonKind::Tinted,
                        p,
                        |s| {
                            if s.profiles.dns_retry == Some(s.profiles.url_revision()) {
                                let request = s.subscription_draft().retry_with_encrypted_dns();
                                s.change_profiles(Change::Download(request));
                            }
                        },
                    )
                    .w_full(),
                )
                .child(
                    label(
                        if zh {
                            "仅向阿里公共 DNS 发送域名，查询不包含链接路径和令牌。"
                        } else {
                            "Only the hostname is sent to AliDNS, never the full URL or token."
                        },
                        p.sizes.text_small,
                        400.,
                        color(p.text_muted),
                    )
                    .w_full()
                    .wrap(),
                );
        }
        if lib.add_advanced {
            let sub_name = self
                .input(
                    &lib.name,
                    "subscription-name",
                    t.profiles_sub_name_placeholder,
                )
                .min_w(130.0)
                .max_w(220.0)
                .on_edit(|s: &mut Client| &mut s.profiles.name);
            let sub_modes = self.subscription_modes(
                "seg-sub-proxy-mode",
                ["sub-mode-auto", "sub-mode-direct", "sub-mode-via"],
                lib.add_mode
                    .unwrap_or(s.preferences.subscription_proxy_mode),
                narrow,
                |s, mode| s.profiles.add_mode = Some(mode),
            );
            add_bar = add_bar.child(
                row()
                    .key("profiles-sub-advanced")
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap(tk::GAP_COMPACT)
                    .child(self.subscription_agent(
                        ("add-agent-picker", "subscription-agent"),
                        &lib.add_agent,
                        |s| &mut s.profiles.add_agent,
                    ))
                    .child(sub_name)
                    .child(sub_modes),
            );
        }
        if narrow {
            add_bar = add_bar
                .child(el().w_full().h(1.).fill(p.hairline()))
                .child(self.profiles_create_bar());
        }
        add_bar
    }

    pub(super) fn managed_profiles(&self, width: f32, available: f32, narrow: bool) -> El {
        let t = self.strings;
        let p = self.palette;
        let s = self.client;
        let lib = &s.profiles;
        let zh = s.preferences.effective_locale() == rclash_core::config::SupportedLocale::ZhCn;
        let can_edit = s.local.can_edit();
        let can_activate = s.local.can_activate();
        let split = width >= tk::PROFILES_SPLIT_W;
        let list_width = (width * 0.34).clamp(tk::PROFILE_LIST_MIN_W, tk::PROFILE_LIST_MAX_W);
        let card_px = if narrow {
            tk::NARROW_CARD_PX
        } else {
            tk::CARD_PX
        };
        let mut body = col().w_full().gap(tk::GAP_CARD);

        let can_create = self.can_create_profile();
        let show_create =
            can_create && (s.profile_create_open || matches!(lib.task, Some(PendingTask::Import)));
        if !narrow {
            let mut create_collapse = col()
                .key("profiles-create-collapse")
                .transition(rune::Transition::none())
                .w_full()
                .animated_height_auto(show_create, motion::REFLOW);
            if show_create {
                create_collapse = create_collapse.child(
                    card(p)
                        .px(card_px)
                        .py(tk::ROW_PY)
                        .child(self.profiles_create_bar()),
                );
            }
            body = body.child(create_collapse);
        }

        if let Some(error) = &lib.error {
            body = body.child(
                card(p).px(card_px).py(tk::ROW_PY).child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(tk::GAP_COMPACT)
                        .child(icon_el(&icons::ALERT_TRIANGLE, 15.0, p.destructive_text()))
                        .child(
                            label(
                                error.clone(),
                                p.sizes.text_body,
                                400.0,
                                p.destructive_text(),
                            )
                            .grow(1.0)
                            .wrap(),
                        ),
                ),
            );
        }
        if lib.locked {
            return body;
        }

        let editing = narrow && lib.workspace_open;
        let empty = lib.index.profiles.is_empty();
        if !narrow || (!editing && can_create && (empty || show_create)) {
            body = body.child(self.add_subscription_card(card_px, narrow));
        }

        #[cfg(rclash_desktop)]
        if !editing && (!narrow || lib.import_report.is_some()) {
            // Collapsible import report banner
            let has_report = lib.import_report.is_some();
            let mut report_container = col()
                .key("profiles-import-report-collapse")
                .transition(rune::Transition::none())
                .w_full()
                .animated_height_auto(has_report, motion::REFLOW);
            if let Some(report) = &lib.import_report {
                let mut banner = card(p).px(card_px).py(tk::ROW_PY).gap(6.0).child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(tk::GAP_COMPACT)
                        .child(label(
                            t.profiles_import_report,
                            p.sizes.text_label,
                            600.0,
                            color(p.text_primary),
                        ))
                        .child(badge(
                            p,
                            format!(
                                "{} {} · {} {} · {} GeoDB",
                                report.imported_profiles.len(),
                                t.profiles_count_label,
                                report.imported_overrides.len(),
                                t.profiles_overrides_label,
                                report.imported_geodb.len()
                            ),
                            color(p.selection_bg()),
                            p.selection_text(),
                        )),
                );
                for warning in &report.warnings {
                    banner = banner.child(
                        label(
                            rclash_core::buffers::redact_secrets(warning),
                            p.sizes.text_small,
                            400.0,
                            color(p.colors.health_reconnecting),
                        )
                        .w_full()
                        .wrap(),
                    );
                }
                if !report.skipped_items.is_empty() {
                    let skipped = report
                        .skipped_items
                        .iter()
                        .map(|item| item.feature.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    banner = banner.child(
                        label(
                            format!("{} {skipped}", t.profiles_import_skipped),
                            p.sizes.text_small,
                            400.0,
                            color(p.colors.health_reconnecting),
                        )
                        .w_full()
                        .wrap(),
                    );
                }
                report_container = report_container.child(banner);
            }
            body = body.child(report_container);
        }

        if !can_edit && !can_activate {
            return body.child(
                card(p).px(card_px).py(tk::ROW_PY).child(
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(tk::GAP_TOOLBAR)
                        .child(label(
                            format!("{} · {}", t.home_local_core, self.local_status()),
                            p.sizes.text_body,
                            400.0,
                            color(p.text_muted),
                        ))
                        .child(self.link(rclash_core::navigation::NavPage::Home)),
                ),
            );
        }

        if narrow && !editing {
            if !empty {
                body = body.child(self.profiles_list_card(can_activate, split, narrow));
            }
            let global = ui::setting_row(
                t.profiles_global_overrides,
                "",
                icon_el(
                    &icons::CHEVRON_RIGHT,
                    p.sizes.sidebar_nav_icon,
                    color(p.text_muted),
                ),
                p,
            )
            .min_h(p.sizes.control_h)
            .key("open-global-overrides")
            .role("button")
            .focusable(true)
            .label(t.profiles_global_overrides)
            .hover_fill(p.control_hover_bg())
            .on_press(|s: &mut Client| {
                s.profiles.workspace_open = true;
                s.profile_section = ProfileSection::GlobalOverrides;
            });
            return body.child(card(p).child(global));
        }
        let selected_profile = lib.selected_profile();
        let selected_profile_id = selected_profile.map(|prof| prof.id.as_str());
        let section = s.profile_section;
        let section_tabs = segmented::<Client, ProfileSection>(
            "profile-section-tabs",
            section,
            [
                (
                    "profile-workspace-file",
                    ProfileSection::File,
                    if zh { "配置文件" } else { "Profile" },
                ),
                (
                    "profile-workspace-local",
                    ProfileSection::LocalOverrides,
                    if narrow && !zh {
                        "Overrides"
                    } else {
                        t.profiles_profile_overrides
                    },
                ),
                (
                    "profile-workspace-global",
                    ProfileSection::GlobalOverrides,
                    if narrow && !zh {
                        "Global"
                    } else {
                        t.profiles_global_overrides
                    },
                ),
            ],
            narrow,
            p,
            |s, next| {
                s.profile_section = next;
                s.ensure_editor_loaded();
            },
        );
        let overrides = match section {
            ProfileSection::File => None,
            ProfileSection::GlobalOverrides => Some(self.override_group_card(
                None,
                t.profiles_global_overrides,
                &lib.index.global_overrides,
                can_edit,
                card_px,
            )),
            ProfileSection::LocalOverrides => selected_profile.map(|prof| {
                self.override_group_card(
                    Some(prof.id.clone()),
                    t.profiles_profile_overrides,
                    &prof.overrides,
                    can_edit,
                    card_px,
                )
            }),
        };
        let editor_visible = lib.editing.as_ref().is_some_and(|target| {
            target.section() == section
                && match target {
                    EditTarget::Profile(id) | EditTarget::Override(Some(id), _) => {
                        selected_profile_id == Some(id.as_str())
                    }
                    EditTarget::Override(None, _) => true,
                }
        });
        let mut section_body = ui::tab_body(
            col()
                .key(format!("profile-section-{section:?}"))
                .w_full()
                .gap(tk::GAP_COMPACT),
        );
        if let Some(group) = overrides {
            section_body = section_body.child(group);
        }
        let scroll_columns = cfg!(windows) && split;
        let column_bar = ScrollBarStyle::native(color(p.text_muted), color(p.text_primary));
        let section_h = (available - p.sizes.control_h - tk::GAP_COMPACT).max(p.sizes.control_h);
        if editor_visible {
            let editor_h = if scroll_columns {
                section_h
            } else if split {
                tk::PROFILE_EDITOR_SPLIT_H
            } else {
                tk::PROFILE_EDITOR_H
            };
            section_body = section_body.child(self.editor_panel(editor_h, card_px));
        } else if section != ProfileSection::GlobalOverrides {
            let prompt_text = match (selected_profile, section) {
                (Some(prof), ProfileSection::File) => prof.name.clone(),
                (Some(_), _) => if zh {
                    "选择或添加一条覆写以开始编辑"
                } else {
                    "Choose or add an override to edit"
                }
                .to_owned(),
                _ => t.profiles_no_profiles.to_owned(),
            };
            let mut open_row = row()
                .w_full()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(tk::GAP_COMPACT)
                .child(
                    label(prompt_text, p.sizes.text_body, 400.0, color(p.text_muted))
                        .flex_basis(0.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_fade(),
                );
            if section == ProfileSection::File {
                if let Some(prof) = selected_profile {
                    let id = prof.id.clone();
                    open_row = open_row.child(button::<Client>(
                        "profile-open-file",
                        None,
                        if zh { "打开编辑器" } else { "Open editor" },
                        p.sizes.control_h,
                        ButtonKind::Secondary,
                        p,
                        move |s| s.begin_profile_edit(id.clone()),
                    ));
                }
            }
            section_body = section_body.child(card(p).px(card_px).py(tk::ROW_PY).child(open_row));
        }
        // The page can scroll past the subscription form. Keep the last row within
        // the viewport so neither the list border nor the tabs can scroll under the header.
        if scroll_columns {
            section_body = section_body
                .max_h(section_h)
                .scroll(rune::ScrollSpec::default())
                // Keep the track for overrides and Diff beside the editor's own thumb.
                .scroll_bar_styled(column_bar.gutter());
        }
        let right_panel = col()
            .w_full()
            .gap(tk::GAP_COMPACT)
            .child(section_tabs)
            .child(section_body);

        if narrow {
            if let Some(profile) =
                selected_profile.filter(|_| section != ProfileSection::GlobalOverrides)
            {
                body = body.child(
                    label(
                        profile.name.clone(),
                        p.sizes.text_label,
                        500.,
                        color(p.text_primary),
                    )
                    .w_full()
                    .wrap(),
                );
            }
            return body.child(right_panel);
        }
        let mut profiles_list_card = self.profiles_list_card(can_activate, split, narrow);
        if scroll_columns {
            profiles_list_card = profiles_list_card
                .key("profile-list-scroll")
                .max_h(available.max(p.sizes.control_h))
                .clip_rounded(p.sizes.radius_card)
                .scroll(rune::ScrollSpec::default())
                .scroll_bar_styled(column_bar.inside());
        }
        let left_panel = if split {
            col().w(list_width).shrink().child(profiles_list_card)
        } else {
            col().w_full().child(profiles_list_card)
        };
        let workspace = if split {
            row()
                .w_full()
                .items_start()
                .gap(tk::GAP_CARD)
                .child(left_panel)
                .child(right_panel.flex_basis(0.0).grow(1.0).min_w(0.0))
        } else {
            col()
                .w_full()
                .gap(tk::GAP_CARD)
                .child(left_panel)
                .child(right_panel.w_full())
        };
        body.child(workspace)
    }

    fn subscription_refresh(&self, id: String, split: bool, narrow: bool) -> El {
        let p = self.palette;
        let t = self.strings;
        let lib = &self.client.profiles;
        let refreshing =
            matches!(&lib.task, Some(PendingTask::RefreshSubscription(target)) if target == &id);
        let key = format!("refresh-{id}");
        let run = move |s: &mut Client| {
            if let Some(request) =
                SubscriptionRequest::refresh(&s.profiles.index, id.clone(), &s.preferences)
            {
                s.change_profiles(Change::Download(request));
            }
        };
        let h = p.sizes.control_h;
        let action = if split || cfg!(any(target_os = "android", target_os = "ios")) {
            if refreshing {
                el().size(h, h).center().child(ui::spinning_icon(
                    key,
                    &icons::REFRESH,
                    p.sizes.text_label,
                    color(p.accent),
                ))
            } else {
                icon_button(
                    key,
                    &icons::REFRESH,
                    t.profiles_sub_refresh,
                    h,
                    p.sizes.text_label,
                    color(p.accent),
                    p,
                )
                .fill(p.control_bg())
                .on_press(run)
            }
        } else {
            let kind = if narrow {
                ButtonKind::Ghost
            } else {
                ButtonKind::Secondary
            };
            ui::loading_button(
                key,
                &icons::REFRESH,
                &icons::LOADER,
                t.profiles_sub_refresh,
                h,
                kind,
                refreshing,
                p,
                run,
            )
            .px(if narrow {
                tk::GAP_INLINE
            } else {
                tk::CONTROL_PX
            })
        };
        action
            .help(t.profiles_sub_refresh_tip)
            .disabled(lib.busy)
            .opacity(if lib.busy && !refreshing { 0.5 } else { 1. })
    }

    fn schedule_controls(&self, prof: &Profile, narrow: bool) -> Option<El> {
        let labels = schedule::labels(prof, self.client.preferences.effective_locale())?;
        let p = self.palette;
        let ctrl = |key: &str, title: &'static str, change| {
            let id = prof.id.clone();
            button::<Client>(
                format!("{key}-sched-{id}"),
                None,
                title,
                if narrow { p.sizes.control_h } else { 24. },
                ButtonKind::Secondary,
                p,
                move |s| s.change_profiles(Change::Schedule(id.clone(), change)),
            )
            .disabled(self.client.profiles.busy)
        };
        Some(
            col()
                .w_full()
                .gap(tk::TITLE_GAP)
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(tk::GAP_COMPACT)
                        .child(ctrl("toggle", labels.toggle, ScheduleChange::Toggle))
                        .child(ctrl("cycle", labels.cycle, ScheduleChange::Cycle)),
                )
                .child(
                    label(
                        labels.details,
                        p.sizes.text_small,
                        400.,
                        color(p.text_muted),
                    )
                    .w_full()
                    .wrap(),
                ),
        )
    }

    fn profiles_list_card(&self, can_activate: bool, split: bool, narrow: bool) -> El {
        let p = self.palette;
        let t = self.strings;
        let s = self.client;
        let lib = &s.profiles;
        let can_manage = s.can_manage_profiles();
        let action_h = if narrow { p.sizes.control_h } else { 26. };
        let active_id = lib
            .index
            .active_profile_or_first()
            .map(|prof| prof.id.as_str());
        let selected_id = lib.selected_profile().map(|prof| prof.id.as_str());
        let zh = s.preferences.effective_locale() == SupportedLocale::ZhCn;
        let mut list = if narrow {
            col().w_full().gap(tk::GAP_CARD)
        } else {
            card(p).padding(tk::GAP_COMPACT).gap(tk::GAP_COMPACT)
        };
        if lib.index.profiles.is_empty() {
            return list.child(
                label(
                    t.profiles_no_profiles,
                    p.sizes.text_body,
                    400.0,
                    color(p.text_muted),
                )
                .w_full()
                .wrap(),
            );
        }
        for prof in &lib.index.profiles {
            let id = prof.id.clone();
            let is_active = active_id == Some(prof.id.as_str());
            let can_delete = if is_active {
                s.local.can_edit()
            } else {
                can_manage
            };
            let is_selected = selected_id == Some(prof.id.as_str());
            let is_sub = matches!(prof.kind, ProfileKind::Subscription { .. });
            let status_btn = if is_active {
                badge(
                    p,
                    t.profiles_active_badge,
                    color(p.selection_bg()),
                    p.selection_text(),
                )
            } else if can_activate && !lib.busy {
                let target = id.clone();
                button::<Client>(
                    format!("activate-prof-{id}"),
                    None,
                    t.profiles_activate,
                    if narrow { p.sizes.control_h } else { 20. },
                    ButtonKind::Tinted,
                    p,
                    move |s| s.change_profiles(Change::Activate(target.clone())),
                )
                .px(tk::TITLE_GAP)
            } else {
                el()
            };

            let name = label(
                prof.name.clone(),
                p.sizes.text_label,
                500.0,
                color(p.text_primary),
            );
            let mut actions = row()
                .w_full()
                .items_center()
                .justify_between()
                .gap(tk::TITLE_GAP);
            let heading = if narrow {
                actions = actions.flex_wrap();
                Some(
                    row()
                        .w_full()
                        .items_center()
                        .gap(tk::GAP_COMPACT)
                        .child(name.flex_basis(0.).grow(1.).min_w(0.).wrap())
                        .child(status_btn),
                )
            } else if split {
                actions = actions.flex_wrap().child(status_btn);
                Some(name.w_full().wrap())
            } else {
                actions = actions
                    .child(name.flex_basis(0.).grow(1.).min_w(0.).truncate_fade())
                    .child(status_btn);
                None
            };

            if is_sub && can_activate {
                actions = actions.child(self.subscription_refresh(id.clone(), split, narrow));
            }

            if narrow {
                let target = id.clone();
                actions = actions.child(
                    button::<Client>(
                        format!("edit-prof-{id}"),
                        Some(&icons::FILE_TEXT),
                        if zh { "编辑配置" } else { "Edit" },
                        p.sizes.control_h,
                        ButtonKind::Ghost,
                        p,
                        move |s| s.open_profile_workspace(target.clone()),
                    )
                    .px(tk::GAP_INLINE),
                );
            }

            let draft = lib
                .sub_options
                .as_ref()
                .and_then(|(target, mode)| (target == &id).then_some(*mode));
            if is_sub && (can_manage || (narrow && can_activate)) {
                let target = id.clone();
                let more = if zh { "更多操作" } else { "More actions" };
                let icon = if narrow && draft.is_some() {
                    &icons::CHEVRON_UP
                } else {
                    &icons::MORE
                };
                actions = actions.child(
                    icon_button(
                        format!("sub-more-{id}"),
                        icon,
                        if narrow { more } else { "User-Agent" },
                        p.sizes.control_h,
                        p.sizes.text_label,
                        color(p.text_primary),
                        p,
                    )
                    .on_press(move |s: &mut Client| s.toggle_subscription_options(&target)),
                );
            }

            let delete_button = || {
                let target = id.clone();
                icon_button(
                    format!("delete-prof-{id}"),
                    &icons::TRASH,
                    t.profiles_delete,
                    p.sizes.control_h,
                    p.sizes.text_label,
                    p.destructive_text(),
                    p,
                )
                .on_press(move |s: &mut Client| {
                    s.profiles.confirm = Some(ConfirmDelete::Profile(target.clone()));
                })
                .disabled(lib.busy)
            };
            if can_delete && !(narrow && is_sub) {
                actions = actions.child(delete_button());
            }
            let usage = match &prof.kind {
                ProfileKind::Subscription {
                    userinfo: Some(u), ..
                } => self.subscription_usage(u),
                _ => None,
            };
            let mut item = if narrow {
                card(p)
                    .key(format!("profile-card-{id}"))
                    .transition(rune::Transition::none())
                    .px(tk::NARROW_CARD_PX)
                    .pt(tk::ROW_PY)
                    .pb(tk::GAP_INLINE)
                    .gap(tk::GAP_COMPACT)
                    .children(heading)
                    .children(usage)
                    .child(el().w_full().h(1.).fill(p.hairline()))
                    .child(actions)
            } else {
                let select_id = id.clone();
                col()
                    .key(format!("profile-card-{id}"))
                    .transition(rune::Transition::none())
                    .role("button")
                    .focusable(true)
                    .label(prof.name.clone())
                    .w_full()
                    .padding(tk::GAP_COMPACT)
                    .gap(6.0)
                    .radius(p.sizes.radius)
                    .continuous_corners()
                    .fill(if is_selected {
                        color(p.selection_bg())
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .hover_fill(if is_selected {
                        color(p.selection_bg())
                    } else {
                        p.hover_bg()
                    })
                    .on_press(move |s: &mut Client| s.begin_profile_edit(select_id.clone()))
                    .children(heading)
                    .child(actions)
                    .children(usage)
            };

            if can_activate && (!narrow || draft.is_some()) {
                item = item.children(self.schedule_controls(prof, narrow));
            }
            if let Some(draft) = draft.filter(|_| is_sub && can_manage) {
                let mode_row = self.subscription_modes(
                    "edit-sub-proxy-mode",
                    ["edit-mode-auto", "edit-mode-direct", "edit-mode-via"],
                    draft,
                    narrow || split,
                    |s, mode| {
                        if let Some((_, draft)) = &mut s.profiles.sub_options {
                            *draft = mode;
                        }
                    },
                );
                let save_id = id.clone();
                item = item
                    .child(el().w_full().h(1.0).fill(p.hairline()))
                    .child(mode_row)
                    .child(self.subscription_agent(
                        ("edit-agent-picker", "sub-edit-agent"),
                        &lib.edit_agent,
                        |s| &mut s.profiles.edit_agent,
                    ))
                    .child(
                        row()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .children((narrow && can_delete).then(delete_button))
                            .child(
                                button::<Client>(
                                    format!("save-sub-opts-{id}"),
                                    None,
                                    t.profiles_save,
                                    action_h,
                                    ButtonKind::Primary,
                                    p,
                                    move |s| {
                                        s.save_subscription_options(save_id.clone(), draft);
                                    },
                                )
                                .disabled(lib.busy),
                            ),
                    );
            }

            if can_manage && !can_delete && (!is_sub || draft.is_some() || !narrow) {
                item = item.child(
                    label(
                        if zh {
                            "正在使用此配置。删除前请先切换配置或断开 VPN。"
                        } else {
                            "Switch profiles or disconnect the VPN before deleting this profile."
                        },
                        p.sizes.text_small,
                        400.,
                        color(p.text_muted),
                    )
                    .w_full()
                    .wrap(),
                );
            }

            if can_delete
                && matches!(&lib.confirm, Some(ConfirmDelete::Profile(target)) if target == &id)
            {
                let target = id.clone();
                item = item
                    .child(el().w_full().h(1.0).fill(p.hairline()))
                    .child(
                        label(
                            t.profiles_delete_confirm.replace("{name}", &prof.name),
                            p.sizes.text_body,
                            500.0,
                            color(p.text_primary),
                        )
                        .w_full()
                        .wrap(),
                    )
                    .child(
                        label(
                            t.profiles_delete_detail,
                            p.sizes.text_small,
                            400.0,
                            color(p.text_muted),
                        )
                        .w_full()
                        .wrap(),
                    )
                    .child(
                        row()
                            .gap(tk::GAP_COMPACT)
                            .child(button::<Client>(
                                format!("cancel-del-prof-{id}"),
                                None,
                                t.cancel,
                                action_h,
                                ButtonKind::Secondary,
                                p,
                                |s| s.profiles.confirm = None,
                            ))
                            .child(button::<Client>(
                                format!("confirm-del-prof-{id}"),
                                Some(&icons::TRASH),
                                t.profiles_delete,
                                action_h,
                                ButtonKind::Danger,
                                p,
                                move |s| s.change_profiles(Change::Delete(target.clone())),
                            )),
                    );
            }

            list = list.child(item);
        }
        list
    }

    fn override_group_card(
        &self,
        profile_id: Option<String>,
        title: &'static str,
        overrides: &[Override],
        can_edit: bool,
        card_px: f32,
    ) -> El {
        let p = self.palette;
        let t = self.strings;
        let lib = &self.client.profiles;
        let action_h = if lib.narrow.get() {
            p.sizes.control_h
        } else {
            26.
        };
        let prefix = if profile_id.is_some() {
            "prof"
        } else {
            "global"
        };
        let pid_yaml = profile_id.clone();
        let pid_js = profile_id.clone();
        let mut panel = card(p).px(card_px).py(tk::ROW_PY).gap(8.0).child(label(
            title,
            p.sizes.text_body,
            500.0,
            color(p.text_muted),
        ));
        if can_edit {
            panel = panel.child(
                row()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap(6.0)
                    .child(button::<Client>(
                        format!("add-yaml-{prefix}"),
                        None,
                        t.profiles_add_yaml_merge,
                        p.sizes.control_h,
                        ButtonKind::Secondary,
                        p,
                        move |s| s.add_override(pid_yaml.clone(), OverrideKind::YamlMerge),
                    ))
                    .child(button::<Client>(
                        format!("add-js-{prefix}"),
                        None,
                        t.profiles_add_js_script,
                        p.sizes.control_h,
                        ButtonKind::Secondary,
                        p,
                        move |s| s.add_override(pid_js.clone(), OverrideKind::JsScript),
                    )),
            );
        }
        for ov in overrides {
            let oid = ov.id.clone();
            let target = EditTarget::Override(profile_id.clone(), oid.clone());
            let selected = lib.editing.as_ref() == Some(&target);
            let kind_badge = match ov.kind {
                OverrideKind::YamlMerge => "YAML",
                OverrideKind::JsScript => "JS",
            };
            let open_pid = profile_id.clone();
            let open_id = oid.clone();
            let tog_pid = profile_id.clone();
            let tog_id = oid.clone();
            let del_pid = profile_id.clone();
            let del_id = oid.clone();
            let mut item = row()
                .key(format!("ov-row-{prefix}-{}", ov.file_name))
                .transition(rune::Transition::none())
                .role("button")
                .focusable(true)
                .label(ov.name.clone())
                .help(ov.name.clone())
                .w_full()
                .padding(tk::TITLE_GAP)
                .gap(tk::TITLE_GAP)
                .items_center()
                .radius(p.sizes.radius_inner)
                .continuous_corners()
                .fill(if selected {
                    color(p.selection_bg())
                } else {
                    p.control_bg()
                })
                .hover_fill(if selected {
                    color(p.selection_bg())
                } else {
                    p.control_hover_bg()
                })
                .press_scale(0.99)
                .press_motion(
                    rune::Curve::tween(0.07, rune::Easing::EASE_OUT),
                    motion::SNAP,
                )
                .on_press(move |s: &mut Client| {
                    s.begin_override_edit(open_pid.clone(), open_id.clone())
                })
                .child(badge(p, kind_badge, color(p.surface), color(p.text_muted)))
                .child(
                    label(
                        ov.name.clone(),
                        p.sizes.text_body,
                        400.0,
                        color(p.text_primary),
                    )
                    .flex_basis(0.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate_fade(),
                );
            if can_edit {
                item = item
                    .child(switch::<Client>(
                        format!("tog-ov-{prefix}-{}", ov.file_name),
                        ov.enabled,
                        &ov.name,
                        p,
                        move |s| s.toggle_override(tog_pid.clone(), tog_id.clone()),
                    ))
                    .child(button::<Client>(
                        format!("del-ov-{prefix}-{}", ov.file_name),
                        None,
                        t.profiles_delete,
                        p.sizes.control_h,
                        ButtonKind::Secondary,
                        p,
                        move |s| {
                            s.profiles.confirm =
                                Some(ConfirmDelete::Override(del_pid.clone(), del_id.clone()));
                        },
                    ));
            }
            panel = panel.child(item);

            if !SCRIPTS_SUPPORTED && ov.enabled && ov.kind == OverrideKind::JsScript && can_edit {
                let dis_pid = profile_id.clone();
                let dis_id = oid.clone();
                panel = panel.child(button::<Client>(
                    format!("disable-script-{prefix}-{oid}"),
                    None,
                    t.profiles_disable_script,
                    action_h,
                    ButtonKind::Danger,
                    p,
                    move |s| {
                        s.change_profiles(Change::DisableScript(dis_pid.clone(), dis_id.clone()))
                    },
                ));
            }

            if matches!(
                &lib.confirm,
                Some(ConfirmDelete::Override(pid, target_id))
                    if pid == &profile_id && target_id == &oid
            ) {
                let c_pid = profile_id.clone();
                let c_id = oid.clone();
                panel = panel.child(
                    row()
                        .w_full()
                        .justify_end()
                        .gap(tk::GAP_COMPACT)
                        .child(button::<Client>(
                            format!("cancel-del-ov-{prefix}-{oid}"),
                            None,
                            t.cancel,
                            action_h,
                            ButtonKind::Secondary,
                            p,
                            |s| s.profiles.confirm = None,
                        ))
                        .child(button::<Client>(
                            format!("confirm-del-ov-{prefix}-{oid}"),
                            Some(&icons::TRASH),
                            t.profiles_delete,
                            action_h,
                            ButtonKind::Danger,
                            p,
                            move |s| s.delete_override(c_pid.clone(), c_id.clone()),
                        )),
                );
            }
        }
        panel
    }

    fn editor_panel(&self, editor_h: f32, card_px: f32) -> El {
        let p = self.palette;
        let t = self.strings;
        let lib = &self.client.profiles;
        let lang_badge = if lib.editing_is_js() { "JS" } else { "YAML" };
        let narrow = lib.narrow.get();
        let h = p.sizes.control_h;
        let tool = |key: &'static str,
                    glyph: &'static rune::Icon,
                    title: &'static str,
                    kind,
                    run: fn(&mut Client)| {
            if narrow {
                icon_button(
                    key,
                    glyph,
                    title,
                    h,
                    p.sizes.text_label,
                    color(p.text_primary),
                    p,
                )
                .on_press(run)
            } else {
                button(key, None, title, h, kind, p, run)
            }
        };
        let save = button(
            "save-editor-btn",
            None,
            t.profiles_save,
            h,
            if narrow && lib.yaml_dirty {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            },
            p,
            Client::save_profile_edit,
        );
        let diff_title = if lib.show_diff {
            t.profiles_hide_diff
        } else {
            t.profiles_preview_diff
        };
        let mut toolbar_actions = row()
            .w_full()
            .px(tk::GAP_TOOLBAR)
            .py(tk::GAP_COMPACT)
            .flex_wrap()
            .items_center()
            .gap(if narrow {
                tk::GAP_INLINE
            } else {
                tk::GAP_COMPACT
            })
            .border_sides([0.0, 0.0, 1.0, 0.0], p.hairline())
            .child(badge(p, lang_badge, p.control_bg(), color(p.text_muted)))
            .child(if self.client.can_save_profile_edit() {
                save
            } else {
                save.disabled(true).opacity(0.5)
            })
            .child(
                tool(
                    "run-pipeline-btn",
                    &icons::PLAY,
                    t.profiles_run_pipeline,
                    ButtonKind::Primary,
                    Client::run_override_pipeline,
                )
                .help(t.profiles_run_pipeline_tip),
            )
            .child(
                button(
                    "toggle-diff-btn",
                    None,
                    if narrow { "Diff" } else { diff_title },
                    h,
                    if narrow && lib.show_diff {
                        ButtonKind::Tinted
                    } else {
                        ButtonKind::Secondary
                    },
                    p,
                    Client::toggle_diff_preview,
                )
                .px(if narrow {
                    tk::GAP_COMPACT
                } else {
                    tk::CONTROL_PX
                })
                .label(diff_title)
                .help(t.profiles_preview_diff_tip),
            );
        if narrow {
            toolbar_actions = toolbar_actions.justify_between();
        }
        #[cfg(rclash_desktop)]
        let toolbar_actions = toolbar_actions.child(
            tool(
                "open-external-editor-btn",
                &icons::ARROW_UP_RIGHT,
                t.profiles_open_external,
                ButtonKind::Secondary,
                |s| s.open_editing_in_external_editor(),
            )
            .help(t.profiles_open_external_tip),
        );
        let field = text_input(&lib.yaml, TextStyle::new(p.sizes.text_body, 400.0).mono())
            .key("profile-editor")
            .on_unmount_any(ui::trim_unmounted_view)
            .transition(rune::Transition::none())
            .w_full()
            .grow(1.)
            .label(lang_badge)
            .placeholder(lang_badge, color(p.text_muted))
            .return_inserts_newline(true)
            .color(color(p.text_primary))
            .fill(color(p.surface))
            .padding(tk::GAP_TOOLBAR)
            .focus_border(color(p.accent))
            .on_edit(|s: &mut Client| {
                s.profiles.yaml_dirty = true;
                &mut s.profiles.yaml
            });
        // The viewport owns the height constraint. The field needs its full
        // wrapped height for caret reveal and drag selection across the edge.
        let viewport = col()
            .key(format!("profile-editor-scroll-{}", lib.yaml.model_id()))
            .w_full()
            .flex_basis(0.)
            .grow(1.)
            .min_h(0.)
            .scroll(rune::ScrollSpec::default())
            .child(field);
        let scrollbar = ScrollBarStyle::native(color(p.text_muted), color(p.text_primary)).inside();
        let scrollbar = if cfg!(windows) {
            scrollbar.always_visible()
        } else {
            scrollbar
        };
        let editor_card = card(p)
            .h(editor_h)
            .clip_rounded(p.sizes.radius_card)
            .child(toolbar_actions)
            .child(scrollbar.fill_viewport(viewport));

        let mut panel = col().w_full().child(editor_card);
        if let Some((ok, message)) = &lib.pipeline_notice {
            panel = panel.child(
                card(p).mt(tk::GAP_CARD).px(card_px).py(tk::ROW_PY).child(
                    label(
                        message.clone(),
                        p.sizes.text_small,
                        500.0,
                        if *ok {
                            p.selection_text()
                        } else {
                            p.destructive_text()
                        },
                    )
                    .w_full()
                    .wrap(),
                ),
            );
        }
        let show_diff = lib.show_diff && self.client.diff_preview.is_some();
        let mut diff_container = col()
            .key("profiles-diff-collapse")
            .transition(rune::Transition::none())
            .w_full()
            .animated_height_auto(show_diff, motion::REFLOW);
        if show_diff {
            diff_container = diff_container.child(self.diff_preview().mt(tk::GAP_CARD));
        }
        panel.child(diff_container)
    }

    fn diff_preview(&self) -> El {
        let Some(diff) = self.client.diff_preview.as_ref() else {
            return el();
        };
        let p = self.palette;
        let mut panel = card(p)
            .padding(tk::CARD_PX)
            .gap(8.0)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(label(
                        self.strings.profiles_preview_diff,
                        p.sizes.text_label,
                        600.0,
                        color(p.text_primary),
                    ))
                    .child(mono_label(
                        diff.summary.clone(),
                        p.sizes.text_small,
                        500.0,
                        color(p.text_muted),
                    )),
            )
            .child(
                col()
                    .w_full()
                    .max_h(260.0)
                    .padding(10.0)
                    .radius(p.sizes.radius)
                    .fill(color(p.code_bg))
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(
                        text(diff.patch.clone())
                            .on_unmount_any(ui::trim_unmounted_view)
                            .w_full()
                            .wrap()
                            .font(TextStyle::new(p.sizes.text_small, 400.0).mono())
                            .color(color(p.text_primary)),
                    ),
            );
        if diff.truncated {
            panel = panel.child(
                label(
                    self.strings.profiles_diff_truncated,
                    p.sizes.text_small,
                    400.0,
                    color(p.colors.health_reconnecting),
                )
                .w_full(),
            );
        }
        panel
    }
}
