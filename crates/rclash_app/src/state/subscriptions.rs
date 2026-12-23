use super::*;
use rclash_backend::profile_sync::SubscriptionRequest;

impl AppStore {
    pub fn add_subscription(
        &mut self,
        name: String,
        url: String,
        proxy_mode: SubscriptionProxyMode,
        cx: &mut Context<Self>,
    ) {
        let url = url.trim();
        if url.is_empty() || self.subscription_task.is_some() {
            return;
        }
        self.preferences.subscription_proxy_mode = proxy_mode;
        self.save_preferences();
        self.fetch_subscription(SubscriptionRequest::add(name, url, &self.preferences), cx);
    }

    pub fn refresh_subscription(&mut self, profile_id: String, cx: &mut Context<Self>) {
        if let Some(request) =
            SubscriptionRequest::refresh(&self.profile_index, profile_id, &self.preferences)
        {
            self.fetch_subscription(request, cx);
        }
    }

    fn fetch_subscription(&mut self, request: SubscriptionRequest, cx: &mut Context<Self>) {
        if self.importing_profiles || self.activating_profile || self.subscription_task.is_some() {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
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
                        store.apply_profile(Some(candidate.index.clone()), Some(candidate), cx);
                        return Ok(None);
                    }
                    let changed = candidate.changed;
                    candidate
                        .publish(&disk, &mut store.profile_index)
                        .map(|id| changed.then_some(id))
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
                    Err(err) => store.last_error = Some(err.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
