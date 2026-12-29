---
title: DNS & Privacy
description: Choose a DNS strategy, inspect the running configuration and understand the limits of TUN interception.
---

If a browser works but another app cannot resolve domains, [trace a request](../traffic/) first to see whether it reaches the core. The steps below apply to managed Concord and Mihomo on desktop. Other engines keep the profile's DNS settings.

## Choose a strategy

Open **Settings → DNS & privacy**. Start with **Profile** and inspect your current settings.

| Strategy | When to use it | What the core loads |
| --- | --- | --- |
| Profile | Your subscription or overrides already define resolvers | Keeps those upstreams. With TUN enabled, a missing DNS section or one with only an enable flag triggers the Rules preset and fills in missing strict routing settings. |
| Rules | Route DNS queries according to rules | Enables fake-ip and `respect-rules`. Uses Cloudflare DoH by default and AliDNS DoH for node names, direct traffic, bootstrap lookups and `.cn`. |
| Custom | Supply your own resolvers or reuse existing YAML | Replaces the DNS section with the editor contents, enables DNS and respects the core's IPv6 setting. |

**Rules** and **Custom** replace the entire runtime `dns` section. The source profile stays intact. The actual exit depends on the engine, routing mode and rules.

## Inspect and adjust

1. Start the local managed core. Click **Inspect runtime config** and look for plaintext or system resolvers, parallel fallback queries, rule routing and IPv6 warnings.
2. Select **Rules** for the preset. If your [Clash Verge import](../profiles/) report lists `dns_config.yaml`, you can instead load it into **Custom**. Review listeners, upstreams and fallback resolvers. With `respect-rules` enabled, set `proxy-server-nameserver` so the core can resolve node names.
3. If needed, enable **Strict TUN routing**. It overrides `strict-route: false` and adds TCP and UDP port 53 interception. Leaving it off keeps profile settings. On macOS, Concord configures system DNS through automatic routing and ignores `strict-route` itself.
4. Click **Save & apply**, inspect the running configuration again and make a new request in the affected app. To restore the profile's DNS settings, select **Profile** and save.

## Limits of the report

The report shows the loaded settings. It cannot confirm the path of each DNS query. With TUN off, apps that bypass the system proxy can resolve names independently. Even with port 53 interception, built-in DoH or DoT can use other ports. If only one browser behaves differently, check its own secure DNS settings.
