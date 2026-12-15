use super::*;

impl AppStore {
    pub fn set_rules(&mut self, rules: Vec<RuleEntry>, cx: &mut Context<Self>) {
        let filtered = filter_rules_indices(&rules, &self.rules_search);
        self.rules_debounce_handle = None;
        self.rules = Arc::new(rules);
        self.filtered_rule_indices = Arc::new(filtered);
        cx.notify();
    }

    pub fn refresh_rules_and_providers(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        if !self.window_open || self.refreshing_rules {
            return;
        }
        let epoch = (self.telemetry_epoch, self.window_epoch);
        self.refreshing_rules = true;
        cx.notify();
        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let rules = backend.get_rules().await;
            let providers = backend.get_rule_providers().await;
            let _ = tx.send((rules, providers)).await;
        });
        cx.spawn(async move |this, cx| {
            if let Ok((rules_res, prov_res)) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if epoch != (store.telemetry_epoch, store.window_epoch) {
                        return;
                    }
                    store.refreshing_rules = false;
                    if let Ok(rules) = rules_res {
                        store.set_rules(rules, cx);
                    }
                    if let Ok(provs) = prov_res {
                        store.rule_providers = provs;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn refresh_rule_provider(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let epoch = (self.telemetry_epoch, self.window_epoch);
        self.refreshing_rule_providers.insert(name.clone());
        cx.notify();
        let n_c = name.clone();
        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let res = backend.refresh_rule_provider(n_c).await;
            let _ = tx.send(res).await;
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if epoch != (store.telemetry_epoch, store.window_epoch) {
                        return;
                    }
                    store.refreshing_rule_providers.remove(&name);
                    if res.is_ok() {
                        store.refresh_rules_and_providers(cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn set_rules_search(&mut self, query: String, cx: &mut Context<Self>) {
        if self.rules_search == query {
            return;
        }
        self.rules_search = query.clone();
        let rules = self.rules.clone();
        if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
            let source = Arc::downgrade(&rules);
            let expected_query = query.clone();
            let (tx, rx) = async_channel::bounded::<Vec<usize>>(1);
            self.rules_debounce_handle = Some(bridge.spawn_cancellable(async move {
                tokio::time::sleep(Duration::from_millis(SEARCH_DEBOUNCE_MS)).await;
                let indices = tokio::task::spawn_blocking(move || filter_rules_indices(&rules, &query))
                    .await
                    .unwrap_or_default();
                let _ = tx.send(indices).await;
            }));
            cx.spawn(async move |this, cx| {
                if let Ok(indices) = rx.recv().await {
                    let _ = this.update(cx, |store, cx| {
                        if source.as_ptr() != Arc::as_ptr(&store.rules) || store.rules_search != expected_query {
                            return;
                        }
                        store.filtered_rule_indices = Arc::new(indices);
                        cx.notify();
                    });
                }
            })
            .detach();
        } else {
            self.filtered_rule_indices = Arc::new(filter_rules_indices(&rules, &query));
            cx.notify();
        }
    }
}
