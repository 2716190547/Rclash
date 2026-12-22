use super::*;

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
        self.fetch_subscription(
            SubscriptionTask::Add(name),
            url.to_owned(),
            self.preferences.subscription_user_agent.clone(),
            cx,
        );
    }

    pub fn refresh_subscription(&mut self, profile_id: String, cx: &mut Context<Self>) {
        let profile = self
            .profile_index
            .profiles
            .iter()
            .find(|profile| profile.id == profile_id);
        let Some(ProfileKind::Subscription {
            url, user_agent, ..
        }) = profile.map(|profile| &profile.kind)
        else {
            return;
        };
        self.fetch_subscription(
            SubscriptionTask::Refresh(profile_id),
            url.clone(),
            user_agent
                .as_ref()
                .unwrap_or(&self.preferences.subscription_user_agent)
                .clone(),
            cx,
        );
    }

    fn fetch_subscription(
        &mut self,
        task: SubscriptionTask,
        url: String,
        user_agent: String,
        cx: &mut Context<Self>,
    ) {
        if self.importing_profiles || self.subscription_task.is_some() {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let proxy_mode = self.preferences.subscription_proxy_mode;
        let proxy_addr = format!("127.0.0.1:{}", self.preferences.managed_mixed_port);
        self.subscription_task = Some(task);
        cx.notify();

        let download = bridge.spawn(async move {
            let result = SubscriptionFetcher::new()
                .fetch(&url, &user_agent, proxy_mode, Some(&proxy_addr))
                .await?;
            Ok::<_, CoreError>((result, url, user_agent))
        });
        cx.spawn(async move |this, cx| {
            let result = download
                .await
                .unwrap_or_else(|err| Err(CoreError::Transport(err.to_string())));
            let _ = this.update(cx, |store, cx| {
                let Some(task) = store.subscription_task.take() else {
                    return;
                };
                let saved = result.and_then(|(fetched, url, user_agent)| {
                    let files = ProfileStore::new(store.paths.clone());
                    let mut index = store.profile_index.clone();
                    let id = match &task {
                        SubscriptionTask::Add(name) => {
                            fetched
                                .create_profile(&files, &mut index, name, &url, user_agent)?
                                .id
                        }
                        SubscriptionTask::Refresh(id) => {
                            fetched.refresh_profile(&files, &mut index, id, &url)?;
                            id.clone()
                        }
                    };
                    store.profile_index = index;
                    Ok(id)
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
