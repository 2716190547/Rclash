---
title: Quickstart
description: First-time setup for Rclash, from installation to verifying live connections.
---

| Platform | Start here |
| --- | --- |
| macOS, Windows, Linux | Follow the desktop steps below or [connect to an existing core](../cores/). |
| Android, iOS | [Scan a subscription and start the mobile VPN](../mobile/) |
| Browser | [Host the web UI and connect to a remote controller](../web/) |

For the desktop steps below, bring a subscription URL or Clash YAML profile. Rclash does not supply nodes.

## 1. Install Rclash

Download the package for your OS and architecture from [Download & Install](../../download/). New installations include the Concord core out of the box.

## 2. Import a Profile

Open **Profiles → Profiles & Overrides**, paste your subscription URL, and click **Add Subscription**. Confirm the imported profile is marked **Active** (click **Activate** if another profile is selected).

Have a local YAML file or data from Clash Verge, Clash Verge Rev or FlClash? See [Profiles & Subscriptions](../profiles/).

## 3. Start the Core & Pick a Node

1. Click **Start Proxy** on **Home**. If **Home** already shows **Connected**, continue to the next step.
2. Select **Rule** mode in **Home** so traffic is routed according to your profile rules.
3. Open **Proxies**, pick a manual proxy group, run **Test Latency**, and select a responsive node.

## 4. Enable System Proxy

Return to **Home** and turn on **System Proxy**. Open a new page in your browser, then check **Connections** and search for the domain. Inspect the **Rule** and **Chain** columns to verify traffic is routed as expected.

If no records appear, verify your browser proxy settings and see [Traffic Takeover & Tracing](../traffic/).
