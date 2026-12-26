//! A group probe may also measure the selected leaf. A direct measurement wins
//! over an indirect one, even when the direct request completes first.
use crate::EndpointSession;
use futures::{Stream, StreamExt};
use rclash_core::{
    formatting::is_info_pseudo_node, models::ProxiesSnapshot, traits::CoreBackend, CoreError,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub const GROUP_DELAY_TEST_CONCURRENCY: usize = 24;

pub fn is_testable(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && !name.eq_ignore_ascii_case("REJECT")
        && !name.eq_ignore_ascii_case("REJECT-DROP")
        && !is_info_pseudo_node(name)
}

/// Keep only the failure category, never a controller response body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DelayFailure {
    Http(u16),
    Transport,
    InvalidResponse,
}

#[derive(Default)]
pub struct DelayTests {
    failures: HashMap<Arc<str>, DelayFailure>,
    pub running: HashSet<Arc<str>>,
    latest: HashMap<Arc<str>, u64>,
    revision: u64,
}

#[derive(Clone)]
pub struct DelayRequest {
    pub name: Arc<str>,
    leaf: Option<Arc<str>>,
    id: u64,
    epoch: u64,
}

#[derive(Default)]
pub struct ChainDelays {
    revision: u64,
    results: HashMap<String, ChainDelay>,
}

pub enum ChainDelay {
    Running,
    Finished(Option<u32>),
}

pub enum ChainProbeResult {
    Measured(Option<u32>),
    RouteChanged,
}

#[derive(Clone)]
pub struct ChainProbe(DelayRequest);

impl ChainDelays {
    pub fn get(&self, name: &str) -> Option<&ChainDelay> {
        self.results.get(name)
    }

    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.results.clear();
    }

    pub fn observe_groups(&mut self, before: &ProxiesSnapshot, after: &ProxiesSnapshot) {
        if !self.results.is_empty() && !same_groups(before, after) {
            self.invalidate();
        }
    }
}

impl EndpointSession {
    /// Selection and delay completions write into the snapshot. Chain probes
    /// also need the old groups to detect a changed route on the next refresh.
    pub fn can_release_proxy_snapshot(&self) -> bool {
        !self.selections.has_pending()
            && self.delays.running.is_empty()
            && self.chain_delays.results.is_empty()
    }

    pub fn begin_chain_delay(&mut self, name: String) -> Option<ChainProbe> {
        if !is_testable(&name)
            || self.selections.has_pending()
            || matches!(self.chain_delays.get(&name), Some(ChainDelay::Running))
        {
            return None;
        }
        self.chain_delays
            .results
            .insert(name.clone(), ChainDelay::Running);
        Some(ChainProbe(DelayRequest {
            name: name.into(),
            leaf: None,
            id: self.chain_delays.revision,
            epoch: self.epoch,
        }))
    }

    pub fn finish_chain_delay(&mut self, probe: ChainProbe, result: ChainProbeResult) -> bool {
        if probe.0.epoch != self.epoch || probe.0.id != self.chain_delays.revision {
            return false;
        }
        match result {
            ChainProbeResult::Measured(delay) => {
                self.chain_delays.results.insert(
                    probe.0.name.to_string(),
                    ChainDelay::Finished(delay.filter(|&ms| ms > 0)),
                );
            }
            ChainProbeResult::RouteChanged => self.chain_delays.invalidate(),
        }
        true
    }
}

impl ChainProbe {
    pub async fn execute(
        &self,
        backend: &dyn CoreBackend,
        url: String,
        timeout_ms: u32,
    ) -> ChainProbeResult {
        let Ok(before) = backend.get_proxies().await else {
            return ChainProbeResult::Measured(None);
        };
        let result = self.0.execute(backend, url, timeout_ms).await;
        match backend.get_proxies().await {
            Ok(after) if same_groups(&before, &after) => ChainProbeResult::Measured(result.ok()),
            _ => ChainProbeResult::RouteChanged,
        }
    }
}

fn same_groups(before: &ProxiesSnapshot, after: &ProxiesSnapshot) -> bool {
    before.groups.len() == after.groups.len()
        && before
            .groups
            .iter()
            .zip(&after.groups)
            .all(|(a, b)| a.name == b.name && a.now == b.now && a.all == b.all)
}

pub fn chain_delay_label(
    delay: Option<&ChainDelay>,
    locale: rclash_core::config::SupportedLocale,
) -> String {
    let zh = locale == rclash_core::config::SupportedLocale::ZhCn;
    match delay {
        Some(ChainDelay::Running) => "…".into(),
        Some(ChainDelay::Finished(Some(ms))) => format!(
            "{ms} ms · {}",
            if zh {
                "路径未验证"
            } else {
                "Route unverified"
            }
        ),
        Some(ChainDelay::Finished(None)) => if zh {
            "链路测速失败"
        } else {
            "Chain probe failed"
        }
        .into(),
        None => if zh {
            "测量链路延迟"
        } else {
            "Test chain latency"
        }
        .into(),
    }
}

impl DelayTests {
    pub(crate) fn reconcile_failures(&mut self, proxies: &ProxiesSnapshot) {
        self.failures.retain(|leaf, _| {
            proxies
                .nodes
                .get(leaf.as_ref())
                .is_some_and(|node| node.delay.is_none())
        });
    }

    pub fn failure(&self, leaf: &str) -> Option<DelayFailure> {
        self.failures.get(leaf).copied()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

impl EndpointSession {
    pub fn begin_delays<'a>(
        &mut self,
        proxies: &ProxiesSnapshot,
        names: impl IntoIterator<Item = &'a str>,
    ) -> Vec<DelayRequest> {
        let resolver = proxies.batch_resolver();
        let mut requests = Vec::new();
        for name in names {
            if !is_testable(name) || self.delays.running.contains(name) {
                continue;
            }
            let leaf = resolver.resolve(name).leaf();
            let leaf: Option<Arc<str>> =
                (leaf != name && is_testable(leaf)).then(|| Arc::from(leaf));
            let name: Arc<str> = Arc::from(name);
            self.delays.revision = self.delays.revision.wrapping_add(1);
            let id = self.delays.revision;
            self.delays.running.insert(name.clone());
            self.delays.latest.insert(name.clone(), id);
            if let Some(leaf) = &leaf {
                if !self.delays.running.contains(leaf) {
                    self.delays.latest.insert(leaf.clone(), id);
                }
            }
            requests.push(DelayRequest {
                name,
                leaf,
                id,
                epoch: self.epoch,
            });
        }
        requests
    }

    /// The caller recomputes derived group delays once after each delivered batch.
    pub fn finish_delay(
        &mut self,
        request: DelayRequest,
        delay: Option<u32>,
        proxies: &mut ProxiesSnapshot,
    ) {
        self.finish_delay_result(request, Ok(delay.unwrap_or_default()), proxies);
    }

    pub fn finish_delay_result(
        &mut self,
        request: DelayRequest,
        result: Result<u32, CoreError>,
        proxies: &mut ProxiesSnapshot,
    ) {
        let DelayRequest {
            name,
            leaf,
            id,
            epoch,
        } = request;
        if epoch != self.epoch
            || self.delays.latest.get(&name) != Some(&id)
            || !self.delays.running.remove(&name)
        {
            return;
        }
        self.delays.revision = self.delays.revision.wrapping_add(1);
        let resolved = proxies.resolve_proxy(&name).leaf();
        if resolved == leaf.as_deref().unwrap_or(&name) {
            let (delay, failure) = match result {
                Ok(ms) if ms > 0 => (Some(ms), None),
                Err(CoreError::HttpStatus { status, .. }) => {
                    (None, Some(DelayFailure::Http(status)))
                }
                Err(CoreError::Unauthorized) => (None, Some(DelayFailure::Http(401))),
                Err(CoreError::Transport(_) | CoreError::Io(_)) => {
                    (None, Some(DelayFailure::Transport))
                }
                _ => (None, Some(DelayFailure::InvalidResponse)),
            };
            // Group probes describe the leaf selected at dispatch. Its own
            // direct test takes precedence if both were requested.
            let target = leaf.as_ref().unwrap_or(&name);
            if self.delays.latest.get(target) == Some(&id) {
                if let Some(failure) = failure {
                    self.delays.failures.insert(target.clone(), failure);
                } else {
                    self.delays.failures.remove(target);
                }
            }
            if let Some(group) = proxies.groups.iter_mut().find(|g| g.name == name.as_ref()) {
                group.delay = delay;
            }
            for target in [Some(name), leaf].into_iter().flatten() {
                if self.delays.latest.get(&target) != Some(&id) {
                    continue;
                }
                if let Some(node) = proxies.nodes.get_mut(target.as_ref()) {
                    node.delay = delay;
                    node.alive = delay.is_some();
                }
            }
        }
        if self.delays.running.is_empty() {
            self.delays.latest = HashMap::new();
        }
    }
}

impl DelayRequest {
    pub async fn execute(
        &self,
        backend: &dyn CoreBackend,
        url: String,
        timeout_ms: u32,
    ) -> Result<u32, CoreError> {
        let result = backend
            .test_proxy_delay(self.name.to_string(), url.clone(), timeout_ms)
            .await;
        match (result, &self.leaf) {
            (
                Err(CoreError::HttpStatus {
                    status: 400 | 404 | 501,
                    ..
                }),
                Some(leaf),
            ) => {
                backend
                    .test_proxy_delay(leaf.to_string(), url, timeout_ms)
                    .await
            }
            (result, _) => result,
        }
    }
}

pub fn measure_delays(
    backend: Arc<dyn CoreBackend>,
    requests: Vec<DelayRequest>,
    url: String,
    timeout_ms: u32,
) -> impl Stream<Item = (DelayRequest, Result<u32, CoreError>)> + Unpin {
    futures::stream::iter(requests)
        .map(move |request| {
            let backend = backend.clone();
            let url = url.clone();
            async move {
                let result = request.execute(backend.as_ref(), url, timeout_ms).await;
                (request, result)
            }
        })
        .buffer_unordered(GROUP_DELAY_TEST_CONCURRENCY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rclash_core::models::{ProxyGroup, ProxyNode};

    #[test]
    fn snapshot_is_retained_for_pending_writes_and_chain_comparisons() {
        let mut session = EndpointSession::default();
        let mut proxies = ProxiesSnapshot::default();
        proxies.nodes.insert("A".into(), ProxyNode::default());
        assert!(session.can_release_proxy_snapshot());
        let request = session.begin_delays(&proxies, ["A"]).pop().unwrap();
        assert!(!session.can_release_proxy_snapshot());
        session.finish_delay(request, Some(20), &mut proxies);
        assert!(session.can_release_proxy_snapshot());
        session
            .selections
            .begin("group".into(), "A".into())
            .unwrap();
        assert!(!session.can_release_proxy_snapshot());
        session.selections.reset();
        let probe = session.begin_chain_delay("Exit".into()).unwrap();
        assert!(!session.can_release_proxy_snapshot());
        session.finish_chain_delay(probe, ChainProbeResult::Measured(Some(15)));
        assert!(!session.can_release_proxy_snapshot());
        session.chain_delays.invalidate();
        assert!(session.can_release_proxy_snapshot());
    }

    #[test]
    fn chain_probes_are_invalidated_by_selector_config_and_endpoint_changes() {
        let mut session = EndpointSession::default();
        let before = ProxiesSnapshot {
            groups: vec![ProxyGroup {
                name: "Upstream".into(),
                now: "A".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut after = before.clone();
        after.groups[0].now = "B".into();
        let probe = session.begin_chain_delay("Exit".into()).unwrap();
        assert!(session.begin_chain_delay("Exit".into()).is_none());
        session.chain_delays.observe_groups(&before, &after);
        assert!(!session.finish_chain_delay(probe, ChainProbeResult::Measured(Some(12))));
        let probe = session.begin_chain_delay("Exit".into()).unwrap();
        assert!(session.finish_chain_delay(probe, ChainProbeResult::Measured(Some(30))));
        assert!(matches!(
            session.chain_delays.get("Exit"),
            Some(ChainDelay::Finished(Some(30)))
        ));
        session.chain_delays.invalidate();
        assert!(session.chain_delays.get("Exit").is_none());
        let probe = session.begin_chain_delay("Exit".into()).unwrap();
        session.disconnect();
        assert!(!session.finish_chain_delay(probe, ChainProbeResult::Measured(Some(40))));
    }

    #[test]
    fn delay_error_tracks_leaf_and_clears_on_success() {
        let mut session = EndpointSession::default();
        let mut proxies = ProxiesSnapshot::default();
        proxies.nodes.insert("A".into(), ProxyNode::default());
        let request = session.begin_delays(&proxies, ["A"]).pop().unwrap();
        let error = CoreError::HttpStatus {
            status: 504,
            body: "private response".into(),
        };
        session.finish_delay_result(request, Err(error), &mut proxies);
        assert_eq!(session.delays.failure("A"), Some(DelayFailure::Http(504)));
        let retry = session.begin_delays(&proxies, ["A"]).pop().unwrap();
        session.finish_delay_result(retry, Ok(21), &mut proxies);
        assert_eq!(session.delays.failure("A"), None);
    }

    #[test]
    fn direct_leaf_wins_and_switching_does_not_transfer_an_old_delay() {
        let mut session = EndpointSession::default();
        let mut proxies = ProxiesSnapshot::default();
        proxies.groups.push(ProxyGroup {
            name: "Auto".into(),
            now: "A".into(),
            ..Default::default()
        });
        for name in ["A", "B"] {
            proxies.nodes.insert(name.into(), ProxyNode::default());
        }
        let mut requests = session.begin_delays(&proxies, ["Auto", "A", "A", "REJECT"]);
        assert_eq!(requests.len(), 2);
        session.finish_delay(requests.pop().unwrap(), Some(12), &mut proxies);
        session.finish_delay(requests.pop().unwrap(), Some(90), &mut proxies);
        proxies.recompute_group_delays();
        assert_eq!(proxies.resolve_node_delay("Auto"), Some(12));
        let request = session.begin_delays(&proxies, ["Auto"]).pop().unwrap();
        proxies.groups[0].now = "B".into();
        session.finish_delay(request, Some(37), &mut proxies);
        assert_eq!(proxies.nodes["B"].delay, None);
        assert!(session.delays.running.is_empty());
    }
}
