---
title: Traffic Takeover & Tracing
description: Choose System Proxy or TUN mode and verify matched rules and exit chains.
---

## System Proxy

Toggle **System Proxy** in **Overview**. Applications that respect OS proxy settings will route through Rclash. If specific domains bypass the core, check **Settings → System Proxy Bypass List**.

## TUN Mode

Some desktop and CLI tools ignore system proxy settings. Enable **TUN Mode** in **Overview** to capture traffic at the virtual network interface level.

TUN requires elevated privileges. Install or update the privileged service when prompted on supported platforms, then verify its status in **Settings → Privileged Service & TUN**. On macOS, Linux, and Windows, Rclash manages the bundled `rclash_service` helper (LaunchDaemon on macOS, native SCM service on Windows) so TUN can run without keeping the desktop app elevated.

## Trace a Connection

1. Watch live upload and download curves in **Overview**.
2. Open **Connections** and filter by domain under **Active** (or switch to **Closed** / **All** for short-lived requests).
3. Click any row to inspect the process, destination host, matched rule, and proxy chain.
4. If a request hit an unexpected group, search the payload in **Rules** to verify rule order and target action.

Closing a connection terminates that active stream; simply trigger a fresh request to re-test updated rules.
