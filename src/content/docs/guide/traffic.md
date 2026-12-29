---
title: System Proxy, TUN & Connections
description: Choose System Proxy or TUN mode and verify matched rules and exit chains.
---

## System Proxy

Toggle **System Proxy** in **Home**. Applications that respect OS proxy settings will route through Rclash. If specific domains bypass the core, check **Settings → Local core → System Proxy Bypass**.

## Use a proxy in one terminal

Choose **Settings → Privileged Service & TUN → Copy Shell Export**. Check the port against the active mixed port and paste the command into Bash or Zsh. It sets `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY` for that session. Launch a tool that honors those variables from the same terminal and check **Connections**.

## TUN Mode

Some desktop and CLI tools ignore system proxy settings. Enable **TUN Mode** in **Home** to capture traffic at the virtual network interface level.

TUN requires elevated privileges. Install or update the privileged service when prompted on supported platforms, then verify its status in **Settings → Privileged Service & TUN**. On macOS, Linux, and Windows, Rclash manages the bundled `rclash_service` helper (LaunchDaemon on macOS, native SCM service on Windows) so TUN can run without keeping the desktop app elevated.

- **Windows** checks for active IPv4 tunnel routes. If a conflict appears, use the adapter name to identify the other tunnel. Approve UAC prompts for first installation, service repairs or core synchronization.
- **macOS** reloads service-managed Concord in place when you toggle TUN, preserving the mixed port and system proxy settings. The service keeps managing the current core after you turn TUN off. The next start uses regular user privileges if TUN stays off.

With a local managed core running, use **Settings → Privileged Service & TUN → Inspect runtime config** to check the status reported by the core. Trace an actual request to confirm traffic from a particular app. For name resolution issues, see [DNS & Privacy](../dns/).

## Trace a Connection

1. Watch live upload and download curves in **Home**.
2. Open **Connections** and filter by domain under **Active** (or switch to **Closed** / **All** for short-lived requests).
3. Click any row to inspect the process, destination host, matched rule, and proxy chain.
4. If a request hit an unexpected group, search the payload in **Rules** to verify rule order and target action.

Closing a connection terminates that active stream; simply trigger a fresh request to re-test updated rules.
