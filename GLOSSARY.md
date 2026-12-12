# Rclash

Rclash is a cross-platform native desktop proxy client and Mihomo core controller built with Rust and GPUI. This glossary defines the canonical domain language shared across the core model, backend services, UI, and documentation.

## Language

### Core & Connection

**Core Endpoint**:
A target Mihomo control endpoint that Rclash connects to via HTTP/HTTPS, Unix Domain Socket, or Windows Named Pipe.
_Avoid_: Server, host, backend URL

**Managed Core**:
A local Mihomo process whose lifecycle, runtime directory, and configuration reload are owned directly by Rclash (Phase 2).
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
The final validated Mihomo YAML file produced by applying the Override pipeline and Rclash runtime settings to the Active Profile, handed to the core.
_Avoid_: Effective config, merged YAML

### Routing & Traffic

**Routing Mode**:
The Mihomo core's packet-matching strategy: `Rule`, `Global`, or `Direct`.
_Avoid_: Proxy mode, system mode

**Traffic Takeover**:
The OS-level mechanism that directs host network traffic into Mihomo—specifically System Proxy and TUN, which can be enabled independently.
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
