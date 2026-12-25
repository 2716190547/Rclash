# Rclash

Rclash is a cross-platform proxy client built with Rust and Rune. The native desktop and mobile apps share screens. The Web client controls an existing core. This glossary defines the canonical domain language shared across the core model, backend services, UI, and documentation.

## Language

### Core & Connection

**Core Endpoint**:
A target Concord or Mihomo-compatible control endpoint that Rclash connects to via HTTP/HTTPS, Unix Domain Socket, or Windows Named Pipe.
_Avoid_: Server, host, backend URL

**Managed Core**:
A local core whose lifecycle and runtime configuration are managed by Rclash. Desktop builds use a process or privileged service. Android runs Concord through VpnService.
_Avoid_: Built-in kernel, sidecar service

### Configuration

**Profile**:
A complete proxy configuration entry selectable by the user, sourced from either a remote Subscription or a local YAML file; at most one Profile is the Active Profile at any time.
_Avoid_: Config, YAML, sub

**Subscription**:
A remote URL-backed Profile that can be fetched and refreshed on a schedule and may carry traffic-quota metadata (`Subscription-Userinfo`).
_Avoid_: Remote profile, link, airport URL

**Override**:
A transformation layer applied on top of a Profile—either a YAML Merge or a JavaScript Script, scoped globally or to a specific Profile—without mutating the base Profile.
_Avoid_: Patch, hook, enhancement profile

**Runtime Config**:
The final validated YAML file produced by applying the Override pipeline and Rclash runtime settings to the Active Profile, handed to the core.
_Avoid_: Effective config, merged YAML

### Routing & Traffic

**Routing Mode**:
The Mihomo core's packet-matching strategy: `Rule`, `Global`, or `Direct`.
_Avoid_: Proxy mode, system mode

**Traffic Takeover**:
An OS mechanism that directs local traffic to a proxy. Desktop System Proxy and TUN can be enabled independently. The Android beta supports IPv4 through VpnService. A connection to a remote controller alone leaves local routing unchanged.
_Avoid_: Proxy mode, capture mode

**System Proxy**:
OS network-settings HTTP/SOCKS proxy configuration (with bypass list) used by proxy-aware applications without requiring elevated privileges.
_Avoid_: Global proxy, OS mode

**TUN**:
A virtual network interface created by Mihomo (requiring elevated privileges or `rclash_service`) that transparently captures system-wide TCP/UDP traffic.
_Avoid_: VPN mode, service mode

### Proxies & Rules

**Proxy Group**:
A named routing policy group in Mihomo (such as `Selector`, `URLTest`, `Fallback`, or `LoadBalance`) that chooses among candidate Proxy Nodes or nested groups.
_Avoid_: Policy, outbound group

**Proxy Node**:
An individual outbound proxy server or built-in target (`DIRECT`, `REJECT`) belonging to one or more Proxy Groups, carrying protocol type and measured delay.
_Avoid_: Server, node item, outbound

**Proxy Provider**:
A remote or local external collection of Proxy Nodes dynamically refreshed by Mihomo.
_Avoid_: Node set, remote group

**Rule Provider**:
A remote or local external collection of routing rules dynamically refreshed by Mihomo.
_Avoid_: Rule set
