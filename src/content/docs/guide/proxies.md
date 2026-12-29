---
title: Proxies & Routing
description: Probe node latency, switch outbound modes, and understand proxy groups.
---

## Select a Node

Open **Proxies** and locate a manually selectable group. Click **Test Latency**, sort by **Latency**, or enable **Hide Timeout**. After picking a node, verify new requests in **Connections**.

Latency results measure round-trip response time to the probe target; actual download throughput also depends on the destination server and route load.

## Auto select

With managed Concord, enable **Auto select** under **Settings → Latency Test**. Your current route stays selected until you pick **Auto select** in a group on the **Proxies** page. Concord then chooses a route by latency. Select a specific node to return to a fixed route.

Groups that use only dynamic providers omit this option. Static groups need at least two distinct candidate nodes. Direct, reject and usage information entries do not count.

## Outbound Modes

| Mode | How the core handles incoming traffic |
| --- | --- |
| Rule | Evaluates rules in order and routes via direct, proxy group, or reject actions. |
| Global | Routes all traffic through the Global group's active selection. |
| Direct | Sends all traffic directly from your machine without proxying. |

Outbound mode controls how the core routes requests. To send application traffic into the core, configure [System Proxy or TUN](../traffic/).

## Why Groups Switch Automatically

Manual groups use the exact node you pick. Auto-test groups select the fastest available node, while fallback groups switch to a backup when the primary node fails. Groups can be nested; inspect the final exit node under **Connections → Proxy Chain**.

If an existing download continues using a previous node after switching, open a new connection—long-lived streams keep the route established at creation time.

## Set up a proxy chain

Suppose requests should pass through A before B connects to the destination. B is the exit node and A is its upstream.

1. Start managed Concord and open **Proxies → Proxy chains**.
2. Choose B first. It must be a static SOCKS5 node. Then choose A as the upstream, either a static SOCKS5 node or a static `select` group.
3. Check that the preview shows **A → B** and apply the change. Select B in the relevant group, make a fresh request and inspect the chain under **Connections**.

An enabled JavaScript override on the active profile or globally prevents static previews. If B already has a `dialer-proxy` in the source profile, edit it there.
