---
title: Profiles & Subscriptions
description: Add remote subscriptions, edit local YAML files, or migrate from Clash Verge Rev.
---

Open **Profiles & Endpoints → Profiles & Overrides**. You can store multiple profiles, with one marked **Active** at a time.

## Add a Remote Subscription

1. Paste the full subscription URL and give it a clear name.
2. Choose a fetch strategy. Start with **Auto Fallback**. **Direct Fetch** works when your local network can reach the URL directly; **Proxy Fetch** routes the request through an active proxy.
3. Click **Add Subscription** and wait for it to appear in the list. Click **Set Active** when ready to switch.

Use **Update Subscription** whenever upstream nodes change. To keep custom rules across updates, see [Profile Overrides](../overrides/).

:::caution
Subscription URLs often contain access credentials. Redact full URLs, tokens, and node details before sharing screenshots or logs.
:::

## Use Local YAML

Choose **New Local Profile**, click **Open in External Editor**, paste your YAML configuration, and save. Return to Rclash, activate the profile, and verify the proxy groups and node list.

## Migrate from Clash Verge Rev

1. Keep your existing setup intact and click **Import Clash Verge** (specify the portable directory first if using a portable build).
2. Review the **Clash Verge Import Report** for imported counts, skipped items, and override scripts or rules.
3. Activate the desired profile. Ensure both clients do not compete for the same port or system proxy toggle before starting.

To attach to an already running core instead, use [Core Endpoints](../cores/#connect-to-an-existing-core).
