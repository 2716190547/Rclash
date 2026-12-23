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
                    download.publish(
                        &ProfileStore::new(store.paths.clone()),
                        &mut store.profile_index,
                    )
                });
                match saved {
                    Ok(id) if matches!(task, SubscriptionTask::Add(_)) => {
                        store.profiles_tab = ProfilesTab::Managed;
                        store.select_profile(id, cx);
                    }
                    Ok(id) => {
                        if store.editing_target.as_ref() == Some(&EditorTarget::Profile(id.clone()))
                        {
                            store.open_editor_target(EditorTarget::Profile(id.clone()), cx);
                        }
                        if store.profile_index.active_profile_id.as_ref() == Some(&id)
                            && store.session.capabilities.is_managed
                        {
                            store.reload_managed_core_config(cx);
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
