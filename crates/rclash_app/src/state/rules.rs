use super::*;

impl AppStore {
    pub fn set_rules(&mut self, rules: Vec<RuleEntry>, cx: &mut Context<Self>) {
        self.rules = Arc::new(rules);
        self.filter_rules(false, cx);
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
        let changed = !self.rules_search.trim().eq_ignore_ascii_case(query.trim());
        self.rules_search = query;
        if changed {
            self.filter_rules(true, cx);
        }
    }

    fn filter_rules(&mut self, debounce: bool, cx: &mut Context<Self>) {
        // Dropping the previous task also cancels its timer and result delivery.
        self.rules_query = None;
        if self.rules_search.trim().is_empty() || self.rules.is_empty() {
            self.filtered_rule_indices = None;
            cx.notify();
            return;
        }
        if !debounce {
            // Old indices belong to a different snapshot.
            self.filtered_rule_indices = Some(Arc::default());
            cx.notify();
        }
        let rules = self.rules.clone();
        let query = self.rules_search.clone();
        self.rules_query = Some(cx.spawn(async move |this, cx| {
            if debounce {
                cx.background_executor().timer(Duration::from_millis(SEARCH_DEBOUNCE_MS)).await;
            }
            let indices = cx.background_spawn(async move {
                filter_rules_indices(&rules, &query)
            }).await;
            let _ = this.update(cx, |store, cx| {
                store.rules_query = None;
                store.filtered_rule_indices = Some(Arc::new(indices));
                cx.notify();
            });
        }));
    }
}
