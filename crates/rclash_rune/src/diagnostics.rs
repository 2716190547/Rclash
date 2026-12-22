use super::Client;
use futures::{stream::BoxStream, StreamExt};
use rclash_backend::{
    batch_logs_stream, streams::connection_samples, ConnectionsTracker, StreamPlan, StreamViewMode,
};
use rclash_core::{
    buffers::{redact_secrets, LogBuffer, TrafficHistory},
    models::{
        ConnectionSnapshot, LogEntry, MemorySample, ProxyProvider, RuleProvider, TrafficSample,
    },
    navigation::NavPage,
    CoreError,
};
use rclash_state::{ProviderKind, RuleSnapshot};
use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
pub(super) struct Diagnostics {
    pub traffic: TrafficHistory,
    pub memory: Option<MemorySample>,
    pub connections: ConnectionsTracker,
    pub logs: LogBuffer,
    pub rules: RuleSnapshot,
    pub rule_providers: Vec<RuleProvider>,
    pub proxy_providers: Vec<ProxyProvider>,
    pub refreshing: HashSet<(ProviderKind, String)>,
    pub selected_connection: Option<String>,
    pub error: Option<String>,
}

impl Client {
    pub(super) fn navigate(&mut self, page: NavPage) {
        if self.page != page {
            self.page = page;
            self.sync_page();
        }
    }

    pub(super) fn stop_page(&mut self) {
        self.page_revision = self.page_revision.wrapping_add(1);
        self.page_tasks.abort_all();
        while self.page_tasks.try_join_next().is_some() {}
        self.data.error = None;
    }

    pub(super) fn sync_page(&mut self) {
        self.stop_page();
        if !self.foreground || self.snapshot.is_none() {
            return;
        }
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let plan = StreamPlan::for_mode(StreamViewMode::for_page(self.page));
        // The preview has no tray or global speed indicator.
        if self.page == NavPage::Home && plan.traffic_ws {
            self.subscribe(
                backend.subscribe_traffic(),
                |data, sample: TrafficSample| data.traffic.push(sample),
            );
        }
        if plan.memory_ws {
            self.subscribe(backend.subscribe_memory(), |data, sample| {
                data.memory = Some(sample)
            });
        }
        if plan.home_connections_poll_3s || plan.connections_ws {
            self.subscribe(
                connection_samples(backend.clone(), plan),
                |data, snapshot: ConnectionSnapshot| {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    data.connections.ingest(snapshot, now);
                },
            );
        }
        if plan.logs_ws {
            self.subscribe(
                batch_logs_stream(backend.subscribe_logs(self.preferences.managed_log_level)),
                |data, entries: Vec<LogEntry>| {
                    for mut entry in entries {
                        entry.payload = redact_secrets(&entry.payload);
                        data.logs.push(entry);
                    }
                },
            );
        }
        if self.page == NavPage::Rules {
            let app = self.app.clone();
            let revision = self.page_revision;
            self.page_tasks.spawn_on(
                async move {
                    let (rules, providers) = rclash_state::fetch_rules(backend.as_ref()).await;
                    app.update_if(move |s, _| {
                        if s.page_revision != revision {
                            return false;
                        }
                        match rules {
                            Ok(rules) => s.data.rules = rules,
                            Err(err) => s.data.error = Some(redact_secrets(&err.to_string())),
                        }
                        if let Ok(providers) = providers {
                            s.data.rule_providers = providers;
                        }
                        true
                    });
                },
                &self.runtime,
            );
        }
    }

    fn subscribe<T: Send + 'static>(
        &mut self,
        mut stream: BoxStream<'static, Result<T, CoreError>>,
        apply: fn(&mut Diagnostics, T),
    ) {
        let revision = self.page_revision;
        let app = self.app.clone();
        self.page_tasks.spawn_on(
            async move {
                while let Some(item) = stream.next().await {
                    // Do not queue unbounded frames if the window stops servicing updates.
                    let (sent, received) = tokio::sync::oneshot::channel();
                    app.update_if(move |s, _| {
                        if s.page_revision != revision {
                            return false;
                        }
                        match item {
                            Ok(item) => apply(&mut s.data, item),
                            Err(err) => s.data.error = Some(redact_secrets(&err.to_string())),
                        }
                        let _ = sent.send(());
                        true
                    });
                    if received.await.is_err() {
                        break;
                    }
                }
            },
            &self.runtime,
        );
    }

    pub(super) fn refresh_provider(&mut self, kind: ProviderKind, name: String) {
        let Some(backend) = self.session.backend.clone() else {
            return;
        };
        let key = (kind, name.clone());
        if !self.data.refreshing.insert(key.clone()) {
            return;
        }
        let epoch = self.session.epoch;
        let app = self.app.clone();
        while self.tasks.try_join_next().is_some() {}
        self.tasks.spawn_on(
            async move {
                let result = kind.refresh(backend.as_ref(), name).await;
                app.update_if(move |s, _| {
                    if s.session.epoch != epoch {
                        return false;
                    }
                    s.data.refreshing.remove(&key);
                    match result {
                        Err(err) => s.error = Some(redact_secrets(&err.to_string())),
                        Ok(()) if kind == ProviderKind::Proxy => s.refresh_snapshot(),
                        Ok(()) if s.page == NavPage::Rules => s.sync_page(),
                        Ok(()) => {}
                    }
                    true
                });
            },
            &self.runtime,
        );
    }
}
