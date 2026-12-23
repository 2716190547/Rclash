//! Compile profile-owned dialer choices after overrides, without editing source YAML.
use rclash_core::{config::CoreEngine, CoreError};
use serde_yaml_ng::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn validate_engine(engine: CoreEngine) -> Result<(), CoreError> {
    if engine != CoreEngine::Concord {
        return Err(CoreError::Unsupported(
            "Proxy chains require the supported Concord core".into(),
        ));
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Entry<'a> {
    Node(usize, &'a Value),
    Group(&'a Value),
}

struct Graph<'a> {
    entries: HashMap<&'a str, Entry<'a>>,
    choices: &'a BTreeMap<String, String>,
}

impl<'a> Graph<'a> {
    fn new(doc: &'a Value, choices: &'a BTreeMap<String, String>) -> Result<Self, CoreError> {
        let mut entries = HashMap::new();
        for key in ["proxies", "proxy-groups"] {
            let Some(value) = doc.get(key) else { continue };
            let list = value
                .as_sequence()
                .ok_or_else(|| chain_error(&[], key, "expected a sequence"))?;
            for (index, item) in list.iter().enumerate() {
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty() && name.trim() == *name)
                    .ok_or_else(|| chain_error(&[], key, "missing or ambiguous name"))?;
                let entry = if key == "proxies" {
                    Entry::Node(index, item)
                } else {
                    Entry::Group(item)
                };
                if entries.insert(name, entry).is_some() {
                    return Err(chain_error(&[], name, "duplicate name"));
                }
            }
        }
        Ok(Self { entries, choices })
    }

    fn edges(&self, name: &'a str, path: &[&str]) -> Result<Vec<&'a str>, CoreError> {
        let fail = |why| chain_error(path, name, why);
        if matches!(
            name,
            "DIRECT" | "PASS" | "PASS-RULE" | "COMPATIBLE" | "GLOBAL" | "TAILSCALE" | "REJECT"
        ) || name.starts_with("REJECT-")
        {
            return Err(fail("built-in policies are unsupported"));
        }
        match self.entries.get(name) {
            Some(Entry::Node(_, node))
                if node.get("type").and_then(Value::as_str) == Some("socks5") =>
            {
                if let Some(upstream) = self.choices.get(name) {
                    if node.get("dialer-proxy").is_some() {
                        return Err(fail(
                            "an existing dialer-proxy conflicts with the profile choice",
                        ));
                    }
                    Ok(vec![upstream])
                } else if let Some(upstream) = node.get("dialer-proxy") {
                    let upstream = upstream
                        .as_str()
                        .ok_or_else(|| fail("invalid dialer-proxy"))?;
                    Ok(vec![upstream])
                } else {
                    Ok(Vec::new())
                }
            }
            Some(Entry::Group(group))
                if !self.choices.contains_key(name)
                    && group.get("type").and_then(Value::as_str) == Some("select") =>
            {
                for key in [
                    "include-all",
                    "include-all-proxies",
                    "include-all-providers",
                ] {
                    if group.get(key).is_some_and(|v| v.as_bool() != Some(false)) {
                        return Err(fail("group has implicit members"));
                    }
                }
                if group
                    .get("use")
                    .is_some_and(|v| !v.as_sequence().is_some_and(Vec::is_empty))
                    || group.get("empty-fallback").is_some()
                    || group.get("dialer-proxy").is_some()
                {
                    return Err(fail("group has provider, fallback, or dialer settings"));
                }
                let members = group
                    .get("proxies")
                    .and_then(Value::as_sequence)
                    .filter(|members| !members.is_empty())
                    .ok_or_else(|| fail("group has no explicit members"))?;
                members
                    .iter()
                    .map(|member| member.as_str().ok_or_else(|| fail("invalid group member")))
                    .collect()
            }
            Some(_) => Err(fail(
                "only SOCKS5 nodes and static select groups are supported",
            )),
            None => Err(fail("node or group is missing")),
        }
    }

    fn validate(&self) -> Result<(), CoreError> {
        // Walk every branch, including inactive group members. Keep traversal off the stack
        // because the input and the number of nested groups are controlled by the profile.
        let mut done = HashSet::new();
        for landing in self.choices.keys() {
            let mut path = Vec::new();
            let mut visiting = HashSet::new();
            let mut pending = vec![(landing.as_str(), false)];
            while let Some((name, leaving)) = pending.pop() {
                if leaving {
                    path.pop();
                    visiting.remove(name);
                    done.insert(name);
                } else if !done.contains(name) {
                    if !visiting.insert(name) {
                        return Err(chain_error(&path, name, "cycle"));
                    }
                    let edges = self.edges(name, &path)?;
                    path.push(name);
                    pending.push((name, true));
                    pending.extend(edges.into_iter().rev().map(|next| (next, false)));
                }
            }
        }
        Ok(())
    }
}

fn chain_error(path: &[&str], name: &str, reason: &str) -> CoreError {
    let path = path
        .iter()
        .copied()
        .chain([name])
        .collect::<Vec<_>>()
        .join(" → ");
    CoreError::Validation(format!("Proxy chain {path} ({reason})"))
}

pub(crate) fn inject(doc: &mut Value, choices: &BTreeMap<String, String>) -> Result<(), CoreError> {
    if choices.is_empty() {
        return Ok(());
    }
    let graph = Graph::new(doc, choices)?;
    graph.validate()?;
    let edits: Vec<_> = choices
        .iter()
        .map(|(landing, upstream)| {
            let Entry::Node(index, _) = graph.entries[landing.as_str()] else {
                unreachable!()
            };
            (index, upstream)
        })
        .collect();
    for (index, upstream) in edits {
        doc["proxies"][index]["dialer-proxy"] = Value::String(upstream.clone());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = "proxies:
  - {name: Exit, type: socks5}
  - {name: Hop, type: socks5}
  - {name: Entry, type: socks5}
proxy-groups:
  - {name: Select, type: select, proxies: [Hop, Entry]}
";

    #[test]
    fn multi_hop_group_and_removal_preserve_source() {
        let original: Value = serde_yaml_ng::from_str(YAML).unwrap();
        let mut doc = original.clone();
        let choices = [
            ("Exit".into(), "Select".into()),
            ("Hop".into(), "Entry".into()),
        ]
        .into();
        inject(&mut doc, &choices).unwrap();
        assert_eq!(doc["proxies"][0]["dialer-proxy"].as_str(), Some("Select"));
        assert_eq!(doc["proxies"][1]["dialer-proxy"].as_str(), Some("Entry"));
        assert!(doc["proxy-groups"][0].get("dialer-proxy").is_none());
        let mut removed = original.clone();
        inject(&mut removed, &BTreeMap::new()).unwrap();
        assert_eq!(removed, original);
    }

    #[test]
    fn invalid_paths_leave_yaml_unchanged() {
        let choices = [("Exit".into(), "Select".into())].into();
        for (yaml, path) in [
            (
                YAML.replace("[Hop, Entry]", "[Hop, Exit]"),
                "Exit → Select → Exit",
            ),
            (
                YAML.replace("[Hop, Entry]", "[Hop, Old]"),
                "Exit → Select → Old",
            ),
            (
                YAML.replace(
                    "name: Hop, type: socks5",
                    "name: Hop, type: socks5, dialer-proxy: Exit",
                ),
                "Exit → Select → Hop → Exit",
            ),
            (
                YAML.replace(
                    "name: Exit, type: socks5",
                    "name: Exit, type: socks5, dialer-proxy: Hop",
                ),
                "Exit (an existing",
            ),
            (
                YAML.replace("name: Entry", "name: Hop"),
                "Hop (duplicate name)",
            ),
            (
                YAML.replace("type: select", "type: select, include-all: true"),
                "Exit → Select (group has implicit members)",
            ),
            (
                YAML.replace("name: Hop, type: socks5", "name: Hop, type: ss"),
                "Exit → Select → Hop",
            ),
        ] {
            let original: Value = serde_yaml_ng::from_str(&yaml).unwrap();
            let mut doc = original.clone();
            assert!(inject(&mut doc, &choices)
                .unwrap_err()
                .to_string()
                .contains(path));
            assert_eq!(doc, original);
        }
        let mut doc = serde_yaml_ng::from_str(YAML).unwrap();
        assert!(inject(&mut doc, &[("Exit".into(), "Exit".into())].into()).is_err());
        assert!(validate_engine(CoreEngine::Mihomo).is_err());
    }
}
