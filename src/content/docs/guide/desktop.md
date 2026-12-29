---
title: Desktop Settings & Updates
description: Configure startup, tray behavior, menu bar speed, hotkeys and separate updates for the app and core.
---

## Start in the tray

Open **Settings → Tray & Window**. **Launch at Login** controls when Rclash starts. **Silent Start** controls whether it opens a window.

| Goal | Launch at Login | Silent Start |
| --- | --- | --- |
| Show the window at login | On | Off |
| Show only a tray or menu bar icon at login | On | On |
| Start manually with only an icon | Off | On |

Silent Start also applies to restarts after updates. Launch Rclash again or select **Open Rclash** in the tray menu to restore the window. The window opens automatically if the tray is unavailable.

- **macOS** — Enable **macOS Menu Bar Speed** on the same page to show upload and download rates on separate lines beside the icon.
- **Windows** — Left-click the tray icon to open the window and right-click for the menu. On Windows and Linux a badge in the lower right indicates TUN.

## Show the window or refresh a profile with a hotkey

Enable **Settings → Tray & Window → Global Hotkeys**, click the field next to an action and press your shortcut. Press `Esc` to cancel recording or `Backspace` to clear a shortcut.

Try **Toggle panel** first. Hide the window and press the shortcut to bring it back. Other actions include System Proxy, TUN and lightweight mode. **Refresh active subscription** fetches the subscription and reloads the running managed profile even if the contents are unchanged. Local files reload directly.

## Update the app or the core

Save drafts and back up profiles and data. Stable and beta builds share desktop data. Schedule updates around important transfers because connections can briefly drop.

| Goal | Action |
| --- | --- |
| Update Rclash | Check **Settings → About & Diagnostics**. Background checks run about 30 seconds after launch and every six hours thereafter. |
| Try a beta | Enable **Receive beta updates**. Turning it off stops future beta offers and keeps the installed version. |
| Update Concord only | Open **Settings → Local core**. The privileged service requires confirmation to install the update. See [Cores & Endpoints](../cores/). |

Supported macOS and Windows installations with a local managed core automatically download, verify and install app updates. Installation briefly restarts the core and attempts a rollback if recovery fails. For portable Windows builds, Linux and remote-only setups, use the [download page](../../download/) or your package manager.

After updating, check the core and proxy status on **Home**, then [trace a fresh request](../traffic/). If a Windows tray window stops responding, keep `window-diagnostic.txt` from the configuration directory and redact private details before [reporting the issue](../faq/).
