use crate::RowIndices;
use rclash_core::{
    config::{Preferences, ProxySortMode},
    formatting::contains_ignore_ascii_case,
    models::{ProxiesSnapshot, ProxyCandidates, ProxyGroup, ProxyResolver, RoutingMode},
};
use std::{collections::HashMap, sync::Arc};

pub fn indices(
    snapshot: &ProxiesSnapshot,
    group: &ProxyGroup,
    query: &str,
    resolver: &ProxyResolver<'_>,
    prefs: &Preferences,
) -> RowIndices {
    let sort = prefs.proxy_sort_mode;
    let hide_unavailable = prefs.hide_unavailable_proxies;
    if query.is_empty() && !hide_unavailable && sort == ProxySortMode::Default {
        return RowIndices::All(group.all.len());
    }
    let auto_label =
        rclash_core::i18n::I18nStrings::for_locale(prefs.effective_locale()).auto_best_node;
    let mut indices: Vec<_> = group
        .all
        .iter()
        .enumerate()
        .filter(|(_, name)| {
            contains_ignore_ascii_case(
                if group.is_auto_node(name) {
                    auto_label
                } else {
                    name.as_str()
                },
                query,
            )
        })
        .filter(|(_, name)| {
            group.is_auto_node(name)
                || !hide_unavailable
                || snapshot.nodes.get(name.as_str()).is_none_or(|n| n.alive)
                || resolver.resolve(name).delay.is_some()
        })
        .map(|(index, _)| index)
        .collect();
    let pinned = indices
        .first()
        .is_some_and(|&i| group.is_auto_node(&group.all[i]));
    let sortable = &mut indices[usize::from(pinned)..];
    match sort {
        ProxySortMode::Default => {}
        ProxySortMode::DelayAsc => sortable
            .sort_by_cached_key(|&i| resolver.resolve(&group.all[i]).delay.unwrap_or(u32::MAX)),
        ProxySortMode::NameAsc => sortable.sort_by_cached_key(|&i| group.all[i].to_lowercase()),
    }

    RowIndices::Mapped(Arc::new(indices))
}

pub fn toggle_pin(prefs: &mut Preferences, group: String) {
    if let Some(pos) = prefs.pinned_proxy_groups.iter().position(|g| g == &group) {
        prefs.pinned_proxy_groups.remove(pos);
    } else {
        if prefs.pinned_proxy_groups.len() >= 2 {
            prefs.pinned_proxy_groups.remove(0);
        }
        prefs.pinned_proxy_groups.push(group);
    }
}

pub fn ordered_groups<'a>(
    snapshot: &'a ProxiesSnapshot,
    prefs: &Preferences,
) -> Vec<&'a ProxyGroup> {
    let mut groups: Vec<_> = snapshot.groups.iter().filter(|g| !g.hidden).collect();
    let positions: HashMap<_, _> = prefs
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

// Keep location suffixes (e.g. 美国LA) and distinguish otherwise identical protocols.
pub fn quick_node_parts(name: &str) -> Option<(&str, &str)> {
    let (place, protocol) = name.strip_prefix("自定义-")?.rsplit_once('-')?;
    (!place.trim().is_empty()
        && matches!(
            protocol,
            "HY2" | "Reality" | "VMess" | "VLESS" | "Trojan" | "SS" | "TUIC" | "Hysteria2"
        ))
    .then_some((place, protocol))
}

pub fn home_selector_groups<'a>(
    snapshot: &'a ProxiesSnapshot,
    mode: RoutingMode,
    prefs: &Preferences,
) -> Vec<&'a ProxyGroup> {
    let mut groups = ordered_groups(snapshot, prefs);
    groups.retain(|g| g.is_selector());
    // ordered_groups always places GLOBAL last.
    if groups.last().is_some_and(|g| g.name == "GLOBAL") {
        if mode == RoutingMode::Global {
            groups.rotate_right(1);
        } else if groups.len() > 1 {
            groups.pop();
        }
    }
    groups
}

/// Keep tray order and GLOBAL visibility consistent with the quick selector.
pub fn tray_groups(
    snapshot: &ProxiesSnapshot,
    mode: RoutingMode,
    prefs: &Preferences,
) -> Vec<(String, String, ProxyCandidates)> {
    home_selector_groups(snapshot, mode, prefs)
        .into_iter()
        .map(|group| (group.name.clone(), group.now.clone(), group.all.clone()))
        .collect()
}

pub fn home_selector_group<'a>(
    snapshot: &'a ProxiesSnapshot,
    mode: RoutingMode,
    prefs: &Preferences,
    selected: Option<&str>,
) -> Option<&'a ProxyGroup> {
    // A valid explicit selection doesn't need the ordered menu on every frame.
    if let Some(name) = selected {
        if name != "GLOBAL" || mode == RoutingMode::Global {
            if let Some(group) = snapshot
                .groups
                .iter()
                .find(|g| g.name == name && !g.hidden && g.is_selector())
            {
                return Some(group);
            }
        }
    }
    home_selector_groups(snapshot, mode, prefs)
        .into_iter()
        .next()
}

pub fn primary_group<'a>(
    snapshot: &'a ProxiesSnapshot,
    mode: RoutingMode,
    catch_all: Option<&str>,
    prefs: &Preferences,
) -> Option<&'a str> {
    let groups = &snapshot.groups;
    let first_visible = || groups.iter().find(|g| !g.hidden);
    let named = |name: &str| groups.iter().find(|g| g.name == name);
    let group = match mode {
        RoutingMode::Direct => None,
        RoutingMode::Global => named("GLOBAL").or_else(first_visible),
        RoutingMode::Rule => catch_all
            .and_then(named)
            .or_else(|| prefs.pinned_proxy_groups.iter().find_map(|pin| named(pin)))
            .or_else(|| {
                groups
                    .iter()
                    .find(|g| !g.hidden && g.is_selector() && g.name != "GLOBAL")
            })
            .or_else(first_visible),
    };
    group.map(|g| g.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_keeps_last_group_and_selected_node_beyond_old_limits() {
        let snapshot = ProxiesSnapshot {
            groups: (0..10)
                .map(|i| ProxyGroup {
                    name: format!("group-{i}"),
                    group_type: "Selector".into(),
                    hidden: i == 0,
                    now: "node-40".into(),
                    all: (0..41).map(|j| format!("node-{j}").into()).collect(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let groups = tray_groups(&snapshot, RoutingMode::Rule, &Preferences::default());
        assert_eq!(groups.len(), 9);
        assert_eq!(groups[8].0, "group-9");
        assert_eq!(groups[8].2[40], groups[8].1);
        assert!(Arc::ptr_eq(&groups[8].2, &snapshot.groups[9].all));
    }

    #[test]
    fn auto_stays_first_without_changing_selection() {
        let mut group = ProxyGroup {
            name: "Main".into(),
            group_type: "Selector".into(),
            now: "B".into(),
            all: [
                "B".into(),
                "A".into(),
                format!("{}Main", rclash_core::models::AUTO_NODE_PREFIX).into(),
            ]
            .into(),
            ..Default::default()
        };
        group.pin_auto_node();
        let prefs = Preferences {
            proxy_sort_mode: ProxySortMode::NameAsc,
            ..Default::default()
        };
        let snapshot = ProxiesSnapshot::default();
        let rows = indices(&snapshot, &group, "", &snapshot.batch_resolver(), &prefs);
        assert!(group.is_auto_node(&group.all[rows.source(0)]));
        assert_eq!(group.all[rows.source(1)].as_str(), "A");
        assert_eq!(group.now, "B");
    }

    #[test]
    fn pin_limit_and_filtered_sort_preserve_original_indices() {
        let mut prefs = Preferences::default();
        for name in ["one", "two", "three"] {
            toggle_pin(&mut prefs, name.into());
        }
        assert_eq!(prefs.pinned_proxy_groups, ["two", "three"]);
        let snapshot = ProxiesSnapshot::default();
        let group = ProxyGroup {
            all: ["NY-B".into(), "JP".into(), "NY-A".into()].into(),
            ..Default::default()
        };
        let resolver = snapshot.batch_resolver();
        assert!(matches!(
            indices(&snapshot, &group, "", &resolver, &prefs),
            RowIndices::All(3)
        ));
        prefs.proxy_sort_mode = ProxySortMode::NameAsc;
        let rows = indices(&snapshot, &group, "ny", &resolver, &prefs);
        assert_eq!(rows.count(), 2);
        assert_eq!([rows.source(0), rows.source(1)], [2, 0]);
    }
}
