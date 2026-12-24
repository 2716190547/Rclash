use super::*;
use rclash_backend::profile_sync::schedule::{self, ScheduleChange};
use rclash_backend::profile_sync::SubscriptionRequest;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RefreshIntent {
    Scheduled,
    Manual,
    Reactivate,
}

impl AppStore {
    pub fn start_subscription_updates(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            if this
                .update(cx, |store, cx| {
                    if store.subscription_task.is_some()
                        || store.activating_profile
                        || store.importing_profiles
                        || store.reload_running
                        || store.managed_stopping
                        || store.tun_busy
                        || store.managed_core_status.as_deref() == Some("Starting...")
                    {
                        return;
                    }
                    let skip = match &store.editing_target {
                        Some(EditorTarget::Profile(id))
                            if store.window_open && store.nav_page == NavPage::Profiles =>
                        {
                            Some(id.as_str())
                        }
                        _ => None,
                    };
                    if let Some(id) = schedule::due(&store.profile_index, schedule::now(), skip) {
                        if let Some(request) = SubscriptionRequest::refresh(
                            &store.profile_index,
                            id,
                            &store.preferences,
                        ) {
                            store.fetch_subscription(request, RefreshIntent::Scheduled, cx);
                        }
                    } else if store.window_open && store.nav_page == NavPage::Profiles {
                        cx.notify();
                    }
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
    }

    pub fn change_subscription_schedule(
        &mut self,
        id: &str,
        change: ScheduleChange,
        cx: &mut Context<Self>,
    ) {
        if self.activating_profile
            || self.importing_profiles
            || self.subscription_task.is_some()
            || self.reload_running
        {
            return;
        }
        if let Err(error) = change.save(
            &ProfileStore::new(self.paths.clone()),
            &mut self.profile_index,
            id,
        ) {
            self.last_error = Some(error.to_string());
        }
        cx.notify();
    }

    pub(super) fn subscription_failed(&mut self, id: &str) {
        let _ = ScheduleChange::Failed(schedule::now()).save(
            &ProfileStore::new(self.paths.clone()),
            &mut self.profile_index,
            id,
        );
    }
    pub fn add_subscription(
        &mut self,
        name: String,
        url: String,
        proxy_mode: SubscriptionProxyMode,
        user_agent: String,
        cx: &mut Context<Self>,
    ) {
        let url = url.trim();
        if url.is_empty() || self.subscription_task.is_some() {
            return;
        }
        self.preferences.subscription_proxy_mode = proxy_mode;
        self.save_preferences();
        self.fetch_subscription(
            SubscriptionRequest::add(name, url, &self.preferences)
                .with_options(proxy_mode, &user_agent),
            RefreshIntent::Manual,
            cx,
        );
    }

    pub fn refresh_subscription(&mut self, profile_id: String, cx: &mut Context<Self>) {
        if let Some(request) =
            SubscriptionRequest::refresh(&self.profile_index, profile_id, &self.preferences)
        {
            self.fetch_subscription(request, RefreshIntent::Manual, cx);
        }
    }

    pub fn reactivate_subscription(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(request) =
            SubscriptionRequest::refresh(&self.profile_index, id, &self.preferences)
        {
            self.fetch_subscription(request, RefreshIntent::Reactivate, cx);
        }
    }

    fn fetch_subscription(
        &mut self,
        request: SubscriptionRequest,
        intent: RefreshIntent,
        cx: &mut Context<Self>,
    ) {
        if self.importing_profiles || self.activating_profile || self.subscription_task.is_some() {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let background = intent == RefreshIntent::Scheduled;
        if !background {
            self.last_error = None;
        }
        self.subscription_task = Some(request.task.clone());
        cx.notify();
        let revision = self.editing_revision;
        let epoch = self.session.epoch;
        let download = bridge.spawn(request.with_proxy(self.local_proxy_addr()).download(None));
        cx.spawn(async move |this, cx| {
            let result = download
                .await
                .unwrap_or_else(|err| Err(CoreError::Transport(err.to_string())));
            let _ = this.update(cx, |store, cx| {
                let Some(task) = store.subscription_task.take() else {
                    return;
                };
                let saved = result.and_then(|download| {
                    let disk = ProfileStore::new(store.paths.clone());
                    if matches!(task, SubscriptionTask::Add(_)) {
                        return download.publish(&disk, &mut store.profile_index).map(Some);
                    }
                    if revision != store.editing_revision
                        || epoch != store.session.epoch
                        || store.reload_running
                        || store.managed_stopping
                        || store.tun_busy
                        || store.managed_core_status.as_deref() == Some("Starting...")
                    {
                        return Err(CoreError::Validation(
                            "Profile or session changed during download".into(),
                        ));
                    }
                    let candidate = download.candidate(&disk, &store.profile_index)?;
                    let active = store
                        .profile_index
                        .active_profile_or_first()
                        .is_some_and(|profile| profile.id == candidate.id);
                    if candidate.changed && active && store.managed_backend.is_some() {
                        if !store.session.capabilities.can_manage_profiles {
                            return Err(CoreError::Validation("Managed host unavailable".into()));
                        }
                        store.apply_profile(
                            Some(candidate.index.clone()),
                            Some(candidate),
                            background,
                            cx,
                        );
                        return Ok(None);
                    }
                    let changed = candidate.changed;
                    let id = candidate.publish(&disk, &mut store.profile_index)?;
                    // Only the reactivation hotkey asks for a reload even when
                    // the provider returned identical bytes. Keep editor drafts.
                    if intent == RefreshIntent::Reactivate
                        && active
                        && !changed
                        && store.managed_backend.is_some()
                        && store.session.capabilities.can_manage_profiles
                    {
                        store.reload_managed_core_config(cx);
                    }
                    Ok(changed.then_some(id))
                });
                match saved {
                    Ok(None) => (),
                    Ok(Some(id)) if matches!(task, SubscriptionTask::Add(_)) => {
                        store.profiles_tab = ProfilesTab::Managed;
                        store.select_profile(id, cx);
                    }
                    Ok(Some(id)) => {
                        if store.editing_target.as_ref() == Some(&EditorTarget::Profile(id.clone()))
                        {
                            store.open_editor_target(EditorTarget::Profile(id.clone()), cx);
                        }
                    }
                    Err(err) => {
                        if let SubscriptionTask::Refresh(id) = &task {
                            store.subscription_failed(id);
                        }
                        if !background {
                            store.last_error = Some(match err {
                                CoreError::Transport(detail) => detail,
                                other => other.to_string(),
                            });
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
