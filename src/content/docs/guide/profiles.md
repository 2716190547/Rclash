---
title: Profiles & Subscriptions
description: Schedule subscription refreshes, diagnose fetch errors or migrate from Clash Verge, Clash Verge Rev or FlClash.
---

On desktop, open **Profiles → Profiles & Overrides**. Store multiple profiles and look for the **Active** badge to see which one the core uses. For QR codes and phone VPN setup, see the [mobile guide](../mobile/).

## Add a subscription or local YAML

- **Subscription URL** — Open **New / Import**, paste the complete URL and click **Add Subscription**. Expand **Advanced** first to set a name, fetch strategy or `User-Agent`.
- **Local file** — Choose **New Local Profile**, paste the YAML into the editor and save. You can also use **Open External**.

If another profile is active, click **Activate** on the one you want. Check its groups under [Proxies](../proxies/). Use [profile overrides](../overrides/) to keep custom rules across subscription updates.

## Schedule refreshes

Click **Refresh** on a subscription card to fetch it now. On the same card, toggle automatic updates, change the interval and check the last result and next check time. In a narrow window, open **⋯** first. A failed refresh keeps the previous profile.

To change how a subscription is fetched, click **⋯**, edit the options, click **Save** and refresh once. Scheduled updates use the same per-subscription settings.

| Symptom | Next step |
| --- | --- |
| Direct fetch returns HTTP 403 | **Auto** retries once through a local proxy if its port is available. If it still fails, check access rights, the provider's required `User-Agent` and exit restrictions. |
| URL requires a proxy | Start the local proxy with a working profile, then choose **Via Proxy**. Both **Direct** and **Via Proxy** use only the selected route. |
| HTTP 401 or 407 | Check the subscription credentials for 401 and proxy authentication for 407. |
| Certificate validation fails | Check the subscription hostname and certificate. The fetch stops on this error. |

:::caution
Subscription URLs can contain access tokens. Redact the entire URL, secrets and node details before sharing screenshots or logs.
:::

## Migrate from Clash Verge, Clash Verge Rev or FlClash

On first launch, use the import button on **Home** if Rclash detects the other client. For portable or undetected installations, open **New / Import → Choose folder…**. Selecting a data folder starts the import.

| Client | Folder contents | What transfers |
| --- | --- | --- |
| Clash Verge / Rev | `profiles.yaml` | Subscriptions, local YAML, Merge, JavaScript and rule overrides. Automatic detection prefers Rev when both are present. |
| FlClash | `database.sqlite` and `profiles/` | Standard subscriptions and local profiles. Custom profiles, encrypted subscriptions, extra scripts and app-specific rules are skipped. |

The original files stay in place. The first import prefers the source's active profile. Later imports preserve your Rclash selection. Check the **Import report** for skipped items and review overrides and rules.

Importing leaves the running core, system proxy and TUN unchanged. To keep using an existing core, [connect to its endpoint](../cores/).
