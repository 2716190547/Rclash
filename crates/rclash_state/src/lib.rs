//! Proxy selection shared by the desktop and Rune clients.
use rclash_core::config::Preferences;
use rclash_core::models::{ProxiesSnapshot, RoutingMode};
use rclash_core::traits::CoreBackend;
use rclash_core::CoreError;

pub struct Selection {
    group: String,
    node: String,
}

impl Selection {
    pub fn new(group: String, node: String) -> Self {
        Self { group, node }
    }

    pub fn affects_exit(
        &self,
        proxies: &ProxiesSnapshot,
        mode: RoutingMode,
        primary: Option<&str>,
        home: Option<&str>,
    ) -> bool {
        if proxies
            .groups
            .iter()
            .any(|g| g.name == self.group && g.now == self.node)
        {
            return false;
        }
        let uses_group = |name: &str| {
            proxies
                .resolve_proxy(name)
                .chain()
                .contains(&self.group.as_str())
        };
        match mode {
            RoutingMode::Direct => false,
            RoutingMode::Global => uses_group("GLOBAL"),
            RoutingMode::Rule => primary.is_some_and(uses_group) || home.is_some_and(uses_group),
        }
    }

    pub fn apply(&self, proxies: &mut ProxiesSnapshot, preferences: &mut Preferences) {
        if let Some(group) = proxies.groups.iter_mut().find(|g| g.name == self.group) {
            group.now.clone_from(&self.node);
            group.delay = proxies.nodes.get(&self.node).and_then(|n| n.delay);
        }
        proxies.recompute_group_delays();
        preferences
            .selected_proxies
            .insert(self.group.clone(), self.node.clone());
    }

    pub async fn execute(self, backend: &dyn CoreBackend) -> Result<(), CoreError> {
        backend.select_proxy(self.group, self.node).await
    }
}
