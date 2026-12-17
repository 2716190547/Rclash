---
title: Quickstart
description: First-time setup for Rclash, from installation to verifying live connections.
---

Prepare a working subscription URL or a valid Clash YAML configuration file. Rclash ships the desktop client and core engine; proxy nodes are provided by your own profile.

## 1. Install Rclash

Download the package for your OS and architecture from [Download & Install](../../download/). New installations include the Concord core out of the box.

## 2. Import a Profile

Open **Profiles & Endpoints → Profiles & Overrides**, paste your subscription URL, and click **Add Subscription**. Confirm the imported profile is marked **Active** (click **Set Active** if another profile is selected).

Have a local YAML file or Clash Verge Rev data? See [Profiles & Subscriptions](../profiles/).

## 3. Start the Core & Pick a Node

1. Click **Start Managed Core**. If **Overview** already shows **Connected**, continue to the next step.
2. Select **Rule** mode in **Overview** so traffic is routed according to your profile rules.
3. Open **Proxies**, pick a manual proxy group, run **Test Latency**, and select a responsive node.

## 4. Enable System Proxy

Return to **Overview** and turn on **System Proxy**. Open a new page in your browser, then check **Connections** and search for the domain. Inspect **Matched Rule** and **Proxy Chain** to verify traffic is routed as expected.

If no records appear, verify your browser proxy settings and see [Traffic Takeover & Tracing](../traffic/).
