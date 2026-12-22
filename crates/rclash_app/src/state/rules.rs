use super::telemetry::SnapshotRefresh;
use super::*;

/// Keep the catch-all index with its immutable rows, including when the table is reset.
#[derive(Default)]
pub struct RuleSnapshot {
    rows: Box<[RuleEntry]>,
    catch_all: Option<usize>,
}

impl From<Vec<RuleEntry>> for RuleSnapshot {
    fn from(rows: Vec<RuleEntry>) -> Self {
        let catch_all = rows.iter().position(|rule| {
            rule.rule_type.eq_ignore_ascii_case("Match")
                || rule.rule_type.eq_ignore_ascii_case("Final")
        });
        Self {
            rows: rows.into_boxed_slice(),
            catch_all,
        }
    }
}

impl std::ops::Deref for RuleSnapshot {
    type Target = [RuleEntry];

    fn deref(&self) -> &Self::Target {
        &self.rows
    }
}

impl RuleSnapshot {
    pub(super) fn catch_all_target(&self) -> Option<&str> {
        Some(self.rows[self.catch_all?].proxy.as_str())
    }
}

impl AppStore {
    pub fn set_rules(&mut self, rules: impl Into<RuleSnapshot>, cx: &mut Context<Self>) {
        self.rules = Arc::new(rules.into());
        self.filter_rules(false, cx);
    }

    pub fn refreshing_rules(&self) -> bool {
        self.rules_refresh.is_some()
    }

    pub fn refresh_rules_and_providers(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.session.backend.as_ref() else {
            return;
        };
        if !self.window_open
            || self
                .rules_refresh
                .as_mut()
                .is_some_and(|r| r.queue_followup(backend))
        {
            return;
        }
        let Some(bridge) = cx.try_global::<TokioBridge>() else {
            return;
        };
        let source = backend.clone();
        let request = bridge.spawn_cancellable(async move {
            let (rules, providers) = tokio::join!(source.get_rules(), source.get_rule_providers());
            (rules.map(RuleSnapshot::from), providers)
        });
        let task = cx.spawn(async move |this, cx| {
            let result = request.join().await;
            let _ = this.update(cx, |store, cx| {
                let Some(pending) = SnapshotRefresh::finish(
                    &mut store.rules_refresh,
                    store.session.backend.as_ref(),
                ) else {
                    return;
                };
                if let Ok((rules, providers)) = result {
                    if let Ok(rules) = rules {
                        store.set_rules(rules, cx);
                    }
                    if let Ok(providers) = providers {
                        store.rule_providers = providers;
                    }
                }
                if pending {
                    store.refresh_rules_and_providers(cx);
                }
                cx.notify();
            });
        });
        self.rules_refresh = Some(SnapshotRefresh::new(backend, task));
        cx.notify();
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
                cx.background_executor()
                    .timer(Duration::from_millis(SEARCH_DEBOUNCE_MS))
                    .await;
            }
            let indices = cx
                .background_spawn(async move { filter_rules_indices(&rules, &query) })
                .await;
            let _ = this.update(cx, |store, cx| {
                store.rules_query = None;
                store.filtered_rule_indices = Some(Arc::new(indices));
                cx.notify();
            });
        }));
    }
}
