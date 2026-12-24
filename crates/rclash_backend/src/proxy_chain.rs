//! Compile profile-owned dialer choices after overrides, without editing source YAML.
use crate::OverridePipeline;
use rclash_core::{
    config::{CoreEngine, ProfileIndex, SupportedLocale},
    models::ProxiesSnapshot,
    CoreError,
};
use serde_yaml_ng::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct ChainEdit {
    pub profile_id: String,
    pub landing: String,
    pub upstream: Option<String>,
}

pub struct PreparedChain {
    pub index: ProfileIndex,
    pub route: Option<Vec<String>>,
    doc: Value,
}

pub(crate) fn serialize(doc: &Value) -> Result<String, CoreError> {
    serde_yaml_ng::to_string(doc)
        .map_err(|_| CoreError::Validation("Could not prepare proxy chain".into()))
}

impl PreparedChain {
    pub fn yaml(&self) -> Result<String, CoreError> {
        serialize(&self.doc)
    }
}

/// Only explicit SOCKS5 entries in the merged document can be edited.
/// A dialer provided by the source file must remain owned by that file.
pub fn landing_candidates(
    pipeline: &OverridePipeline,
    index: &ProfileIndex,
) -> Result<Vec<String>, CoreError> {
    let profile = index
        .active_profile_or_first()
        .ok_or_else(|| CoreError::NotFound("Active profile".into()))?;
    let doc = pipeline.static_chain_doc(index, profile, None)?;
    let choices = BTreeMap::new();
    let graph = Graph::new(&doc, &choices)?;
    let mut names = graph
        .entries
        .keys()
        .copied()
        .filter(|name| graph.can_edit_landing(name, &profile.proxy_chains))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    names.sort_unstable();
    Ok(names)
}

pub fn upstream_candidates(
    pipeline: &OverridePipeline,
    index: &ProfileIndex,
    landing: &str,
) -> Result<Vec<String>, CoreError> {
    let profile = index
        .active_profile_or_first()
        .ok_or_else(|| CoreError::NotFound("Active profile".into()))?;
    let doc = pipeline.static_chain_doc(index, profile, None)?;
    let choices = BTreeMap::new();
    let graph = Graph::new(&doc, &choices)?;
    if !graph.can_edit_landing(landing, &profile.proxy_chains) {
        return Err(CoreError::Unsupported(
            "Use a static SOCKS5 node without a source dialer".into(),
        ));
    }
    Ok(graph.candidates(landing))
}

impl ChainEdit {
    /// Rebuild from current inputs on confirmation, never apply a cached preview.
    pub fn prepare(
        &self,
        pipeline: &OverridePipeline,
        current: &ProfileIndex,
        engine: CoreEngine,
        snapshot: Option<&ProxiesSnapshot>,
    ) -> Result<PreparedChain, CoreError> {
        if current
            .active_profile_or_first()
            .is_none_or(|p| p.id != self.profile_id)
        {
            return Err(CoreError::Validation("The managed profile changed".into()));
        }
        let mut index = current.clone();
        let (position, profile) = index
            .profiles
            .iter_mut()
            .enumerate()
            .find(|(_, p)| p.id == self.profile_id)
            .ok_or_else(|| CoreError::NotFound("Profile for proxy chain".into()))?;
        if let Some(name) = &self.upstream {
            validate_engine(engine)?;
            profile
                .proxy_chains
                .insert(self.landing.clone(), name.clone());
        } else if profile.proxy_chains.remove(&self.landing).is_none() {
            return Err(CoreError::Validation(
                "This node has no saved upstream".into(),
            ));
        }
        let doc = pipeline.static_chain_doc(&index, &index.profiles[position], None)?;
        let route = if self.upstream.is_some() {
            let snapshot = snapshot
                .ok_or_else(|| CoreError::Validation("Proxy state is unavailable".into()))?;
            Some(route(&doc, &self.landing, snapshot)?)
        } else {
            None
        };
        Ok(PreparedChain { index, route, doc })
    }
}

pub struct Labels {
    pub edit: &'static str,
    pub remove: &'static str,
    pub preview: &'static str,
    pub choose: &'static str,
    pub apply: &'static str,
    pub limit: &'static str,
    pub local: &'static str,
    pub target: &'static str,
}

pub fn labels(locale: SupportedLocale) -> Labels {
    if locale == SupportedLocale::ZhCn {
        Labels {
            edit: "设置前置出口",
            remove: "移除前置出口",
            preview: "预览链路",
            choose: "选择节点或策略组",
            apply: "应用链路",
            limit: "控制器延迟不包含路径证明",
            local: "本机",
            target: "目标",
        }
    } else {
        Labels {
            edit: "Set upstream",
            remove: "Remove upstream",
            preview: "Preview chain",
            choose: "Choose a node or selector",
            apply: "Apply chain",
            limit: "Controller latency does not verify the route",
            local: "This device",
            target: "Target",
        }
    }
}

/// Resolve the route in dial order. A group's current member must be an
/// explicit member of the validated runtime configuration.
fn route(doc: &Value, landing: &str, snapshot: &ProxiesSnapshot) -> Result<Vec<String>, CoreError> {
    let choices = BTreeMap::new();
    let graph = Graph::new(doc, &choices)?;
    let mut path = Vec::new();
    let mut name = landing;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(name) {
            return Err(chain_error(&path, name, "cycle"));
        }
        let edges = graph.edges(name, &path)?;
        path.push(name);
        if matches!(graph.entries.get(name), Some(Entry::Group(_))) {
            name = snapshot
                .groups
                .iter()
                .find(|group| group.name == name)
                .map(|group| group.now.as_str())
                .filter(|selected| edges.contains(selected))
                .ok_or_else(|| chain_error(&path, name, "the current group member is unknown"))?;
        } else if let Some(upstream) = edges.first() {
            name = upstream;
        } else {
            break;
        }
    }
    Ok(path.into_iter().rev().map(str::to_owned).collect())
}

pub fn describe_route(route: &[String], labels: &Labels) -> String {
    std::iter::once(labels.local)
        .chain(route.iter().map(String::as_str))
        .chain([labels.target])
        .collect::<Vec<_>>()
        .join(" → ")
}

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

    // The static document already contains saved chains. A dialer that came
    // from the profile itself must remain owned by the source YAML.
    fn can_edit_landing(&self, name: &str, saved: &BTreeMap<String, String>) -> bool {
        let Some((&key, Entry::Node(_, node))) = self.entries.get_key_value(name) else {
            return false;
        };
        self.edges(key, &[]).is_ok()
            && (node.get("dialer-proxy").is_none() || saved.contains_key(name))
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
        match self.entries.get(name).copied() {
            Some(Entry::Node(_, node))
                if node.get("type").and_then(Value::as_str) == Some("socks5") =>
            {
                if let Some(upstream) = self.choices.get(name) {
                    if node.get("dialer-proxy").is_some() {
                        return Err(fail(
                            "an existing dialer-proxy conflicts with the profile choice",
                        ));
                    }
                    Ok(vec![upstream.as_str()])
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

    // Walk dependencies backwards once per editor, including inactive group members.
    fn candidates(&self, landing: &str) -> Vec<String> {
        let mut parents: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut blocked = HashSet::new();
        let mut pending = vec![landing];
        for &name in self.entries.keys() {
            match self.edges(name, &[]) {
                Ok(edges) => {
                    for target in edges {
                        parents.entry(target).or_default().push(name);
                        if !self.entries.contains_key(target) {
                            pending.push(name);
                        }
                    }
                }
                Err(_) => pending.push(name),
            }
        }
        while let Some(name) = pending.pop() {
            if blocked.insert(name) {
                pending.extend(parents.remove(name).unwrap_or_default());
            }
        }
        let mut names: Vec<_> = self
            .entries
            .keys()
            .copied()
            .filter(|name| !blocked.contains(name))
            .map(str::to_owned)
            .collect();
        names.sort_unstable();
        names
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
    fn manager_and_node_menu_agree_on_editable_destinations() {
        let dir = tempfile::tempdir().unwrap();
        let store = crate::ProfileStore::new(rclash_core::config::AppPaths {
            config_dir: dir.path().join("cfg"),
            data_dir: dir.path().join("data"),
        });
        let mut index = ProfileIndex::default();
        let raw = YAML.replace("proxy-groups:", "  - {name: Fixed, type: socks5, dialer-proxy: Entry}\n  - {name: Other, type: http}\nproxy-groups:");
        store
            .create_local_profile(&mut index, "Local", &raw)
            .unwrap();
        index.profiles[0]
            .proxy_chains
            .insert("Exit".into(), "Hop".into());
        let pipeline = OverridePipeline::new(store);
        assert_eq!(
            landing_candidates(&pipeline, &index).unwrap(),
            ["Entry", "Exit", "Hop"]
        );
        assert!(upstream_candidates(&pipeline, &index, "Exit").is_ok());
        for name in ["Fixed", "Other", "Select", "Missing"] {
            assert!(upstream_candidates(&pipeline, &index, name).is_err());
        }
    }

    #[test]
    fn candidates_exclude_inactive_and_indirect_returns_to_landing() {
        let mut doc = serde_yaml_ng::from_str(YAML).unwrap();
        inject(&mut doc, &[("Exit".into(), "Select".into())].into()).unwrap();
        let choices = BTreeMap::new();
        let graph = Graph::new(&doc, &choices).unwrap();
        assert_eq!(graph.candidates("Hop"), ["Entry"]);
        assert_eq!(graph.candidates("Exit"), ["Entry", "Hop", "Select"]);
    }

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
        let mut snapshot = ProxiesSnapshot::default();
        snapshot.groups.push(rclash_core::models::ProxyGroup {
            name: "Select".into(),
            now: "Hop".into(),
            ..Default::default()
        });
        assert_eq!(
            route(&doc, "Exit", &snapshot).unwrap(),
            ["Entry", "Hop", "Select", "Exit"]
        );
        snapshot.groups[0].now = "Entry".into();
        assert_eq!(
            route(&doc, "Exit", &snapshot).unwrap(),
            ["Entry", "Select", "Exit"]
        );
        snapshot.groups[0].now = "DIRECT".into();
        assert!(route(&doc, "Exit", &snapshot).is_err());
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
