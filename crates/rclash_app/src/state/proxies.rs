use super::*;
use rclash_core::formatting::contains_ignore_ascii_case;

pub(super) struct ProxyList {
    group: String,
    query: String,
    sort: ProxySortMode,
    hide_unavailable: bool,
    indices: Arc<[usize]>,
}

impl AppStore {
    pub(super) fn replace_proxies(&mut self, snapshot: ProxiesSnapshot) {
        self.quick_nodes.get_mut().take();
        self.proxy_list.get_mut().take();
        if !self.node_delay_gen.is_empty() || !self.group_delay_gen.is_empty() {
            let groups: HashSet<_> = snapshot.groups.iter().map(|g| g.name.as_str()).collect();
            self.group_delay_gen.retain(|name, _| groups.contains(name.as_str()));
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
        let mut indices: Vec<_> = group.all.iter().enumerate()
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
        if cached.as_ref().is_some_and(|list| {
            list.hide_unavailable || list.sort == ProxySortMode::DelayAsc
        }) {
            *cached = None;
        }
    }

    /// None uses group.all directly, so scrolling an unfiltered group only
    /// reads the visible rows. Only the last filtered or sorted list is kept.
    pub(crate) fn proxy_list_indices(&self, group: &ProxyGroup, query: &str) -> Option<Arc<[usize]>> {
        let sort = self.preferences.proxy_sort_mode;
        let hide_unavailable = self.preferences.hide_unavailable_proxies;
        let mut cache = self.proxy_list.borrow_mut();
        if query.is_empty() && !hide_unavailable && sort == ProxySortMode::Default {
            *cache = None;
            return None;
        }
        if let Some(list) = cache.as_ref() {
            if list.group == group.name && list.query.eq_ignore_ascii_case(query)
                && list.sort == sort && list.hide_unavailable == hide_unavailable
            {
                return Some(list.indices.clone());
            }
        }

        let mut indices: Vec<_> = group.all.iter().enumerate()
            .filter(|(_, name)| contains_ignore_ascii_case(name, query))
            .filter(|(_, name)| {
                !hide_unavailable
                    || self.proxies.nodes.get(name.as_str()).is_none_or(|n| n.alive)
                    || self.proxies.resolve_node_delay(name).is_some()
            })
            .map(|(index, _)| index)
            .collect();
        match sort {
            ProxySortMode::Default => {}
            ProxySortMode::DelayAsc => indices.sort_by_cached_key(|&i| {
                self.proxies.resolve_node_delay(&group.all[i]).unwrap_or(u32::MAX)
            }),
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
                if let Some(group) = self.proxies.groups.iter().find(|g| {
                    &g.name == name && !g.hidden && g.is_selector()
                }) {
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

    pub fn select_proxy(&mut self, group: String, node: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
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
            let (tx, rx) = async_channel::bounded(1);
            bridge.spawn(async move {
                let _ = tx.send(backend.select_proxy(g_c, n_c).await).await;
            });
            cx.spawn(async move |this, cx| {
                if let Ok(Err(err)) = rx.recv().await {
                    let _ = this.update(cx, |store, cx| {
                        store.last_error = Some(err.to_string());
                        cx.notify();
                    });
                }
            })
            .detach();
        } else {
            cx.spawn(async move |this, cx| {
                if let Err(err) = backend.select_proxy(g_c, n_c).await {
                    let _ = this.update(cx, |store, cx| {
                        store.last_error = Some(err.to_string());
                        cx.notify();
                    });
                }
            })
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
            || (self.testing_groups.contains(group_name)
                && !self.streaming_testing_groups.contains(group_name))
    }

    pub(crate) fn group_delay_state(&self, chain: &[&str]) -> (bool, u64) {
        let group = chain[0];
        let mut testing = self.testing_groups.contains(group)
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
        self.group_delay_state(self.proxies.resolve_proxy(group_name).chain()).0
    }

    pub fn group_delay_generation(&self, group_name: &str) -> u64 {
        self.group_delay_state(self.proxies.resolve_proxy(group_name).chain()).1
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
        const GROUP_DELAY_TEST_CONCURRENCY: usize = 24;

        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        if !self.testing_groups.insert(group.clone()) {
            return;
        }

        let url = self.preferences.delay_test_url.clone();
        let timeout_ms = self.preferences.delay_test_timeout_ms;
        let epoch = self.telemetry_epoch;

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
                if batch_members.insert(name.clone()) && self.testing_nodes.insert(member.clone()) {
                    nodes_to_test.push(name);
                }
            }
            if nodes_to_test.is_empty() {
                self.testing_groups.remove(&group);
                return;
            }
            self.streaming_testing_groups.insert(group.clone());
            Self::notify_proxy_nodes(cx);

            let (tx, rx) = async_channel::bounded(GROUP_DELAY_TEST_CONCURRENCY * 2);
            bridge.spawn(async move {
                futures::stream::iter(nodes_to_test)
                    .for_each_concurrent(Some(GROUP_DELAY_TEST_CONCURRENCY), |node_name| {
                        let backend = backend.clone();
                        let url = url.clone();
                        let tx = tx.clone();
                        async move {
                            if tx.is_closed() {
                                return;
                            }
                            let res = backend
                                .test_proxy_delay(node_name.to_string(), url, timeout_ms)
                                .await;
                            let _ = tx.send((node_name, res)).await;
                        }
                    })
                    .await;
            });

            cx.spawn(async move |this, cx| {
                let mut any_succeeded = false;
                let mut first_fatal_err: Option<String> = None;

                let mut batch = Vec::new();
                while let Ok(first) = rx.recv().await {
                    batch.push(first);
                    while let Ok(next) = rx.try_recv() {
                        batch.push(next);
                    }

                    let keep_going = this
                        .update(cx, |store, cx| {
                            if store.telemetry_epoch != epoch {
                                return false;
                            }
                            for (name, node_res) in batch.drain(..) {
                                store.testing_nodes.remove(name.as_ref());
                                let delay = match node_res {
                                    Ok(ms) => {
                                        any_succeeded = true;
                                        (ms > 0).then_some(ms)
                                    }
                                    Err(err) => {
                                        if matches!(err, CoreError::Unauthorized | CoreError::Transport(_))
                                            && first_fatal_err.is_none()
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
                            true
                        })
                        .unwrap_or(false);

                    if !keep_going {
                        return;
                    }
                }

                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    if !any_succeeded {
                        if let Some(err) = first_fatal_err {
                            store.last_error = Some(err);
                        }
                    }
                    store.finish_group_delay(group, cx);
                });
            })
            .detach();
            return;
        }

        Self::notify_proxy_nodes(cx);
        let clash_rs =
            self.capabilities.is_managed && self.preferences.core_engine == CoreEngine::ClashRs;
        let group_name = group.clone();
        let (tx, rx) = async_channel::bounded(1);

        bridge.spawn(async move {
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
            let res = if read_history {
                backend
                    .get_proxies()
                    .await
                    .map(|snapshot| (Default::default(), Some(snapshot)))
            } else {
                res.map(|delays| (delays, None))
            };
            let _ = tx.send(res).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    match res {
                        Ok((_, Some(snapshot))) => store.replace_proxies(snapshot),
                        Ok((delays, None)) => {
                            for (name, delay) in delays {
                                if let Some(node) = store.proxies.nodes.get_mut(&name) {
                                    node.delay = (delay > 0).then_some(delay);
                                    store.bump_node_delay(&name);
                                }
                            }
                            store.refresh_group_delays();
                        }
                        Err(err) => {
                            store.last_error = Some(err.to_string());
                        }
                    }
                    store.finish_group_delay(group, cx);
                });
            }
        })
        .detach();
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
        if !self.testing_nodes.insert(node_name.clone()) {
            return;
        }
        Self::notify_proxy_nodes(cx);

        let is_group = self.proxies.groups.iter().any(|g| g.name == node_name);
        let leaf_fallback = if is_group {
            let leaf = self.proxies.resolve_proxy(&node_name).leaf();
            (leaf != node_name && Self::is_proxy_delay_testable(leaf)).then(|| leaf.to_owned())
        } else {
            None
        };

        let url = self.preferences.delay_test_url.clone();
        let timeout_ms = self.preferences.delay_test_timeout_ms;
        let epoch = self.telemetry_epoch;
        let node_c = node_name.clone();
        let (tx, rx) = async_channel::bounded(1);

        bridge.spawn(async move {
            let mut res = backend
                .test_proxy_delay(node_c, url.clone(), timeout_ms)
                .await;
            if let (Err(CoreError::HttpStatus { status, .. }), Some(leaf)) = (&res, leaf_fallback) {
                if matches!(*status, 400 | 404 | 501) {
                    res = backend.test_proxy_delay(leaf, url, timeout_ms).await;
                }
            }
            let _ = tx.send(res).await;
        });

        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    if store.telemetry_epoch != epoch {
                        return;
                    }
                    store.testing_nodes.remove(&node_name);
                    let delay = match res {
                        Ok(ms) if ms > 0 => Some(ms),
                        Ok(_) => None,
                        Err(err) => {
                            if matches!(err, CoreError::Unauthorized | CoreError::Transport(_)) {
                                store.last_error = Some(err.to_string());
                            }
                            None
                        }
                    };
                    store.apply_single_node_delay(&node_name, delay, None);
                    store.refresh_group_delays();
                    Self::notify_proxy_nodes(cx);
                });
            }
        })
        .detach();
    }

    pub fn primary_outbound_group_name(&self) -> Option<String> {
        match self.core_config.mode {
            RoutingMode::Direct => None,
            RoutingMode::Global => self
                .proxies
                .groups
                .iter()
                .find(|g| g.name == "GLOBAL")
                .or_else(|| self.proxies.groups.iter().find(|g| !g.hidden))
                .map(|g| g.name.clone()),
            RoutingMode::Rule => {
                if let Some(match_target) = self
                    .rules
                    .iter()
                    .find(|r| {
                        r.rule_type.eq_ignore_ascii_case("Match")
                            || r.rule_type.eq_ignore_ascii_case("Final")
                    })
                    .map(|r| r.proxy.as_str())
                    .filter(|proxy| self.proxies.groups.iter().any(|g| g.name == *proxy))
                {
                    return Some(match_target.to_string());
                }
                if let Some(pinned) = self
                    .preferences
                    .pinned_proxy_groups
                    .iter()
                    .find(|pin| self.proxies.groups.iter().any(|g| &g.name == *pin))
                {
                    return Some(pinned.clone());
                }
                self.proxies
                    .groups
                    .iter()
                    .find(|g| !g.hidden && g.is_selector() && g.name != "GLOBAL")
                    .or_else(|| self.proxies.groups.iter().find(|g| !g.hidden))
                    .map(|g| g.name.clone())
            }
        }
    }

    pub fn active_outbound_chain(&self) -> (Option<String>, Vec<String>, Option<u32>) {
        let Some(group) = self.primary_outbound_group_name() else {
            return (None, Vec::new(), None);
        };
        let resolved = self.proxies.resolve_proxy(&group);
        let chain = resolved.chain().iter().map(|&name| name.to_owned()).collect();
        let delay = resolved.delay;
        (Some(group), chain, delay)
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

    pub fn refresh_proxy_provider(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let Some(bridge) = cx.try_global::<TokioBridge>().cloned() else {
            return;
        };
        self.refreshing_proxy_providers.insert(name.clone());
        cx.notify();
        let n_c = name.clone();
        let (tx, rx) = async_channel::bounded(1);
        bridge.spawn(async move {
            let res = backend.refresh_proxy_provider(n_c).await;
            let _ = tx.send(res).await;
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.recv().await {
                let _ = this.update(cx, |store, cx| {
                    store.refreshing_proxy_providers.remove(&name);
                    if res.is_ok() {
                        store.refresh_all_snapshot(cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with_selectors() -> AppStore {
        let dir = tempfile::tempdir().unwrap();
        let mut store = AppStore::new(Preferences::default(), AppPaths {
            config_dir: dir.path().join("cfg"),
            data_dir: dir.path().join("data"),
        });
        store.proxies.groups = ["A", "B", "GLOBAL"].into_iter().map(|name| ProxyGroup {
            name: name.into(),
            group_type: "Selector".into(),
            ..Default::default()
        }).collect();
        store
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
            store.proxy_list_indices(&store.proxies.groups[0], query)
        };
        assert!(list(&store, "").is_none());
        store.preferences.proxy_sort_mode = ProxySortMode::NameAsc;
        let names = list(&store, "ny").unwrap();
        assert_eq!(&*names, &[1, 0]);
        store.refresh_group_delays();
        assert!(Arc::ptr_eq(&names, &list(&store, "NY").unwrap()));
        store.preferences.proxy_sort_mode = ProxySortMode::DelayAsc;
        assert_eq!(&*list(&store, "ny").unwrap(), &[0, 1]);
        store.proxies.nodes.insert("NY-A".into(), ProxyNode {
            delay: Some(12), ..Default::default()
        });
        store.refresh_group_delays();
        assert_eq!(&*list(&store, "ny").unwrap(), &[1, 0]);
        store.preferences.hide_unavailable_proxies = true;
        store.proxies.nodes.insert("NY-B".into(), ProxyNode::default());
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
