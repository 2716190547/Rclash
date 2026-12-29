---
title: FAQ
description: Troubleshoot subscriptions, core engines, port conflicts, routing, and installation.
---

## Connected, but my browser has no traffic?

**Connected** means Rclash can communicate with the core. Open a new page and look up the domain in **Connections → All**.

- **No record** — Check whether the browser uses the system proxy. Check **Home → System Proxy** and **Settings → Local core → System Proxy Bypass**. For apps that ignore system settings, see [terminal proxy and TUN](../traffic/).
- **A DIRECT record** — The request reached the core. Check the mode, matched rule and current [group selection](../proxies/).
- **Only a remote endpoint is connected on your phone** — Check the system VPN status and [verify a new request on the device](../mobile/).

## Why are there no nodes after importing a subscription?

Check that the URL returned a Clash profile and confirm the **Active** badge. In **Proxies**, clear the search and turn off **Hide Timeout**. If fetching failed, check the [subscription error codes](../profiles/). Offline mobile devices show static nodes only.

## Did the latency test or the exit IP lookup fail?

Hover over the latency button for the error. Concord reports HTTP 504 for timeouts and 503 for failed tests. If every node times out, check the test URL and timeout in **Settings → Latency Test**.

The exit IP uses a separate lookup. Read the error under the address, then open a new page and [trace its route](../traffic/). A single failed lookup cannot tell you whether all routes are down.

## Port conflict on startup?

[Connect to an existing core](../cores/) if one is already running. To run both, choose a free mixed port for the new core in **Settings → Local core** and update apps that use a manually configured port.

## Core missing after an update?

Upgrades preserve your engine choice. Check **Settings → Local core → Resolved Core Binary**. Select bundled Concord or [download the selected engine](../cores/).

## How do I report an issue?

Note your OS, Rclash version, core name and version, active mixed port, outbound mode, and reproduction steps. Check **Logs** around the failure timestamp, redact subscription URLs, secrets, and personal paths, and open an issue on [GitHub Issues](https://github.com/2716190547/Rclash/issues).

## Community

Join the Chinese-language QQ Group: **547372391** for general discussion and troubleshooting. For bug reports and feature requests, please use [GitHub Issues](https://github.com/2716190547/Rclash/issues).
