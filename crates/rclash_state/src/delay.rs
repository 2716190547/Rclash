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

#[derive(Default)]
pub struct DelayTests {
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

impl DelayTests {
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
    ) -> Vec<Arc<str>> {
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
            return Vec::new();
        }
        self.delays.revision = self.delays.revision.wrapping_add(1);
        let mut changed = Vec::new();
        let resolved = proxies.resolve_proxy(&name).leaf();
        if resolved == leaf.as_deref().unwrap_or(&name) {
            let delay = delay.filter(|&ms| ms > 0);
            if let Some(group) = proxies.groups.iter_mut().find(|g| g.name == name.as_ref()) {
                group.delay = delay;
                changed.push(name.clone());
            }
            for target in [Some(name), leaf].into_iter().flatten() {
                if self.delays.latest.get(&target) != Some(&id) {
                    continue;
                }
                if let Some(node) = proxies.nodes.get_mut(target.as_ref()) {
                    node.delay = delay;
                    node.alive = delay.is_some();
                    if changed.first() != Some(&target) {
                        changed.push(target);
                    }
                }
            }
        }
        if self.delays.running.is_empty() {
            self.delays.latest = HashMap::new();
        }
        changed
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
        assert!(session
            .finish_delay(request, Some(37), &mut proxies)
            .is_empty());
        assert_eq!(proxies.nodes["B"].delay, None);
        assert!(session.delays.running.is_empty());
    }
}
