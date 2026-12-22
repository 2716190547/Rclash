use super::*;
use rclash_core::formatting::contains_ignore_ascii_case;
use rclash_core::models::ProxyResolver;

pub(super) struct ProxyList {
    group: String,
    query: String,
    sort: ProxySortMode,
    hide_unavailable: bool,
    indices: Arc<[usize]>,
}

const GROUP_DELAY_TEST_CONCURRENCY: usize = 24;
const MAX_DELAY_BATCH: usize = GROUP_DELAY_TEST_CONCURRENCY * 2;

// First result and final partial batch go straight through. Only coalesce bursts.
async fn send_delay_batches<T>(
    results: impl futures::Stream<Item = T> + Unpin,
    tx: async_channel::Sender<Vec<T>>,
) {
    use tokio::time::{sleep_until, Instant};

    let mut results = results.fuse();
    let mut deadline = Instant::now();
    while let Some(first) = results.next().await {
        let mut batch = vec![first];
        if Instant::now() < deadline {
            let timer = sleep_until(deadline);
            tokio::pin!(timer);
            while batch.len() < MAX_DELAY_BATCH {
                tokio::select! {
                    biased;
                    _ = &mut timer => break,
                    next = results.next() => match next {
                        Some(result) => batch.push(result),
                        None => break,
                    },
                }
            }
        }
        if tx.send(batch).await.is_err() {
            return;
        }
        deadline = Instant::now() + Duration::from_millis(32);
    }
}

impl AppStore {
    pub(super) fn replace_proxies(&mut self, snapshot: ProxiesSnapshot) {
        self.quick_nodes.get_mut().take();
        self.proxy_list.get_mut().take();
        if !self.node_delay_gen.is_empty() || !self.group_delay_gen.is_empty() {
            let groups: HashSet<_> = snapshot.groups.iter().map(|g| g.name.as_str()).collect();
            self.group_delay_gen
                .retain(|name, _| groups.contains(name.as_str()));
            self.node_delay_gen.retain(|name, _| {
                snapshot.nodes.contains_key(name) || groups.contains(name.as_str())
            });
            for generations in [&mut self.node_delay_gen, &mut self.group_delay_gen] {
                if generations.capacity() > generations.len().saturating_mul(4) {
                    generations.shrink_to_fit();
                }
            }
        }
        self.proxies = snapshot;
    }

    pub(crate) fn quick_node_indices(&self, group: &ProxyGroup) -> Arc<[usize]> {
        let mut cache = self.quick_nodes.borrow_mut();
        if let Some((name, indices)) = cache.as_ref() {
            if name == &group.name {
                return indices.clone();
            }
        }
        let mut indices: Vec<_> = group
            .all
            .iter()
            .enumerate()
            .filter(|(_, name)| !rclash_core::formatting::is_info_pseudo_node(name))
            .map(|(index, _)| index)
            .collect();
        if indices.is_empty() {
            indices.extend(0..group.all.len());
        }
        let indices: Arc<[_]> = indices.into();
        *cache = Some((group.name.clone(), indices.clone()));
        indices
    }

    fn refresh_group_delays(&mut self) {
        self.proxies.recompute_group_delays();
        let cached = self.proxy_list.get_mut();
        if cached
            .as_ref()
            .is_some_and(|list| list.hide_unavailable || list.sort == ProxySortMode::DelayAsc)
        {
            *cached = None;
        }
    }

    /// None uses group.all directly, so scrolling an unfiltered group only
    /// reads the visible rows. Only the last filtered or sorted list is kept.
    pub(crate) fn proxy_list_indices(
        &self,
        group: &ProxyGroup,
        query: &str,
        resolver: &ProxyResolver<'_>,
    ) -> Option<Arc<[usize]>> {
        let sort = self.preferences.proxy_sort_mode;
        let hide_unavailable = self.preferences.hide_unavailable_proxies;
        let mut cache = self.proxy_list.borrow_mut();
        if query.is_empty() && !hide_unavailable && sort == ProxySortMode::Default {
            *cache = None;
            return None;
        }
        if let Some(list) = cache.as_ref() {
            if list.group == group.name
                && list.query.eq_ignore_ascii_case(query)
                && list.sort == sort
                && list.hide_unavailable == hide_unavailable
            {
                return Some(list.indices.clone());
            }
        }

        let mut indices: Vec<_> = group
            .all
            .iter()
            .enumerate()
            .filter(|(_, name)| contains_ignore_ascii_case(name, query))
            .filter(|(_, name)| {
                !hide_unavailable
                    || self
                        .proxies
                        .nodes
                        .get(name.as_str())
                        .is_none_or(|n| n.alive)
                    || resolver.resolve(name).delay.is_some()
            })
            .map(|(index, _)| index)
            .collect();
        match sort {
            ProxySortMode::Default => {}
            ProxySortMode::DelayAsc => indices
                .sort_by_cached_key(|&i| resolver.resolve(&group.all[i]).delay.unwrap_or(u32::MAX)),
            ProxySortMode::NameAsc => indices.sort_by_cached_key(|&i| group.all[i].to_lowercase()),
        }
        let indices: Arc<[_]> = indices.into();
        *cache = Some(ProxyList {
            group: group.name.clone(),
            query: query.to_owned(),
            sort,
            hide_unavailable,
            indices: indices.clone(),
        });
        Some(indices)
    }

    fn notify_proxy_nodes(cx: &mut Context<Self>) {
        cx.emit(ProxyNodesUpdated);
        cx.notify();
    }

    pub fn set_proxy_view_mode(&mut self, mode: ProxyViewMode, cx: &mut Context<Self>) {
        self.preferences.proxy_view_mode = mode;
        self.save_preferences();
        cx.notify();
    }

    pub fn set_proxy_sort_mode(&mut self, mode: ProxySortMode, cx: &mut Context<Self>) {
        self.preferences.proxy_sort_mode = mode;
        self.save_preferences();
        cx.notify();
    }

    pub fn toggle_hide_unavailable(&mut self, cx: &mut Context<Self>) {
        self.preferences.hide_unavailable_proxies = !self.preferences.hide_unavailable_proxies;
        self.save_preferences();
        cx.notify();
    }

    pub fn toggle_pin_group(&mut self, group: String, cx: &mut Context<Self>) {
        if let Some(pos) = self
            .preferences
            .pinned_proxy_groups
            .iter()
            .position(|g| g == &group)
        {
            self.preferences.pinned_proxy_groups.remove(pos);
        } else {
            if self.preferences.pinned_proxy_groups.len() >= 2 {
                self.preferences.pinned_proxy_groups.remove(0);
            }
            self.preferences.pinned_proxy_groups.push(group);
        }
        self.save_preferences();
        cx.notify();
    }

    pub fn ordered_proxy_groups(&self) -> Vec<&ProxyGroup> {
        let mut groups: Vec<_> = self.proxies.groups.iter().filter(|g| !g.hidden).collect();
        let positions: HashMap<_, _> = self
            .preferences
            .proxy_group_order
            .iter()
            .enumerate()
            .map(|(index, name)| (name.as_str(), index))
            .collect();
        groups.sort_by_key(|group| {
            (
                group.name == "GLOBAL",
                positions
                    .get(group.name.as_str())
                    .copied()
                    .unwrap_or(usize::MAX),
            )
        });
        groups
    }

    pub(crate) fn home_selector_groups(&self) -> Vec<&ProxyGroup> {
        let mut groups = self.ordered_proxy_groups();
        groups.retain(|g| g.is_selector());
        // ordered_proxy_groups always places GLOBAL last.
        if groups.last().is_some_and(|g| g.name == "GLOBAL") {
            if self.core_config.mode == RoutingMode::Global {
                groups.rotate_right(1);
            } else if groups.len() > 1 {
                groups.pop();
            }
        }
        groups
    }

    pub(crate) fn home_selector_group(&self) -> Option<&ProxyGroup> {
        // A valid explicit selection doesn't need the ordered menu on every frame.
        if let Some(name) = &self.selected_proxy_group {
            if name != "GLOBAL" || self.core_config.mode == RoutingMode::Global {
                if let Some(group) = self
                    .proxies
                    .groups
                    .iter()
                    .find(|g| &g.name == name && !g.hidden && g.is_selector())
                {
                    return Some(group);
                }
            }
        }
        self.home_selector_groups().into_iter().next()
    }

    pub fn reorder_proxy_group(
        &mut self,
        source: &str,
        target: &str,
        selectors_only: bool,
        cx: &mut Context<Self>,
    ) {
        let mut order: Vec<_> = self
            .ordered_proxy_groups()
            .into_iter()
            .filter(|group| group.name != "GLOBAL")
            .collect();
        let (Some(from), Some(to)) = (
            order.iter().position(|group| group.name == source),
            order.iter().position(|group| group.name == target),
        ) else {
            return;
        };
        if from == to {
            return;
        }

        let group = order.remove(from);
        order.insert(to, group);
        if selectors_only {
            // The dashboard's first selector is also the default on the Proxies page.
            if let Some(first_selector) = order.iter().position(|group| group.is_selector()) {
                order[..=first_selector].rotate_right(1);
            }
        }
        let mut order: Vec<_> = order.into_iter().map(|group| group.name.clone()).collect();
        self.selected_proxy_group = order.first().cloned();
        // Retain choices for groups absent from the current snapshot.
        self.preferences
            .proxy_group_order
            .retain(|name| !order.contains(name));
        order.append(&mut self.preferences.proxy_group_order);
        self.preferences.proxy_group_order = order;
        self.save_preferences();
        cx.notify();
    }

    fn group_affects_exit_ip(&self, group: &str) -> bool {
        match self.core_config.mode {
            RoutingMode::Direct => false,
            RoutingMode::Global => {
                group == "GLOBAL"
                    || self
                        .proxies
                        .resolve_proxy("GLOBAL")
                        .chain()
                        .contains(&group)
            }
            RoutingMode::Rule => {
                self.primary_outbound_group_name().is_some_and(|primary| {
                    primary == group || self.proxies.resolve_proxy(primary).chain().contains(&group)
                }) || self.home_selector_group().is_some_and(|home| {
                    home.name == group
                        || self
                            .proxies
                            .resolve_proxy(&home.name)
                            .chain()
                            .contains(&group)
                })
            }
        }
    }

    pub fn select_proxy(&mut self, group: String, node: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let changed = self
            .proxies
            .groups
            .iter()
            .find(|g| g.name == group)
            .is_none_or(|g| g.now != node);
        let should_refresh_ip = changed && self.group_affects_exit_ip(&group);
        if let Some(g) = self.proxies.groups.iter_mut().find(|g| g.name == group) {
            g.now = node.clone();
            g.delay = self.proxies.nodes.get(&node).and_then(|n| n.delay);
        }
        self.preferences
            .selected_proxies
            .insert(group.clone(), node.clone());
        self.save_preferences();
        self.refresh_group_delays();
        self.notify_tray(cx);
        Self::notify_proxy_nodes(cx);

        let g_c = group.clone();
        let n_c = node.clone();
        if let Some(bridge) = cx.try_global::<TokioBridge>().cloned() {
            let task = bridge.spawn(async move { backend.select_proxy(g_c, n_c).await });
            cx.spawn(async move |this, cx| {
                if let Ok(res) = task.await {
                    let _ = this.update(cx, |store, cx| match res {
                        Ok(()) => {
                            if should_refresh_ip {
                                store.schedule_exit_ip_refresh_after_route_change(cx);
                            }
                        }
                        Err(err) => {
                            store.last_error = Some(err.to_string());
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        } else {
            cx.spawn(
                async move |this, cx| match backend.select_proxy(g_c, n_c).await {
                    Ok(()) => {
                        if should_refresh_ip {
                            let _ = this.update(cx, |store, cx| {
                                store.schedule_exit_ip_refresh_after_route_change(cx);
                            });
                        }
                    }
                    Err(err) => {
                        let _ = this.update(cx, |store, cx| {
                            store.last_error = Some(err.to_string());
                            cx.notify();
                        });
                    }
                },
            )
            .detach();
        }
    }

    pub fn is_proxy_delay_testable(name: &str) -> bool {
        let trimmed = name.trim();
        !trimmed.is_empty()
            && !trimmed.eq_ignore_ascii_case("REJECT")
            && !trimmed.eq_ignore_ascii_case("REJECT-DROP")
            && !rclash_core::formatting::is_info_pseudo_node(trimmed)
    }

    pub fn is_node_testing(&self, group_name: &str, node_name: &str) -> bool {
        self.testing_nodes.contains(node_name)
            || (self.testing_groups.contains_key(group_name)
                && !self.streaming_testing_groups.contains(group_name))
    }

    pub(crate) fn group_delay_state(&self, chain: &[&str]) -> (bool, u64) {
        let group = chain[0];
        let mut testing = self.testing_groups.contains_key(group)
            && !self.streaming_testing_groups.contains(group);
        let mut generation = self.group_delay_gen.get(group).copied().unwrap_or(0);
        for &name in chain {
            testing |= self.testing_nodes.contains(name);
            if let Some(&value) = self.node_delay_gen.get(name) {
                generation = generation.max(value);
            }
        }
        (testing, generation)
    }

    pub fn is_group_delay_testing(&self, group_name: &str) -> bool {
        self.group_delay_state(self.proxies.resolve_proxy(group_name).chain())
            .0
    }

    pub fn group_delay_generation(&self, group_name: &str) -> u64 {
        self.group_delay_state(self.proxies.resolve_proxy(group_name).chain())
            .1
    }

    fn bump_node_delay(&mut self, name: &str) {
        if !self.window_open {
            return;
        }
        if let Some(generation) = self.node_delay_gen.get_mut(name) {
            *generation = generation.wrapping_add(1);
        } else {
            self.node_delay_gen.insert(name.to_owned(), 1);
        }
    }

    fn finish_group_delay(&mut self, group: String, cx: &mut Context<Self>) {
        self.testing_groups.remove(&group);
        self.streaming_testing_groups.remove(&group);
        if self.testing_nodes.is_empty() {
            self.testing_nodes.shrink_to_fit();
        }
        if self.window_open && self.proxies.groups.iter().any(|g| g.name == group) {
            let generation = self.group_delay_gen.entry(group).or_default();
            *generation = generation.wrapping_add(1);
        }
        Self::notify_proxy_nodes(cx);
    }

    fn apply_single_node_delay(
        &mut self,
        node_name: &str,
        delay: Option<u32>,
        batch_members: Option<&HashSet<Arc<str>>>,
    ) {
        let node = self.proxies.nodes.get_mut(node_name);
        let group = self.proxies.groups.iter_mut().find(|g| g.name == node_name);
        if node.is_none() && group.is_none() {
            // A subscription refresh may have removed this node during the test.
            return;
        }
        if let Some(node) = node {
            node.delay = delay;
            node.alive = delay.is_some();
        }
        if let Some(group) = group {
            group.delay = delay;
            let leaf = self.proxies.resolve_proxy(node_name).leaf();
            if leaf != node_name
                && batch_members.is_none_or(|members| !members.contains(leaf))
                && !self.testing_nodes.contains(leaf)
            {
                let leaf = leaf.to_owned();
                if let Some(node) = self.proxies.nodes.get_mut(&leaf) {
                    node.delay = delay;
                    node.alive = delay.is_some();
                    self.bump_node_delay(&leaf);
                }
            }
        }
        self.bump_node_delay(node_name);
    }

    pub fn test_group_delay(&mut self, group: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        if self.testing_groups.contains_key(&group) {
            return;
        }

        let url = self.preferences.delay_test_url.clone();
        let timeout_ms = self.preferences.delay_test_timeout_ms;
        let key = group.clone();

        let members = self
            .proxies
            .groups
            .iter()
            .find(|g| g.name == group)
            .map(|g| &g.all)
            .filter(|all| !all.is_empty());

        if let Some(all_members) = members {
            let mut batch_members = HashSet::with_capacity(all_members.len());
            let mut nodes_to_test = Vec::with_capacity(all_members.len());
            for member in all_members {
                let name: Arc<str> = Arc::from(member.as_str());
                if batch_members.insert(name.clone()) && self.testing_nodes.insert(name.clone()) {
                    nodes_to_test.push(name);
                }
            }
            if nodes_to_test.is_empty() {
                return;
            }
            self.streaming_testing_groups.insert(group.clone());
            Self::notify_proxy_nodes(cx);

            let (tx, rx) = async_channel::bounded(1);
            let producer = bridge.spawn_cancellable(async move {
                let results = futures::stream::iter(nodes_to_test)
                    .map(|name| {
                        let request =
                            backend.test_proxy_delay(name.to_string(), url.clone(), timeout_ms);
                        async move { (name, request.await) }
                    })
                    .buffer_unordered(GROUP_DELAY_TEST_CONCURRENCY);
                send_delay_batches(results, tx).await;
            });

            let task = cx.spawn(async move |this, cx| {
                let _producer = producer;
                let mut any_succeeded = false;
                let mut first_fatal_err: Option<String> = None;
                while let Ok(batch) = rx.recv().await {
                    let update = this.update(cx, |store, cx| {
                        for (name, node_res) in batch {
                            store.testing_nodes.remove(name.as_ref());
                            let delay = match node_res {
                                Ok(ms) => {
                                    any_succeeded = true;
                                    (ms > 0).then_some(ms)
                                }
                                Err(err) => {
                                    if matches!(
                                        err,
                                        CoreError::Unauthorized | CoreError::Transport(_)
                                    ) && first_fatal_err.is_none()
                                    {
                                        first_fatal_err = Some(err.to_string());
                                    }
                                    None
                                }
                            };
                            store.apply_single_node_delay(&name, delay, Some(&batch_members));
                        }
                        store.refresh_group_delays();
                        Self::notify_proxy_nodes(cx);
                    });
                    if update.is_err() {
                        return;
                    }
                }

                let _ = this.update(cx, |store, cx| {
                    if !any_succeeded {
                        if let Some(err) = first_fatal_err {
                            store.last_error = Some(err);
                        }
                    }
                    store.finish_group_delay(group, cx);
                });
            });
            self.testing_groups.insert(key, task);
            return;
        }

        Self::notify_proxy_nodes(cx);
        let clash_rs =
            self.capabilities.is_managed && self.preferences.core_engine == CoreEngine::ClashRs;
        let group_name = group.clone();
        let request = bridge.spawn_cancellable(async move {
            let res = backend
                .test_group_delay(group_name.clone(), url, timeout_ms)
                .await;
            // ClashRS records every member's result in /proxies, but returns only
            // the group's latency or its selected node's timeout from /group/{name}/delay.
            let read_history = match &res {
                Ok(delays) => delays.len() == 1 && delays.contains_key(&group_name),
                Err(CoreError::HttpStatus { status: 400, body }) if clash_rs => {
                    let message = body.trim();
                    matches!(
                        message,
                        "URL test timeout"
                            | "deadline has elapsed"
                            | "HTTP handshake timed out"
                            | "HTTPS handshake timed out"
                    ) || message.starts_with("timeout for ")
                }
                Err(_) => false,
            };
            if read_history {
                backend
                    .get_proxies()
                    .await
                    .map(|snapshot| (Default::default(), Some(snapshot)))
            } else {
                res.map(|delays| (delays, None))
            }
        });
        let task = cx.spawn(async move |this, cx| {
            let result = request.join().await;
            let _ = this.update(cx, |store, cx| {
                match result {
                    Ok(Ok((_, Some(snapshot)))) => store.replace_proxies(snapshot),
                    Ok(Ok((delays, None))) => {
                        for (name, delay) in delays {
                            if let Some(node) = store.proxies.nodes.get_mut(&name) {
                                node.delay = (delay > 0).then_some(delay);
                                store.bump_node_delay(&name);
                            }
                        }
                        store.refresh_group_delays();
                    }
                    Ok(Err(err)) => store.last_error = Some(err.to_string()),
                    Err(err) => store.last_error = Some(err.to_string()),
                }
                store.finish_group_delay(group, cx);
            });
        });
        self.testing_groups.insert(key, task);
    }

    pub fn test_single_proxy_delay(&mut self, node_name: String, cx: &mut Context<Self>) {
        if !Self::is_proxy_delay_testable(&node_name) {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        let key: Arc<str> = Arc::from(node_name.as_str());
        if !self.testing_nodes.insert(key.clone()) {
            return;
        }
        Self::notify_proxy_nodes(cx);

        let leaf = self.proxies.resolve_proxy(&node_name).leaf();
        let leaf_fallback =
            (leaf != node_name && Self::is_proxy_delay_testable(leaf)).then(|| leaf.to_owned());

        let url = self.preferences.delay_test_url.clone();
        let timeout_ms = self.preferences.delay_test_timeout_ms;
        let name = key.clone();
        let request = bridge.spawn_cancellable(async move {
            let mut res = backend
                .test_proxy_delay(node_name, url.clone(), timeout_ms)
                .await;
            if let (Err(CoreError::HttpStatus { status, .. }), Some(leaf)) = (&res, leaf_fallback) {
                if matches!(*status, 400 | 404 | 501) {
                    res = backend.test_proxy_delay(leaf, url, timeout_ms).await;
                }
            }
            res
        });
        let task = cx.spawn(async move |this, cx| {
            let result = request.join().await;
            let _ = this.update(cx, |store, cx| {
                store.single_node_tests.remove(&name);
                store.testing_nodes.remove(&name);
                match result {
                    Ok(res) => {
                        let delay = match res {
                            Ok(ms) => (ms > 0).then_some(ms),
                            Err(err) => {
                                if matches!(err, CoreError::Unauthorized | CoreError::Transport(_))
                                {
                                    store.last_error = Some(err.to_string());
                                }
                                None
                            }
                        };
                        store.apply_single_node_delay(&name, delay, None);
                        store.refresh_group_delays();
                    }
                    Err(err) => store.last_error = Some(err.to_string()),
                }
                Self::notify_proxy_nodes(cx);
            });
        });
        self.single_node_tests.insert(key, task);
    }

    pub fn primary_outbound_group_name(&self) -> Option<&str> {
        let groups = &self.proxies.groups;
        let first_visible = || groups.iter().find(|g| !g.hidden);
        let named = |name: &str| groups.iter().find(|g| g.name == name);
        let group = match self.core_config.mode {
            RoutingMode::Direct => None,
            RoutingMode::Global => named("GLOBAL").or_else(first_visible),
            RoutingMode::Rule => self
                .rules
                .catch_all_target()
                .and_then(named)
                .or_else(|| {
                    self.preferences
                        .pinned_proxy_groups
                        .iter()
                        .find_map(|pin| named(pin))
                })
                .or_else(|| {
                    groups
                        .iter()
                        .find(|g| !g.hidden && g.is_selector() && g.name != "GLOBAL")
                })
                .or_else(first_visible),
        };
        group.map(|g| g.name.as_str())
    }

    pub fn active_outbound(&self) -> Option<rclash_core::models::ResolvedProxy<'_>> {
        Some(
            self.proxies
                .resolve_proxy(self.primary_outbound_group_name()?),
        )
    }

    pub fn select_proxy_group(&mut self, group_name: String, cx: &mut Context<Self>) {
        self.selected_proxy_group = Some(group_name.clone());
        self.preferences.selected_proxy_group = Some(group_name);
        self.save_preferences();
        cx.notify();
    }

    pub fn open_proxy_group(&mut self, group_name: String, cx: &mut Context<Self>) {
        self.select_proxy_group(group_name, cx);
        self.set_nav_page(NavPage::Proxies, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AppPaths, AppStore, Arc, Preferences, ProxyGroup, ProxySortMode, RoutingMode, RuleEntry,
    };

    fn store_with_selectors() -> AppStore {
        let dir = tempfile::tempdir().unwrap();
        let mut store = AppStore::new(
            Preferences::default(),
            AppPaths {
                config_dir: dir.path().join("cfg"),
                data_dir: dir.path().join("data"),
            },
        );
        store.proxies.groups = ["A", "B", "GLOBAL"]
            .into_iter()
            .map(|name| ProxyGroup {
                name: name.into(),
                group_type: "Selector".into(),
                ..Default::default()
            })
            .collect();
        store
    }

    #[tokio::test]
    async fn delay_bursts_deliver_first_result_and_bounded_batches_in_completion_order() {
        let count = super::MAX_DELAY_BATCH * 2 + 5;
        let (tx, rx) = async_channel::bounded(1);
        let producer = super::send_delay_batches(futures::stream::iter(0..count), tx);
        let consumer = async move {
            assert_eq!(rx.recv().await.unwrap(), [0]);
            let mut received = Vec::new();
            while let Ok(batch) = rx.recv().await {
                assert!(batch.len() <= super::MAX_DELAY_BATCH);
                received.extend(batch);
            }
            assert_eq!(received, (1..count).collect::<Vec<_>>());
        };
        tokio::join!(producer, consumer);
    }

    #[test]
    fn first_catch_all_tracks_rule_replacement_and_live_group_availability() {
        let mut store = store_with_selectors();
        store.core_config.mode = RoutingMode::Rule;
        store.preferences.pinned_proxy_groups = vec!["GLOBAL".into()];
        let rule = |kind: &str, proxy: &str| RuleEntry {
            rule_type: kind.into(),
            proxy: proxy.into(),
            ..Default::default()
        };
        store.rules =
            Arc::new(vec![rule("domain", "A"), rule("fINal", "B"), rule("MATCH", "A")].into());
        assert_eq!(store.primary_outbound_group_name(), Some("B"));
        store.proxies.groups.remove(1);
        assert_eq!(store.primary_outbound_group_name(), Some("GLOBAL"));
        store.rules = Arc::new(vec![rule("match", "A")].into());
        assert_eq!(store.primary_outbound_group_name(), Some("A"));
        store.trim_caches_for_lightweight_mode();
        assert_eq!(store.primary_outbound_group_name(), Some("GLOBAL"));
    }

    #[test]
    fn home_selection_respects_visibility_mode_and_menu_order() {
        let mut store = store_with_selectors();
        store.preferences.proxy_group_order = vec!["B".into(), "A".into()];
        store.selected_proxy_group = Some("GLOBAL".into());
        store.core_config.mode = RoutingMode::Rule;
        assert_eq!(store.home_selector_group().unwrap().name, "B");
        store.core_config.mode = RoutingMode::Global;
        assert_eq!(store.home_selector_group().unwrap().name, "GLOBAL");
        store.selected_proxy_group = Some("A".into());
        assert_eq!(store.home_selector_group().unwrap().name, "A");
        store.proxies.groups[0].hidden = true;
        assert_eq!(store.home_selector_group().unwrap().name, "GLOBAL");
        store.core_config.mode = RoutingMode::Rule;
        store.proxies.groups[1].group_type = "URLTest".into();
        assert_eq!(store.home_selector_group().unwrap().name, "GLOBAL");
    }

    #[test]
    fn proxy_list_reuses_only_indices_independent_of_measurements() {
        use rclash_core::models::ProxyNode;
        let mut store = store_with_selectors();
        store.proxies.groups[0].all = vec!["NY-B".into(), "NY-A".into(), "Other".into()];
        let list = |store: &AppStore, query: &str| {
            store.proxy_list_indices(
                &store.proxies.groups[0],
                query,
                &store.proxies.batch_resolver(),
            )
        };
        assert!(list(&store, "").is_none());
        store.preferences.proxy_sort_mode = ProxySortMode::NameAsc;
        let names = list(&store, "ny").unwrap();
        assert_eq!(&*names, &[1, 0]);
        store.refresh_group_delays();
        assert!(Arc::ptr_eq(&names, &list(&store, "NY").unwrap()));
        store.preferences.proxy_sort_mode = ProxySortMode::DelayAsc;
        assert_eq!(&*list(&store, "ny").unwrap(), &[0, 1]);
        store.proxies.nodes.insert(
            "NY-A".into(),
            ProxyNode {
                delay: Some(12),
                ..Default::default()
            },
        );
        store.refresh_group_delays();
        assert_eq!(&*list(&store, "ny").unwrap(), &[1, 0]);
        store.preferences.hide_unavailable_proxies = true;
        store
            .proxies
            .nodes
            .insert("NY-B".into(), ProxyNode::default());
        assert_eq!(&*list(&store, "ny").unwrap(), &[1]);
        let mut snapshot = store.proxies.clone();
        snapshot.groups[0].all.reverse();
        snapshot.groups[0].all.remove(0);
        store.replace_proxies(snapshot);
        assert_eq!(&*list(&store, "ny").unwrap(), &[0]);
        store.trim_caches_for_lightweight_mode();
        assert!(store.proxy_list.borrow().is_none());
    }

    #[test]
    fn removed_or_background_nodes_do_not_repopulate_animation_state() {
        let mut store = store_with_selectors();
        store.window_open = true;
        store.group_delay_gen.insert("B".into(), 1);
        store.apply_single_node_delay("A", Some(10), None);
        store.apply_single_node_delay("B", Some(20), None);
        store.testing_nodes.insert("B".into());
        let mut snapshot = store.proxies.clone();
        snapshot.groups.retain(|g| g.name != "B");
        store.replace_proxies(snapshot);
        store.apply_single_node_delay("B", Some(30), None);
        assert!(store.group_delay_gen.is_empty());
        assert_eq!(store.node_delay_gen.len(), 1);
        assert_eq!(store.node_delay_gen["A"], 1);
        assert!(store.testing_nodes.contains("B"));
        store.window_open = false;
        store.trim_caches_for_lightweight_mode();
        store.apply_single_node_delay("A", Some(40), None);
        assert_eq!(store.proxies.groups[0].delay, Some(40));
        assert!(store.node_delay_gen.is_empty());
        assert!(store.testing_nodes.contains("B"));
    }
}
