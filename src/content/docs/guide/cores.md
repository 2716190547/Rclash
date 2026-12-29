---
title: Cores & Endpoints
description: Use the bundled Concord core, download alternative engines, or attach to an existing controller.
---

## Managed Core Mode

In managed mode, Rclash launches and supervises the local core process with your active profile. Official releases bundle Concord by default for fresh installs while preserving saved engine choices on upgrade.

## Updating Concord

Open **Settings → Local core** to see installed and available versions. Rclash checks for stable Concord releases every six hours independently of app updates. In regular managed mode, it downloads updates and restarts the core automatically. If TUN or the privileged service is active, click **Install update** after the download and approve the prompt. If the switch fails, Rclash tries to restore the previous core.

## Switch Core Engines

1. Select Mihomo, meow-rs, or clash-rs under **Settings → Local core → Core Engine**.
2. Pick a non-custom channel under **Core Channel** and click **Download / Update Core** (or select the custom channel and provide a local binary path).
3. Verify **Resolved Core Path** before switching the running engine. Switching restarts the core and interrupts active streams.

Different engines support slightly different YAML fields; keep a working backup profile before switching.

## Connect to an Existing Core

Open **Profiles & Endpoints → Core Endpoints**, click **Rescan Local**, choose a detected endpoint, and click **Connect**. You can also use **Add HTTP/HTTPS Endpoint** to enter a custom name, controller URL, and secret.

Use the core's controller port (not the mixed proxy port). If you see a `401` prompt, verify the controller secret and click **Unlock Connection**.
