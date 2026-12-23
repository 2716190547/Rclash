---
title: FAQ
description: Troubleshoot subscriptions, core engines, port conflicts, routing, and installation.
---

## Connected, but my browser has no traffic?

**Connected** means Rclash can communicate with the core. Verify **Overview → System Proxy** is enabled and your browser follows system proxy settings. Open a new page and search the domain under **Connections → All**. If it appears as `DIRECT`, check your outbound mode, bypass list, and matched rule.

## No nodes appear after adding a subscription?

Verify the subscription URL is complete and returns a valid Clash configuration. Check which profile is marked **Active**, then clear search filters and disable **Hide Timeout** in **Proxies**. If fetching failed, review [fetch strategies](../profiles/).

## Port conflict on startup?

Check if another core process is already running. Choose **Switch to External Mode** to attach to the existing endpoint, or **Switch to Free Port** to run side-by-side (and update any apps configured with a manual port).

## Core not found after updating?

Upgrades keep your previous core selection. Open **Settings** and check **Resolved Core Path**—you can switch to the bundled Concord core or follow [Cores & Endpoints](../cores/) to download the selected binary.

## How do I report an issue?

Note your OS, Rclash version, core name and version, outbound mode, and reproduction steps. Check **Logs** around the failure timestamp, redact subscription URLs, secrets, and personal paths, and open an issue on [GitHub Issues](https://github.com/2716190547/Rclash/issues).

## Community

Join the Chinese-language QQ Group: **547372391** for general discussion and troubleshooting. For bug reports and feature requests, please use [GitHub Issues](https://github.com/2716190547/Rclash/issues).
