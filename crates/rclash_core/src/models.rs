use serde::{Deserialize, Deserializer, Serialize, Serializer};
use smol_str::SmolStr;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

/// Deserializes JSON `null` as `T::default()` for resilient Mihomo API parsing.
fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

mod arc_str_serde {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::sync::Arc;

    pub fn serialize<S: Serializer>(value: &Arc<str>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(value)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Arc<str>, D::Error> {
        let value = Option::<String>::deserialize(deserializer)?;
        Ok(value.map_or_else(|| Arc::from(""), Arc::from))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreEndpoint {
    pub id: String,
    pub name: String,
    pub transport: EndpointTransport,
    pub secret: Option<String>,
    #[serde(default)]
    pub is_auto_discovered: bool,
    #[serde(default)]
    pub is_verge_managed: bool,
    #[serde(default)]
    pub allow_runtime_config_patch: Option<bool>,
}

impl CoreEndpoint {
    pub fn short_label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.clone();
        }
        match &self.transport {
            EndpointTransport::Http { base_url, .. } => base_url.clone(),
            EndpointTransport::UnixSocket { path } => path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unix.sock")
                .to_string(),
            EndpointTransport::NamedPipe { path } => path.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EndpointTransport {
    Http {
        base_url: String,
        #[serde(default)]
        tls_mode: TlsMode,
    },
    UnixSocket {
        path: PathBuf,
    },
    NamedPipe {
        path: String,
    },
}

impl EndpointTransport {
    /// Returns true iff the endpoint is an HTTP/HTTPS controller on a non-loopback host.
    pub fn is_remote(&self) -> bool {
        match self {
            EndpointTransport::UnixSocket { .. } | EndpointTransport::NamedPipe { .. } => false,
            EndpointTransport::Http { base_url, .. } => {
                let without_scheme = base_url
                    .split_once("://")
                    .map(|(_, rest)| rest)
                    .unwrap_or(base_url);
                let authority = without_scheme
                    .split(['/', '?', '#'])
                    .next()
                    .unwrap_or(without_scheme);
                let host_port = authority
                    .rsplit_once('@')
                    .map(|(_, hp)| hp)
                    .unwrap_or(authority);
                let host = if let Some(rest) = host_port.strip_prefix('[') {
                    rest.split(']').next().unwrap_or(rest)
                } else {
                    host_port.split(':').next().unwrap_or(host_port)
                };
                !matches!(
                    host.to_ascii_lowercase().as_str(),
                    "127.0.0.1" | "localhost" | "::1" | ""
                )
            }
        }
    }

    pub fn transport_badge(&self) -> &'static str {
        match self {
            EndpointTransport::Http { base_url, .. } => {
                if base_url.to_ascii_lowercase().starts_with("https://") {
                    "HTTPS"
                } else {
                    "HTTP"
                }
            }
            EndpointTransport::UnixSocket { .. } => "UDS",
            EndpointTransport::NamedPipe { .. } => "Pipe",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum TlsMode {
    #[default]
    SystemRoots,
    CustomCaPem {
        pem_path: PathBuf,
    },
    InsecureLan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndpointDiscoveryState {
    Ready { version: CoreVersion },
    RequiresSecret,
    Unreachable { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredEndpoint {
    pub endpoint: CoreEndpoint,
    pub state: EndpointDiscoveryState,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum EndpointHealth {
    Connected,
    Reconnecting,
    RequiresSecret,
    #[default]
    Disconnected,
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RoutingMode {
    #[default]
    Rule,
    Global,
    Direct,
}

impl RoutingMode {
    pub const ALL: [RoutingMode; 3] = [RoutingMode::Rule, RoutingMode::Global, RoutingMode::Direct];

    /// Wire representation expected by Mihomo `PATCH /configs`.
    pub fn as_mihomo_str(self) -> &'static str {
        match self {
            RoutingMode::Rule => "rule",
            RoutingMode::Global => "global",
            RoutingMode::Direct => "direct",
        }
    }
}

impl Serialize for RoutingMode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_mihomo_str())
    }
}

impl<'de> Deserialize<'de> for RoutingMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        match s.trim().to_ascii_lowercase().as_str() {
            "rule" => Ok(RoutingMode::Rule),
            "global" => Ok(RoutingMode::Global),
            "direct" => Ok(RoutingMode::Direct),
            other => Err(serde::de::Error::unknown_variant(
                other,
                &["rule", "global", "direct"],
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum LogLevel {
    Silent,
    Error,
    Warning,
    #[default]
    Info,
    Debug,
}

impl LogLevel {
    pub const ALL: [LogLevel; 5] = [
        LogLevel::Silent,
        LogLevel::Error,
        LogLevel::Warning,
        LogLevel::Info,
        LogLevel::Debug,
    ];

    pub fn as_mihomo_str(self) -> &'static str {
        match self {
            LogLevel::Silent => "silent",
            LogLevel::Error => "error",
            LogLevel::Warning => "warning",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
        }
    }
}

impl Serialize for LogLevel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_mihomo_str())
    }
}

impl<'de> Deserialize<'de> for LogLevel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        match s.trim().to_ascii_lowercase().as_str() {
            "silent" => Ok(LogLevel::Silent),
            "error" => Ok(LogLevel::Error),
            "warning" | "warn" => Ok(LogLevel::Warning),
            "info" => Ok(LogLevel::Info),
            "debug" | "trace" => Ok(LogLevel::Debug),
            other => Err(serde::de::Error::unknown_variant(
                other,
                &["silent", "error", "warning", "info", "debug"],
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TrafficTakeover {
    pub system_proxy: bool,
    pub tun: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CoreVersion {
    pub meta: bool,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default)]
pub struct TunConfig {
    pub enable: bool,
    pub device: String,
    pub stack: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", default)]
pub struct CoreConfig {
    pub mixed_port: u16,
    pub port: u16,
    pub socks_port: u16,
    pub allow_lan: bool,
    pub ipv6: bool,
    pub mode: RoutingMode,
    pub log_level: LogLevel,
    pub tun: Option<TunConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct CoreConfigPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<RoutingMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_lan: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv6: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_level: Option<LogLevel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mixed_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tun: Option<TunConfigPatch>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct TunConfigPatch {
    pub enable: bool,
}

// Mihomo sends a history array, but only its last reading determines current latency.
fn latest_delay<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    #[derive(Deserialize)]
    struct Reading {
        #[serde(default)]
        delay: u32,
    }

    struct History;
    impl<'de> serde::de::Visitor<'de> for History {
        type Value = Option<u32>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a delay history array or null")
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            let mut last = None;
            while let Some(reading) = seq.next_element::<Reading>()? {
                last = Some(reading.delay);
            }
            Ok(last.filter(|&delay| delay > 0))
        }
    }
    deserializer.deserialize_any(History)
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct ProxyItem {
    pub name: SmolStr,
    #[serde(rename = "type")]
    pub proxy_type: SmolStr,
    pub now: Option<String>,
    #[serde(deserialize_with = "null_as_default")]
    pub all: Vec<SmolStr>,
    #[serde(rename = "history", deserialize_with = "latest_delay")]
    pub delay: Option<u32>,
    pub alive: bool,
    pub udp: bool,
    pub hidden: bool,
}

pub type ProxyCandidates = Arc<[SmolStr]>;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProxyGroup {
    pub name: String,
    pub group_type: String,
    pub now: String,
    pub all: ProxyCandidates,
    pub hidden: bool,
    pub delay: Option<u32>,
}

pub const AUTO_NODE_PREFIX: &str = "⚡ Rclash Auto · ";

pub fn is_auto_node_for(group: &str, node: &str) -> bool {
    node.strip_prefix(AUTO_NODE_PREFIX) == Some(group)
}

impl ProxyGroup {
    pub fn is_auto_node(&self, node: &str) -> bool {
        is_auto_node_for(&self.name, node)
    }

    pub fn pin_auto_node(&mut self) {
        if self.name == "GLOBAL" && self.all.iter().any(|n| n.starts_with(AUTO_NODE_PREFIX)) {
            self.all = self
                .all
                .iter()
                .filter(|n| !n.starts_with(AUTO_NODE_PREFIX))
                .cloned()
                .collect();
        } else if self.is_selector() {
            if let Some(i) = self.all.iter().position(|name| self.is_auto_node(name)) {
                if i > 0 {
                    Arc::make_mut(&mut self.all)[..=i].rotate_right(1);
                }
            }
        }
    }

    pub fn is_selector(&self) -> bool {
        self.group_type.eq_ignore_ascii_case("Selector")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProxyNode {
    pub node_type: SmolStr,
    pub alive: bool,
    pub udp: bool,
    pub delay: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProxiesSnapshot {
    pub groups: Vec<ProxyGroup>,
    pub nodes: BTreeMap<SmolStr, ProxyNode>,
}

const MAX_GROUP_HOPS: usize = 8;

/// The selection path borrows its names from the snapshot and the requested node.
pub struct ResolvedProxy<'a> {
    names: [&'a str; MAX_GROUP_HOPS + 1],
    len: usize,
    pub delay: Option<u32>,
}

impl<'a> ResolvedProxy<'a> {
    pub fn chain(&self) -> &[&'a str] {
        &self.names[..self.len]
    }

    pub fn leaf(&self) -> &'a str {
        self.names[self.len - 1]
    }
}

// Fold the /proxies object into its final node index as Serde reads it. Only
// groups need ordering once GLOBAL and the rest of the map have arrived.
#[derive(Default)]
struct SnapshotBuilder {
    nodes: BTreeMap<SmolStr, ProxyNode>,
    groups: BTreeMap<SmolStr, ProxyGroup>,
    candidates: HashSet<ProxyCandidates>,
    // Long names first seen in a group can precede their node in the wire map.
    pending_names: HashSet<SmolStr>,
}

impl SnapshotBuilder {
    fn candidates(&mut self, mut names: Vec<SmolStr>) -> ProxyCandidates {
        if let Some(existing) = self.candidates.get(names.as_slice()) {
            return existing.clone();
        }
        for name in &mut names {
            if name.is_heap_allocated() {
                if let Some((known, _)) = self.nodes.get_key_value(name.as_str()) {
                    *name = known.clone();
                } else if let Some(known) = self.pending_names.get(name.as_str()) {
                    *name = known.clone();
                } else {
                    self.pending_names.insert(name.clone());
                }
            }
        }
        let names: ProxyCandidates = names.into();
        self.candidates.insert(names.clone());
        names
    }

    fn insert(&mut self, mut key: SmolStr, item: ProxyItem) {
        if !item.all.is_empty() || item.now.is_some() {
            let group = ProxyGroup {
                name: if item.name.is_empty() {
                    key.to_string()
                } else {
                    item.name.to_string()
                },
                group_type: item.proxy_type.to_string(),
                now: item.now.unwrap_or_default(),
                all: self.candidates(item.all),
                hidden: item.hidden,
                delay: item.delay,
            };
            self.groups.insert(key.clone(), group);
        } else if !self.groups.is_empty() {
            // Match BTreeMap deserialization for a repeated key changing kind.
            self.groups.remove(key.as_str());
        }
        if key.is_heap_allocated() {
            if let Some(known) = self.pending_names.take(key.as_str()) {
                key = known;
            }
        }
        self.nodes.insert(
            key,
            ProxyNode {
                node_type: item.proxy_type,
                alive: item.alive,
                udp: item.udp,
                delay: item.delay,
            },
        );
    }

    fn finish(self) -> ProxiesSnapshot {
        let Self {
            nodes,
            groups: mut group_items,
            ..
        } = self;
        let mut groups = Vec::with_capacity(group_items.len());
        let global = group_items.remove("GLOBAL");
        if let Some(global) = &global {
            // Removing on first use skips duplicate and non-group entries in GLOBAL.all.
            groups.extend(global.all.iter().filter_map(|key| group_items.remove(key)));
        }
        groups.extend(group_items.into_values());
        groups.extend(global);
        let has_auto = groups
            .iter()
            .any(|g| g.hidden && g.name.starts_with(AUTO_NODE_PREFIX));
        for group in &mut groups {
            if has_auto {
                group.pin_auto_node();
            }
            group.delay = nodes
                .get(group.now.as_str())
                .and_then(|n| n.delay)
                .or(group.delay);
        }

        let mut snapshot = ProxiesSnapshot { groups, nodes };
        snapshot.recompute_group_delays();
        snapshot
    }
}

impl<'de> Deserialize<'de> for ProxiesSnapshot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Proxies;
        impl<'de> serde::de::Visitor<'de> for Proxies {
            type Value = ProxiesSnapshot;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a Mihomo proxy map")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut builder = SnapshotBuilder::default();
                while let Some((key, item)) = map.next_entry()? {
                    builder.insert(key, item);
                }
                Ok(builder.finish())
            }
        }
        deserializer.deserialize_map(Proxies)
    }
}

impl ProxiesSnapshot {
    pub fn from_mihomo_map(proxies: BTreeMap<String, ProxyItem>) -> Self {
        let mut builder = SnapshotBuilder::default();
        for (key, item) in proxies {
            builder.insert(key.into(), item);
        }
        builder.finish()
    }

    pub fn resolve_proxy<'a>(&'a self, name: &'a str) -> ResolvedProxy<'a> {
        ProxyResolver {
            snapshot: self,
            groups: None,
        }
        .resolve(name)
    }

    /// Share a borrowed index across a batch. Tiny group lists use the linear path.
    pub fn batch_resolver(&self) -> ProxyResolver<'_> {
        let groups = (self.groups.len() > 8).then(|| {
            let mut index = HashMap::with_capacity(self.groups.len());
            for group in &self.groups {
                // As in iter().find(), the first group with a given name wins.
                index.entry(group.name.as_str()).or_insert(group);
            }
            index
        });
        ProxyResolver {
            snapshot: self,
            groups,
        }
    }

    pub fn resolve_node_delay(&self, name: &str) -> Option<u32> {
        self.resolve_proxy(name).delay
    }

    /// Recomputes every group's `delay` (and matching node entry) from its resolved leaf node.
    pub fn recompute_group_delays(&mut self) {
        let delays: Vec<_> = {
            let resolver = self.batch_resolver();
            self.groups
                .iter()
                .map(|group| resolver.resolve(&group.name).delay)
                .collect()
        };
        for (group, delay) in self.groups.iter_mut().zip(delays) {
            group.delay = delay;
            if let (Some(node), Some(delay)) = (self.nodes.get_mut(group.name.as_str()), delay) {
                node.delay = Some(delay);
            }
        }
    }
}

pub struct ProxyResolver<'snapshot> {
    snapshot: &'snapshot ProxiesSnapshot,
    groups: Option<HashMap<&'snapshot str, &'snapshot ProxyGroup>>,
}

impl<'snapshot> ProxyResolver<'snapshot> {
    /// Follow up to eight selections. The deepest available latency wins, with
    /// a node's own measurement taking precedence over its group fallback.
    pub fn resolve<'a>(&self, name: &'a str) -> ResolvedProxy<'a>
    where
        'snapshot: 'a,
    {
        let mut resolved = ResolvedProxy {
            names: [name; MAX_GROUP_HOPS + 1],
            len: 1,
            delay: None,
        };
        // As before, the eighth hop is part of the displayed path but its
        // destination is beyond the latency lookup's depth limit.
        for _ in 0..MAX_GROUP_HOPS {
            let current = resolved.leaf();
            let delay = self.snapshot.nodes.get(current).and_then(|node| node.delay);
            let group = match &self.groups {
                Some(groups) => groups.get(current).copied(),
                None => self.snapshot.groups.iter().find(|g| g.name == current),
            };
            let Some(group) = group else {
                resolved.delay = delay.or(resolved.delay);
                break;
            };
            resolved.delay = delay.or(group.delay).or(resolved.delay);
            let next = group.now.trim();
            if next.is_empty() || resolved.chain().contains(&next) {
                break;
            }
            resolved.names[resolved.len] = next;
            resolved.len += 1;
        }
        resolved
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubscriptionUserinfo {
    #[serde(alias = "Upload")]
    pub upload: u64,
    #[serde(alias = "Download")]
    pub download: u64,
    #[serde(alias = "Total")]
    pub total: u64,
    #[serde(alias = "Expire")]
    pub expire: Option<i64>,
}

impl SubscriptionUserinfo {
    /// Parses HTTP `Subscription-Userinfo` header (e.g. `upload=123; download=456; total=789; expire=1700000000`).
    pub fn parse_header(header: &str) -> Option<Self> {
        let mut info = Self::default();
        let mut found_any = false;
        for part in header.split(';') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                let val_str = v.trim();
                match key.as_str() {
                    "upload" => {
                        if let Ok(n) = val_str.parse::<u64>() {
                            info.upload = n;
                            found_any = true;
                        }
                    }
                    "download" => {
                        if let Ok(n) = val_str.parse::<u64>() {
                            info.download = n;
                            found_any = true;
                        }
                    }
                    "total" => {
                        if let Ok(n) = val_str.parse::<u64>() {
                            info.total = n;
                            found_any = true;
                        }
                    }
                    "expire" => {
                        if let Ok(n) = val_str.parse::<i64>() {
                            info.expire = Some(n);
                            found_any = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        found_any.then_some(info)
    }

    pub fn used_bytes(&self) -> u64 {
        self.upload.saturating_add(self.download)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProxyProvider {
    pub name: String,
    pub vehicle_type: String,
    pub updated_at: Option<String>,
    #[serde(rename = "proxies", deserialize_with = "count_json_array")]
    pub proxy_count: usize,
    #[serde(
        alias = "subscription-info",
        alias = "subscription_info",
        alias = "SubscriptionInfo"
    )]
    pub subscription_info: Option<SubscriptionUserinfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RuleProvider {
    pub name: String,
    pub vehicle_type: String,
    pub behavior: String,
    pub updated_at: Option<String>,
    pub rule_count: u64,
}

/// Rarely displayed connection metadata boxed out of `ConnectionRecord` to keep
/// snapshot arrays and active tables compact.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConnectionDetail {
    pub conn_type: SmolStr,
    pub source_ip: SmolStr,
    pub destination_ip: SmolStr,
    pub source_port: SmolStr,
    pub destination_port: SmolStr,
    pub process_path: Box<str>,
    pub remote_destination: SmolStr,
}

impl ConnectionDetail {
    pub fn is_empty(&self) -> bool {
        self.conn_type.is_empty()
            && self.source_ip.is_empty()
            && self.destination_ip.is_empty()
            && self.source_port.is_empty()
            && self.destination_port.is_empty()
            && self.process_path.is_empty()
            && self.remote_destination.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConnectionMetadata {
    pub network: SmolStr,
    pub host: SmolStr,
    pub process: SmolStr,
    pub detail: Option<Box<ConnectionDetail>>,
}

impl ConnectionMetadata {
    pub fn conn_type(&self) -> &str {
        self.detail.as_deref().map_or("", |d| d.conn_type.as_str())
    }

    pub fn source_ip(&self) -> &str {
        self.detail.as_deref().map_or("", |d| d.source_ip.as_str())
    }

    pub fn destination_ip(&self) -> &str {
        self.detail
            .as_deref()
            .map_or("", |d| d.destination_ip.as_str())
    }

    pub fn source_port(&self) -> &str {
        self.detail
            .as_deref()
            .map_or("", |d| d.source_port.as_str())
    }

    pub fn destination_port(&self) -> &str {
        self.detail
            .as_deref()
            .map_or("", |d| d.destination_port.as_str())
    }

    pub fn process_path(&self) -> &str {
        self.detail.as_deref().map_or("", |d| &d.process_path)
    }

    pub fn remote_destination(&self) -> &str {
        self.detail
            .as_deref()
            .map_or("", |d| d.remote_destination.as_str())
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct WireConnectionMetadata<'a> {
    network: SmolStr,
    #[serde(rename = "type")]
    conn_type: SmolStr,
    #[serde(rename = "sourceIP")]
    source_ip: SmolStr,
    #[serde(rename = "destinationIP")]
    destination_ip: SmolStr,
    source_port: SmolStr,
    destination_port: SmolStr,
    host: SmolStr,
    process: SmolStr,
    process_path: std::borrow::Cow<'a, str>,
    remote_destination: SmolStr,
}

impl Serialize for ConnectionMetadata {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let d = self.detail.as_deref();
        let wire = WireConnectionMetadata {
            network: self.network.clone(),
            conn_type: d.map_or_else(SmolStr::default, |d| d.conn_type.clone()),
            source_ip: d.map_or_else(SmolStr::default, |d| d.source_ip.clone()),
            destination_ip: d.map_or_else(SmolStr::default, |d| d.destination_ip.clone()),
            source_port: d.map_or_else(SmolStr::default, |d| d.source_port.clone()),
            destination_port: d.map_or_else(SmolStr::default, |d| d.destination_port.clone()),
            host: self.host.clone(),
            process: self.process.clone(),
            process_path: std::borrow::Cow::Borrowed(d.map_or("", |d| &d.process_path)),
            remote_destination: d.map_or_else(SmolStr::default, |d| d.remote_destination.clone()),
        };
        wire.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ConnectionMetadata {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = WireConnectionMetadata::<'de>::deserialize(deserializer)?;
        let detail = ConnectionDetail {
            conn_type: wire.conn_type,
            source_ip: wire.source_ip,
            destination_ip: wire.destination_ip,
            source_port: wire.source_port,
            destination_port: wire.destination_port,
            process_path: wire.process_path.into_owned().into_boxed_str(),
            remote_destination: wire.remote_destination,
        };
        Ok(Self {
            network: wire.network,
            host: wire.host,
            process: wire.process,
            detail: (!detail.is_empty()).then(|| Box::new(detail)),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectionRecord {
    #[serde(with = "arc_str_serde")]
    pub id: Arc<str>,
    pub metadata: ConnectionMetadata,
    pub upload: u64,
    pub download: u64,
    pub start: Box<str>,
    #[serde(deserialize_with = "null_as_default")]
    pub chains: Box<[SmolStr]>,
    pub rule: SmolStr,
    #[serde(rename = "rulePayload")]
    pub rule_payload: SmolStr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionStatusFilter {
    #[default]
    Active,
    Closed,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnectionSortColumn {
    Host,
    Network,
    Chain,
    Rule,
    Upload,
    Download,
    Speed,
    Start,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

/// Live selections follow an ID. A selection made in history stays on the
/// exact occurrence even if the controller reuses that ID in the same second.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionKey {
    pub id: Arc<str>,
    pub closed_sequence: Option<u64>,
}

impl From<&str> for ConnectionKey {
    fn from(id: &str) -> Self {
        Self {
            id: Arc::from(id),
            closed_sequence: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConnectionRow {
    pub record: ConnectionRecord,
    pub active: bool,
    pub upload_speed: u64,
    pub download_speed: u64,
    pub closed_at_secs: Option<u64>,
    pub closed_sequence: Option<u64>,
}

fn address_label(ip: &str, port: &str) -> String {
    if ip.is_empty() || port.is_empty() {
        return ip.to_owned();
    }
    if ip.contains(':') && !ip.starts_with('[') {
        format!("[{ip}]:{port}")
    } else {
        format!("{ip}:{port}")
    }
}

impl ConnectionRow {
    pub fn key(&self) -> ConnectionKey {
        ConnectionKey {
            id: self.record.id.clone(),
            closed_sequence: self.closed_sequence,
        }
    }

    pub fn process_label(&self) -> String {
        let meta = &self.record.metadata;
        let path = meta.process_path();
        if path.is_empty() {
            meta.process.to_string()
        } else if meta.process.is_empty() {
            path.to_owned()
        } else {
            format!("{} ({path})", meta.process)
        }
    }

    pub fn source_label(&self) -> String {
        let meta = &self.record.metadata;
        address_label(meta.source_ip(), meta.source_port())
    }

    pub fn destination_label(&self) -> String {
        let meta = &self.record.metadata;
        let dst_ip = meta.destination_ip();
        if dst_ip.is_empty() {
            meta.remote_destination().to_owned()
        } else {
            address_label(dst_ip, meta.destination_port())
        }
    }

    pub fn display_host(&self) -> &str {
        let meta = &self.record.metadata;
        if !meta.host.is_empty() {
            &meta.host
        } else if !meta.destination_ip().is_empty() {
            meta.destination_ip()
        } else {
            meta.remote_destination()
        }
    }

    pub fn total_speed(&self) -> u64 {
        self.upload_speed.saturating_add(self.download_speed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConnectionSnapshot {
    pub memory: Option<u64>,
    pub download_total: u64,
    pub upload_total: u64,
    #[serde(deserialize_with = "null_as_default")]
    pub connections: Vec<ConnectionRecord>,
}

/// Counts items in a JSON array (or `null` as `0`) without allocating elements.
fn count_json_array<'de, D>(deserializer: D) -> Result<usize, D::Error>
where
    D: Deserializer<'de>,
{
    struct CountVisitor;
    impl<'de> serde::de::Visitor<'de> for CountVisitor {
        type Value = usize;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a JSON array or null")
        }

        fn visit_unit<E>(self) -> Result<usize, E> {
            Ok(0)
        }

        fn visit_none<E>(self) -> Result<usize, E> {
            Ok(0)
        }

        fn visit_some<D>(self, deserializer: D) -> Result<usize, D::Error>
        where
            D: Deserializer<'de>,
        {
            deserializer.deserialize_seq(self)
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<usize, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            let mut count = 0usize;
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                count += 1;
            }
            Ok(count)
        }
    }
    deserializer.deserialize_any(CountVisitor)
}

/// Lightweight `/connections` summary that avoids allocating per-connection records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConnectionTotals {
    pub memory: Option<u64>,
    pub download_total: u64,
    pub upload_total: u64,
    #[serde(rename = "connections", deserialize_with = "count_json_array")]
    pub active_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleEntry {
    #[serde(rename = "type")]
    pub rule_type: SmolStr,
    pub payload: SmolStr,
    pub proxy: SmolStr,
    pub size: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrafficSample {
    pub up: u64,
    pub down: u64,
    #[serde(rename = "upTotal", skip_serializing_if = "Option::is_none")]
    pub upload_total: Option<u64>,
    #[serde(rename = "downTotal", skip_serializing_if = "Option::is_none")]
    pub download_total: Option<u64>,
    #[serde(skip_deserializing)]
    pub timestamp_secs: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MemorySample {
    pub inuse: u64,
    pub oslimit: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LogEntry {
    #[serde(rename = "type")]
    pub level: LogLevel,
    pub payload: String,
    #[serde(skip_deserializing)]
    pub timestamp_secs: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubscriptionSchedule {
    pub disabled: bool,
    pub custom_minutes: Option<u64>,
    pub checked_at: Option<u64>,
    pub failed_at: Option<u64>,
    pub failures: u8,
}

impl SubscriptionSchedule {
    pub fn minutes(&self, suggested: Option<u64>) -> Option<u64> {
        if self.disabled {
            return None;
        }
        Some(
            [self.custom_minutes, suggested]
                .into_iter()
                .flatten()
                .find(|minutes| (1..=525600).contains(minutes))
                .unwrap_or(1440),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProfileKind {
    Subscription {
        url: String,
        #[serde(default)]
        update_interval_mins: Option<u64>,
        #[serde(default)]
        schedule: SubscriptionSchedule,
        #[serde(default)]
        user_agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proxy_mode: Option<crate::config::SubscriptionProxyMode>,
        #[serde(default)]
        userinfo: Option<SubscriptionUserinfo>,
    },
    Local {
        file_name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub kind: ProfileKind,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub overrides: Vec<Override>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub proxy_chains: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverrideKind {
    YamlMerge,
    JsScript,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Override {
    pub id: String,
    pub name: String,
    pub kind: OverrideKind,
    pub file_name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_policy_prefers_valid_custom_period() {
        let mut policy = SubscriptionSchedule::default();
        assert_eq!(policy.minutes(Some(0)), Some(1440));
        assert_eq!(policy.minutes(Some(u64::MAX)), Some(1440));
        policy.custom_minutes = Some(0);
        assert_eq!(policy.minutes(Some(120)), Some(120));
        policy.custom_minutes = Some(30);
        assert_eq!(policy.minutes(Some(120)), Some(30));
        policy.disabled = true;
        assert_eq!(policy.minutes(Some(120)), None);
    }

    fn make_item(
        name: &str,
        proxy_type: &str,
        now: Option<&str>,
        all: Vec<&str>,
        delay: Option<u32>,
    ) -> ProxyItem {
        ProxyItem {
            name: name.into(),
            proxy_type: proxy_type.into(),
            now: now.map(str::to_string),
            all: all.into_iter().map(SmolStr::from).collect(),
            delay,
            alive: true,
            udp: true,
            hidden: false,
        }
    }

    #[test]
    fn connection_labels_keep_process_and_ipv6_addresses_readable() {
        let row = ConnectionRow {
            record: ConnectionRecord {
                metadata: ConnectionMetadata {
                    process: "Safari".into(),
                    detail: Some(Box::new(ConnectionDetail {
                        process_path: "/Applications/Safari.app".into(),
                        source_ip: "192.0.2.8".into(),
                        source_port: "49152".into(),
                        destination_ip: "2001:db8::8".into(),
                        destination_port: "443".into(),
                        ..Default::default()
                    })),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(row.process_label(), "Safari (/Applications/Safari.app)");
        assert_eq!(row.source_label(), "192.0.2.8:49152");
        assert_eq!(row.destination_label(), "[2001:db8::8]:443");
    }

    #[test]
    fn groups_share_only_identical_ordered_candidates() {
        let snapshot = ProxiesSnapshot::from_mihomo_map(BTreeMap::from([
            (
                "A".into(),
                make_item("A", "Selector", Some("x"), vec!["x", "y"], None),
            ),
            (
                "B".into(),
                make_item("B", "URLTest", Some("y"), vec!["x", "y"], None),
            ),
            (
                "C".into(),
                make_item("C", "Selector", Some("y"), vec!["y", "x"], None),
            ),
        ]));
        let [a, b, c] = snapshot.groups.as_slice() else {
            panic!("expected three groups");
        };
        assert!(Arc::ptr_eq(&a.all, &b.all));
        assert_ne!(a.now, b.now);
        assert_eq!(c.all.as_ref(), ["y", "x"]);
    }

    #[test]
    fn global_order_uses_map_keys_once_and_keeps_unlisted_groups_sorted() {
        let mut map = BTreeMap::new();
        for name in ["B", "A", "C"] {
            map.insert(
                name.to_owned(),
                make_item(name, "Selector", Some("Leaf"), vec![], None),
            );
        }
        map.insert(
            "D".into(),
            make_item("Alias", "Selector", Some("Leaf"), vec![], None),
        );
        map.insert(
            "Leaf".into(),
            make_item("Leaf", "VLESS", None, vec![], Some(34)),
        );
        map.insert(
            "GLOBAL".into(),
            make_item(
                "GLOBAL",
                "Selector",
                Some("C"),
                vec!["D", "Leaf", "GLOBAL", "C", "D", "missing"],
                None,
            ),
        );
        let snapshot = ProxiesSnapshot::from_mihomo_map(map);
        let names: Vec<_> = snapshot.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Alias", "C", "A", "B", "GLOBAL"]);
        assert_eq!(snapshot.groups.last().unwrap().delay, Some(34));
    }

    #[test]
    fn resolves_nested_group_chain_and_propagates_leaf_delay() {
        let mut map = BTreeMap::new();
        map.insert(
            "Sanmao".to_string(),
            make_item(
                "Sanmao",
                "Selector",
                Some("Auto"),
                vec!["Auto", "LeafA"],
                None,
            ),
        );
        map.insert(
            "Auto".to_string(),
            make_item(
                "Auto",
                "URLTest",
                Some("LeafA"),
                vec!["LeafA", "LeafB"],
                None,
            ),
        );
        map.insert(
            "LeafA".to_string(),
            make_item("LeafA", "Shadowsocks", None, vec![], Some(142)),
        );
        map.insert(
            "LeafB".to_string(),
            make_item("LeafB", "Shadowsocks", None, vec![], Some(260)),
        );

        let snapshot = ProxiesSnapshot::from_mihomo_map(map);
        assert_eq!(
            snapshot.resolve_proxy("Sanmao").chain(),
            ["Sanmao", "Auto", "LeafA"]
        );
        assert_eq!(snapshot.resolve_node_delay("Sanmao"), Some(142));
        assert_eq!(snapshot.resolve_node_delay("Auto"), Some(142));
        let sanmao = snapshot.groups.iter().find(|g| g.name == "Sanmao").unwrap();
        assert_eq!(sanmao.delay, Some(142));
    }

    #[test]
    fn nested_group_depth_keeps_the_last_hop_and_nearest_available_delay() {
        let mut snapshot = ProxiesSnapshot::default();
        snapshot.groups = (0..10)
            .map(|i| ProxyGroup {
                name: i.to_string(),
                now: format!(" {} ", i + 1),
                delay: Some(100 + i),
                ..Default::default()
            })
            .collect();
        let resolved = snapshot.resolve_proxy("0");
        assert_eq!(resolved.chain().len(), 9);
        assert_eq!(resolved.leaf(), "8");
        assert_eq!(resolved.delay, Some(107));
        snapshot.groups[7].delay = None;
        assert_eq!(snapshot.resolve_node_delay("0"), Some(106));
        snapshot.nodes.insert(
            "7".into(),
            ProxyNode {
                delay: Some(42),
                ..Default::default()
            },
        );
        assert_eq!(snapshot.resolve_node_delay("0"), Some(42));
    }

    #[test]
    fn indexed_batch_matches_single_lookups_including_aliases_and_cycles() {
        let mut snapshot = ProxiesSnapshot::default();
        snapshot.groups = (0..16)
            .map(|i| ProxyGroup {
                name: i.to_string(),
                now: ((i + 1) % 16).to_string(),
                delay: Some(i),
                ..Default::default()
            })
            .collect();
        snapshot.groups[4].now = "2".into();
        snapshot.groups[12].name = "3".into();
        let resolver = snapshot.batch_resolver();
        for group in &snapshot.groups {
            let expected = snapshot.resolve_proxy(&group.name);
            let actual = resolver.resolve(&group.name);
            assert_eq!(actual.chain(), expected.chain());
            assert_eq!(actual.delay, expected.delay);
        }
    }

    #[test]
    fn nested_group_resolution_guards_against_cycles() {
        let mut map = BTreeMap::new();
        map.insert(
            "GroupA".to_string(),
            make_item("GroupA", "Selector", Some("GroupB"), vec!["GroupB"], None),
        );
        map.insert(
            "GroupB".to_string(),
            make_item("GroupB", "Selector", Some("GroupA"), vec!["GroupA"], None),
        );

        let snapshot = ProxiesSnapshot::from_mihomo_map(map);
        assert_eq!(
            snapshot.resolve_proxy("GroupA").chain(),
            ["GroupA", "GroupB"]
        );
        assert_eq!(snapshot.resolve_node_delay("GroupA"), None);
    }
}
