---
title: Android & iOS VPN
description: Pick a device build, scan a subscription, choose a node offline and verify your VPN.
---

Use the bundled Concord core on a physical device to route traffic from phone apps. Connecting to a remote endpoint lets you manage the core on that other device. For remote management alone, you can also use the [web controller](../web/).

## Choose a package

Pick the matching file on the [download page](../../download/).

| Device | Filename ending | Before installing |
| --- | --- | --- |
| Android arm64 | `android-arm64-v8a-test.apk` | Stable builds also use the `-test` suffix. Check the channel on the release page. |
| iPhone or iPad | `ios-arm64-unsigned.ipa` | [Sign the Packet Tunnel extension and the app](https://github.com/2716190547/Rclash/blob/main/docs/release-updates.md#ios-vpn). Both need the same team and App Group, with Packet Tunnel enabled for each. |
| iOS Simulator on Apple Silicon | `ios-simulator-arm64.zip` | Supports profiles and remote endpoints. The simulator build omits the VPN extension. |

## Add a profile and select a node

1. Open **Profiles → Profiles & Overrides**. Tap **+** if the form is hidden. It opens automatically for your first profile.
2. Paste the URL and tap **Add Subscription**, or use the scan icon beside the URL. HTTP(S) and `clash://install-config` QR codes start a download immediately. Only scan codes you trust. You can still paste the URL if you cancel or deny camera access.
3. For an existing YAML file, choose **New Local Profile**, paste its contents and save. Mobile builds skip JavaScript overrides.
4. The first profile becomes active automatically. Open **Proxies** while offline to search static nodes and tap one to save your choice for the next connection. Dynamic nodes and latency tests require a connected core.

## Start and verify the VPN

Disconnect any remote endpoint first. Start the proxy on **Home** and approve the system VPN prompt. If iOS still cannot start the VPN, check that the extension was signed too.

Check the system VPN status, open a new page in your browser and look up its domain in **Connections**. Inspect the chain. Repeat with a fresh request after switching between Wi-Fi and cellular data.

:::note
The VPN routes IPv4 only on both platforms. Rclash itself bypasses the Android tunnel, so use another app for the test.
:::

## Manage subscriptions and updates

- Adding a subscription or local profile while connected keeps the current route. To remove a subscription, open **More actions** on its card, tap the trash icon and confirm. Switch profiles or disconnect the VPN before deleting the active profile.
- On Android, if system DNS still fails after a retry on an HTTPS subscription, **Retry once with AliDNS** sends only the original hostname for this lookup. The path and token stay out of the query. Cancelling the import preserves your input.
- Check for app updates in **Settings → About & Diagnostics**. Automatic checks fetch release details only. Returning to the app separately checks for overdue subscriptions.
- On Android, tap **Download update**, wait for verification, then tap **Install update** and confirm. Check the VPN again after installation. On iOS, open **View downloads** and sign both targets again using the same team, app IDs and shared group.
