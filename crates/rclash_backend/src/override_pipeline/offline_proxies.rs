use super::{CoreError, OverridePipeline, ProfileIndex, Value};
use rclash_core::models::{ProxiesSnapshot, ProxyCandidates, ProxyGroup, ProxyNode};
use std::collections::HashSet;

impl OverridePipeline {
    /// Only the names and protocol labels are needed by the disconnected proxy page.
    /// Use the same overrides as activation, without fetching providers or staging files.
    pub fn offline_proxies(
        &self,
        index: &ProfileIndex,
        auto_url: Option<&str>,
    ) -> Result<ProxiesSnapshot, CoreError> {
        let profile = index
            .active_profile_or_first()
            .ok_or_else(|| CoreError::NotFound("Active profile".into()))?;
        let mut doc = self.static_chain_doc(index, profile, None)?;
        if let Some(url) = auto_url {
            super::auto_best::inject(&mut doc, url);
        }
        Ok(snapshot(&doc))
    }
}

fn sequence<'a>(doc: &'a Value, key: &str) -> &'a [Value] {
    doc.get(key)
        .and_then(Value::as_sequence)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn snapshot(doc: &Value) -> ProxiesSnapshot {
    let mut result = ProxiesSnapshot::default();
    let mut names = Vec::new();
    let mut lists = HashSet::<ProxyCandidates>::new();
    for section in ["proxies", "proxy-groups"] {
        for entry in sequence(doc, section) {
            let Some(name) = entry
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let kind = entry.get("type").and_then(Value::as_str).unwrap_or("Proxy");
            let node = result.nodes.entry(name.into());
            if section == "proxies" {
                names.push(node.key().clone());
            }
            node.or_insert_with(|| ProxyNode {
                node_type: kind.into(),
                udp: entry.get("udp").and_then(Value::as_bool) == Some(true),
                // Unknown liveness must survive the hide-unavailable filter.
                alive: true,
                ..Default::default()
            });
            if section == "proxy-groups" && kind.eq_ignore_ascii_case("select") && name != "GLOBAL"
            {
                let members: Vec<_> = sequence(entry, "proxies")
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|s| {
                        result
                            .nodes
                            .get_key_value(s)
                            .map_or_else(|| s.into(), |(key, _)| key.clone())
                    })
                    .collect();
                if !members.is_empty() {
                    let all = lists.get(members.as_slice()).cloned().unwrap_or_else(|| {
                        let list = ProxyCandidates::from(members);
                        lists.insert(list.clone());
                        list
                    });
                    result.groups.push(ProxyGroup {
                        name: name.into(),
                        group_type: "Selector".into(),
                        all,
                        hidden: entry.get("hidden").and_then(Value::as_bool) == Some(true),
                        ..Default::default()
                    });
                }
            }
        }
    }
    // Flat node lists and profiles with only dynamic groups still have browsable nodes.
    if !names.is_empty() {
        result.groups.push(ProxyGroup {
            name: "GLOBAL".into(),
            group_type: "Selector".into(),
            all: lists.take(names.as_slice()).unwrap_or_else(|| names.into()),
            ..Default::default()
        });
    }
    for group in &mut result.groups {
        group.pin_auto_node();
    }
    result
}

#[test]
fn identical_lists_share_storage_without_sorting() {
    let doc = super::parse_profile(
        r#"
proxies: [{name: B}, {name: A}]
proxy-groups:
  - {name: First, type: select, proxies: [B, A]}
  - {name: Second, type: select, proxies: [B, A]}
  - {name: Reverse, type: select, proxies: [A, B]}
"#,
    )
    .unwrap();
    let groups = snapshot(&doc).groups;
    assert!(std::sync::Arc::ptr_eq(&groups[0].all, &groups[1].all));
    assert!(std::sync::Arc::ptr_eq(&groups[0].all, &groups[3].all));
    assert_eq!(groups[2].all[0], "A");
    assert_eq!(groups[0].all[0], "B");
}

#[test]
fn offline_nodes_keep_file_order_and_do_not_invent_provider_members() {
    let doc = super::parse_profile(
        r#"
proxies:
  - {name: B, type: socks5, udp: true, password: private}
  - {name: A, type: http}
proxy-groups:
  - {name: Auto, type: url-test, proxies: [A, B]}
  - {name: Pick, type: select, proxies: [Auto, B, DIRECT]}
  - {name: Remote, type: select, use: [provider]}
"#,
    )
    .unwrap();
    let result = snapshot(&doc);
    assert_eq!(result.groups.len(), 2);
    assert_eq!(result.groups[0].name, "Pick");
    assert_eq!(result.groups[0].all[0], "Auto");
    assert_eq!(result.groups[1].name, "GLOBAL");
    assert_eq!(result.groups[1].all[0], "B");
    assert!(result.nodes["B"].udp);
    assert!(result
        .groups
        .iter()
        .all(|g| g.now.is_empty() && g.delay.is_none()));
    assert!(!format!("{result:?}").contains("private"));
    let remote = super::parse_profile("proxy-providers: {remote: {type: http}}").unwrap();
    assert!(snapshot(&remote).groups.is_empty());
}
