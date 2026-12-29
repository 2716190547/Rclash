use super::Value;
use rclash_core::{formatting::is_info_pseudo_node, models::AUTO_NODE_PREFIX};
use std::collections::HashSet;

/// Add a hidden Concord group without changing the selector's default member.
pub(super) fn inject(doc: &mut Value, url: &str) {
    let mut occupied = HashSet::new();
    let mut nodes = HashSet::new();
    for proxy in doc["proxies"].as_sequence().into_iter().flatten() {
        let Some(name) = proxy["name"].as_str() else {
            continue;
        };
        occupied.insert(name.to_owned());
        let kind = proxy["type"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(
            kind.as_str(),
            "" | "direct" | "reject" | "reject-drop" | "pass" | "dns"
        ) && !matches!(
            name,
            "DIRECT" | "REJECT" | "REJECT-DROP" | "PASS" | "GLOBAL"
        ) && !is_info_pseudo_node(name)
        {
            nodes.insert(name.to_owned());
        }
    }
    let Some(groups) = doc.get_mut("proxy-groups").and_then(Value::as_sequence_mut) else {
        return;
    };
    occupied.extend(
        groups
            .iter()
            .filter_map(|g| g["name"].as_str().map(str::to_owned)),
    );
    let mut generated = Vec::new();
    for group in groups.iter_mut() {
        if group["type"].as_str() != Some("select") || group["hidden"].as_bool() == Some(true) {
            continue;
        }
        let Some(name) = group["name"].as_str().filter(|s| *s != "GLOBAL") else {
            continue;
        };
        let auto = format!("{AUTO_NODE_PREFIX}{name}");
        if occupied.contains(&auto) {
            continue;
        }
        // A provider-only group has no static first member. Prepending a synthetic
        // member there would silently change its default route.
        let Some(members) = group["proxies"].as_sequence().filter(|v| !v.is_empty()) else {
            continue;
        };
        let candidates: Vec<_> = members
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| nodes.contains(*s))
            .collect();
        let providers = group["use"].as_sequence().is_some_and(|v| !v.is_empty());
        if !providers && (candidates.len() < 2 || candidates.iter().all(|n| n == &candidates[0])) {
            continue;
        }
        let mut policy = serde_yaml_ng::to_value(serde_json::json!({
            "name": auto, "type": "url-test", "hidden": true, "url": url,
            "interval": 300, "tolerance": 50, "lazy": true, "proxies": candidates
        }))
        .expect("plain YAML values");
        if providers {
            for key in ["use", "filter", "exclude-filter", "exclude-type"] {
                if let Some(value) = group.get(key) {
                    policy[key] = value.clone();
                }
            }
        }
        group["proxies"]
            .as_sequence_mut()
            .unwrap()
            .push(Value::String(auto));
        generated.push(policy);
    }
    groups.extend(generated);
}

#[test]
fn preserves_default_and_excludes_non_proxy_members() {
    let mut doc = super::parse_profile(
        r#"
proxies:
  - {name: A, type: ss}
  - {name: B, type: ss}
  - {name: 剩余流量, type: ss}
  - {name: Local, type: direct}
proxy-groups:
  - {name: Small, type: select, proxies: [A, Local]}
  - {name: Main, type: select, proxies: [DIRECT, Small, A, B, 剩余流量, Local]}
"#,
    )
    .unwrap();
    inject(&mut doc, "https://example.org");
    inject(&mut doc, "https://example.org");
    let groups = doc["proxy-groups"].as_sequence().unwrap();
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[1]["proxies"][0].as_str(), Some("DIRECT"));
    assert_eq!(groups[1]["proxies"][6], groups[2]["name"]);
    assert_eq!(
        groups[2]["proxies"],
        serde_yaml_ng::to_value(["A", "B"]).unwrap()
    );
}
