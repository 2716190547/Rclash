---
title: Cores & Endpoints
description: Use the bundled Concord core, download alternative engines, or attach to an existing controller.
---

## Managed Core Mode

In managed mode, Rclash launches and supervises the local core process with your active profile. Official releases bundle Concord by default for fresh installs while preserving saved engine choices on upgrade.

## Updating Concord

Open **Settings → Local core** to see installed and available versions. Rclash checks for stable Concord releases every six hours independently of app updates. In regular managed mode, it downloads updates and restarts the core automatically. If TUN or the privileged service is active, click **Install update** after the download and approve the prompt. If the switch fails, Rclash tries to restore the previous core. Custom channels and binaries set through environment variables are excluded from automatic updates.

## Switch Core Engines

1. Select Mihomo, meow-rs, or clash-rs under **Settings → Local core → Core Engine**.
2. Pick a non-custom channel under **Core Channel** and click **Download / Update Core** (or select the custom channel and provide a local binary path).
3. Verify **Resolved Core Binary** before switching the running engine. Switching restarts the core and interrupts active streams.

Different engines support slightly different YAML fields; keep a working backup profile before switching.

## Connect to an Existing Core

1. Open **Profiles → Core Endpoints**. Click **Connect** next to a listed endpoint or enter a name, controller URL and secret under **Add HTTP/HTTPS Endpoint**.
2. Use the controller port. The mixed port handles proxy traffic. If the controller returns 401, check its secret.
3. Check the mixed port under **Runtime Config (Read-Only)** and the expected groups in **Proxies**. [Trace a new connection](../traffic/) to see whether a local app is using that core.

For browser access, use the [web controller](../web/).
