<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/rclash-app-icon-dark-1024.png">
  <img src="assets/brand/rclash-app-icon-light-1024.png" alt="Rclash Logo" width="112" height="112">
</picture>

# Rclash

**A lightweight cross-platform proxy client built with Rust and Rune.**

[![Release](https://img.shields.io/github/v/release/2716190547/Rclash?label=Release&color=3D6599&style=flat-square)](https://github.com/2716190547/Rclash/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-1.100.0-AD583B?logo=rust&logoColor=white&style=flat-square)](rust-toolchain.toml)
[![Rune](https://img.shields.io/badge/UI-Rune-3D6599?style=flat-square)](https://github.com/anomalyco/rune)
[![Platforms](https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-485260?style=flat-square)](https://github.com/2716190547/Rclash/releases/latest)
[![License](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-537566?style=flat-square)](LICENSE-MIT)

[简体中文](README.md) · **English** · [Website](https://2716190547.github.io/Rclash/) · [Download](https://github.com/2716190547/Rclash/releases/latest) · [Quick start](#quick-start) · [Changelog](CHANGELOG.md)

</div>

**Desktop beta** · The [v0.2.8-beta.9 upgrade checklist](docs/plans/v0.2.8-beta.9.md) covers compatibility, platform limits and migration plans. Find published test builds on [GitHub Releases](https://github.com/2716190547/Rclash/releases). Stable and beta desktop builds share storage. Save drafts and back up both configuration and data before upgrading.

Check your outbound IP, measure latency, and switch nodes from Home. To see why a request took a particular route, look up its domain in Connections and inspect the matched rule and proxy chain. Close the main window and Rclash keeps running in the system tray.

| Light · Expanded sidebar | Dark · Collapsed sidebar |
| :---: | :---: |
| [![Light · Expanded sidebar](docs/screenshots/v0.2.0/home-en-light.png)](docs/screenshots/v0.2.0/home-en-light.png) | [![Dark · Collapsed sidebar](docs/screenshots/v0.2.0/home-en-dark.png)](docs/screenshots/v0.2.0/home-en-dark.png) |

<p align="center"><sub>Rclash v0.2.0 · Home on macOS. Nodes, traffic, and memory readings are sample data. Click either image to enlarge.</sub></p>

## Download and install

Get the package for your platform from [GitHub Releases](https://github.com/2716190547/Rclash/releases/latest) or the [Gitee mirror](https://gitee.com/zeng_sc/rclash-releases/releases). Verify the download against `SHA256SUMS` on the same page.

| Platform | File ending | Installation |
| --- | --- | --- |
| macOS · Apple Silicon | `macos-arm64.dmg`, `macos-arm64.zip` | Open the DMG or extract the ZIP and drag `Rclash.app` into Applications. The app has an ad-hoc signature and has not been notarized. |
| macOS · Intel x86_64 | v0.2.8-beta.9 · [DMG](https://github.com/2716190547/Rclash/releases/download/v0.2.8-beta.9/Rclash-v0.2.8-beta.9-macos-x86_64.dmg) · [ZIP](https://github.com/2716190547/Rclash/releases/download/v0.2.8-beta.9/Rclash-v0.2.8-beta.9-macos-x86_64.zip) · [SHA256SUMS](https://github.com/2716190547/Rclash/releases/download/v0.2.8-beta.9/SHA256SUMS) | macOS 13 or later. These links point to the beta.9 build. Install as above. |
| Windows · x86_64 | `windows-x86_64-setup.exe`, `windows-x86_64.zip` | Run the installer and launch Rclash from Start, or extract the entire ZIP and run `rclash_app.exe`. The app is unsigned. Enabling TUN installs the bundled Windows service via UAC. |
| Linux · x86_64 | `linux-x86_64.deb`, `linux-x86_64.tar.gz` | On Debian or Ubuntu, run `sudo apt install ./Rclash-*.deb`. Alternatively, extract the tar.gz and run `Rclash.AppDir/usr/bin/rclash_app`. |
| Arch Linux · x86_64 | [rclash-bin PKGBUILD](packaging/aur/rclash-bin) | From the repository, run `cd packaging/aur/rclash-bin && makepkg -si`. |
| Nix / NixOS · x86_64 | [nixpkgs expression](packaging/nix/package.nix) | From the repository root, run `nix-build && ./result/bin/rclash`. |

The in-tree Arch and Nix recipes pin the beta.5 DEB. Starting with beta.6, use the matching Arch package, AUR files or nixpkgs expression attached to the selected release. See the [packaging guide](packaging/linux/README.md).

Available formats vary by release. On Windows and Linux, use v0.2.2 or later to avoid the startup crash in v0.2.0.

The desktop app follows your system language by default. Choose any of the 12 languages under **Settings → Language**. Appearance can follow the system or stay in light or dark mode.

### Android, iOS and Web previews

Choose a [beta release](https://github.com/2716190547/Rclash/releases) and check its `SHA256SUMS`. File names below omit the `Rclash-<tag>-` prefix.

| Platform | File ending | Scope |
| --- | --- | --- |
| Android arm64 | `android-arm64-v8a-test.apk` | Bundles Concord since beta.6. Add a subscription or paste YAML into a new local profile in Profiles, then start the VPN from Home and grant permission. Only IPv4 is routed through the VPN. Rclash itself bypasses the tunnel. |
| iOS | `ios-arm64-unsigned.ipa`, `ios-simulator-arm64.zip` | The device IPA includes Concord and a Packet Tunnel extension. [Sign both targets](docs/release-updates.md#ios-vpn), add a profile and approve the VPN prompt from Home. IPv4 only. The Apple Silicon simulator supports profiles and remote controllers only. |
| Web | `web-wasm.zip` | Serve over HTTP with the `application/wasm` MIME type. Prefer same-origin HTTPS. Connect to an existing controller to refresh status manually, change modes or nodes, and inspect connections and rules. |

On Android and iOS, open **Profiles** and tap **+**. The form opens automatically if you have no profiles. Tap the scan icon next to the subscription URL to scan an HTTP(S) or `clash://install-config` QR code. Rclash automatically downloads and adds the subscription, so only scan codes from trusted sources. Cancelling or denying camera access keeps the existing input. You can also paste a link.

The first profile becomes active automatically. While disconnected, open **Proxies** to browse and search static nodes in the active profile. Tap a node to save your choice for the next connection. The list refreshes when you update the subscription or switch profiles. Latency tests and dynamic provider nodes require a connected core.

On Android and physical iOS devices, you can add subscriptions and local profiles while the VPN is connected. Adding a profile keeps the current connection in place. To remove a subscription, open **More actions** on its card, tap the trash icon and confirm. Before deleting the active profile, switch to another profile or disconnect the VPN.

On Android, cancel a pending download to keep your input. If system DNS still fails after a retry for an HTTPS subscription, you can select **Retry once with AliDNS**. Only this import uses AliDNS to resolve the original hostname. The DNS query excludes the URL path and token.

Mobile builds do not run JavaScript overrides. A connected remote endpoint does not indicate that a VPN is active on your device. The following instructions cover desktop builds.

### App updates

**Mobile**  If you use beta.7 or earlier, install the first update-capable build manually. Then open **Settings → About & Diagnostics** to check for updates, see the download size and read release notes. Mobile beta builds receive beta updates by default. Automatic checks fetch metadata only. Returning to the app also checks for overdue subscriptions, independently of app updates.

- On Android, select **Download update** to download and verify the APK. Select **Install update**, allow installation from this source if prompted and confirm in Android. If you cancel, you can retry or delete the cached package. The VPN may disconnect when Android replaces the app. Check the connection after reopening it.
- On an iOS device, select **View downloads** to open the release page. Download the IPA and [sign the app and extension](docs/release-updates.md#ios-vpn) before installation.

**Desktop**

Desktop builds with an update verification key check for updates 30 seconds after launch and every six hours thereafter by default. Use **Settings → About & Diagnostics** to turn off automatic updates or check manually.

With automatic updates enabled, supported macOS and Windows installations download and verify updates in the background. Rclash rechecks the saved package offline on launch and skips further checks and downloads while a verified package is ready. Select **Install update** under **Settings → About & Diagnostics** to install and restart Rclash. The managed proxy restarts briefly. If recovery fails, Rclash attempts to restore the previous version.

Enable **Receive beta updates** under **Settings → About & Diagnostics** to opt in. Disabling it does not downgrade the app. From beta.7, **Release notes → View downloads** is always available and opens the matching release when an update is found. Use a manual download or your package manager for remote-only setups, portable Windows builds and Linux.

## Quick start

Bring a subscription URL or Clash YAML configuration. Rclash does not supply proxy nodes.

1. On first use, click **Import from Clash Verge** or **Import from FlClash** on Home if detected. You can also add a subscription or create a local profile under **Profiles → Profiles & Overrides**.
2. Click **Start Managed Core**. Once Home shows **Connected**, open **Proxies**, test latency, and select a node.
3. On Home, select **Rule** mode and enable **System Proxy**. Visit a page in a browser that uses the system proxy. Search for its domain in **Connections** to verify the route.

**Portable installation or missing import button?** Under **Profiles → Profiles & Overrides**, click **Choose folder…** and select the Clash Verge folder containing `profiles.yaml` or the FlClash folder containing `database.sqlite` and `profiles/`. Import starts when you select the folder.

Rclash copies subscriptions and local YAML files while the other client keeps running. On first import, Rclash selects the source’s active profile when available. Later imports preserve the current selection. The import report lists skipped items. Importing leaves the running core, system proxy and TUN untouched.

- **Clash Verge / Rev** also imports Merge, JavaScript and rule overrides. If both versions are installed, automatic discovery prefers Rev. Choose the older folder manually to import from it.
- **FlClash** imports standard subscription URLs and local profiles. Custom profiles, encrypted subscriptions, extra scripts and app-specific rules are skipped.

**Already running a core?** Add its HTTP or HTTPS controller under **Profiles → Core Endpoints**. Desktop packages bundle the [stable release of Concord](https://github.com/concord-net/concord/releases/latest). Use Settings to download Mihomo, meow-rs, or clash-rs, or select a local executable. Supply any GeoDB files required by your routing rules separately.

## Everyday use

- **Update Concord** in **Settings → Local core** to see the installed version, latest version and release notes. Rclash checks for stable releases every six hours. It downloads updates and briefly restarts the active local core automatically in ordinary user mode. When TUN or the privileged service is active, click **Install update** after the download and approve any administrator prompt. If the switch fails, Rclash tries to restart the previous core. Custom paths and environment overrides are excluded.
- **Manage profiles** — Import from Clash Verge, Clash Verge Rev or FlClash. Apply YAML merges and JavaScript overrides globally or per profile, and preview the diff before applying changes.
- **Windows TUN** checks for conflicting IPv4 tunnel routes and checks the privileged service when you turn it on manually. Approve the UAC prompt to install the service, repair a stopped service, or update an outdated service or core. A ready service and core require no repeat prompt. If a route conflict appears, use the adapter name to identify the other tunnel.
- **Silent Start** in **Settings → Tray & Window** starts Rclash in the tray or menu bar when opened manually, at login or after an update. It defaults to off and works independently of **Launch at Login**. Open the running app again or use the tray to show the window. If the tray is unavailable, the main window opens automatically.
- **Windows and Linux tray icons** use the active theme accent for System Proxy and TUN. TUN adds a badge in the lower right. On Windows, left-click to open the main window and right-click for the menu.
- **Troubleshoot failed probes** by reading the lookup errors under the outbound IP on Home and hovering over a node’s delay button. Concord returns HTTP 504 for a timeout and HTTP 503 for a failed test. Include the core version, actual mixed port and first redacted error when reporting a problem.
- **Switch routes** — Pin groups, test one node or a whole group, then check the outbound IP and service availability on Home.
- **Inspect connections** — Search by domain and compare matched rules, proxy chains, and live transfer rates. Pause and filter logs for more detail.

## How Rclash reduces background work

Rust and Rune draw a GPU-accelerated desktop interface without bundling Chromium. Tokio handles core communication and subscription updates in the background. The active page determines which data the app requests.

| View | Resource use |
| --- | --- |
| Home | Uses cumulative counters from `/traffic` when available. Requests `/connections` immediately and reads the full response without building individual records. Waits eight seconds between polls after a failure or a snapshot with at least 1,000 active connections, otherwise three seconds. Only Connections subscribes to the live connection stream. |
| Proxies and Rules | Proxy provider details load on the Proxies page. Unfiltered lists in default order use row numbers directly. Leaving Rules releases the table but keeps the default outbound name. |
| Profiles | Background refreshes sync the index. Opening the file editor loads the YAML. Unsaved drafts survive navigation. |
| Logs | Subscribes to core logs only while the page is open and processes entries in batches. The default buffers hold 5,000 log entries and 60 traffic samples. |
| Main window hidden or closed | Pauses page streams and releases active connection rows, rules, and diff previews. Menu bar traffic on macOS, scheduled subscription refreshes and automatic update checks continue when enabled. |

Home usually shows app and core memory separately. On Android, embedded Concord shares the app process, so Home shows combined process PSS and labels RSS when it falls back to that metric. When the mobile app goes into the background, it keeps up to 256 recent entries each in the live and paused logs and 64 recently closed connections. See the [stream plan](crates/rclash_backend/src/external_backend.rs), [bounded buffers](crates/rclash_core/src/buffers.rs), and [window cache management](crates/rclash_rune/src/diagnostics.rs).

## Development and releases

The [toolchain](rust-toolchain.toml) pins Rust 1.100.0. The UI uses [shared Rune components](crates/rclash_rune/src/ui.rs) and follows the [design system](docs/design/design-system.md). Desktop builds use [release-core.py](scripts/release-core.py) to fetch the latest stable Concord release and verify SHA256 digests for both the archive and the executable. Android and iOS device builds compile the latest stable Concord tag from source. The core updates with the app. The [desktop workflow](.github/workflows/desktop-package.yml) lists platform dependencies.

| macOS | Windows (PowerShell) | Linux |
| --- | --- | --- |
| `./packaging/build-macos.sh` | `./packaging/build-windows.ps1` | `./packaging/build-linux.sh` |

The Windows installer requires NSIS 3. The Linux DEB requires `dpkg-dev`. For archive-only builds, use `--no-dmg` on macOS, `-ZipOnly` on Windows, or `--tar-only` on Linux.

For local macOS updates, run `./packaging/build-macos.sh --install --no-dmg`. [Configure the update signing keys](docs/release-updates.md) before the first release. Sync the workspace version, lockfile, Android version and build number, and [CHANGELOG.md](CHANGELOG.md). Push the release commit to `main` and run `./scripts/release-macos.sh --parallel` from a clean checkout on an Apple Silicon Mac. Windows and Linux build on GitHub while the Mac packages both macOS architectures. For betas, GitHub also builds Android and the Mac signs the APK and packages Web and iOS. Rune release verifies that all packages match the release commit, signs the update manifest and publishes the draft. Stable releases sync to Gitee automatically. Never reuse a published tag.

## License and community

Rclash source is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). The bundled Concord core has a separate [GPL-3.0 license](https://github.com/concord-net/concord/blob/fcd534e14290150415c52bff02509ad330499105/LICENSE).

QQ Group: **547372391** (Chinese) — for discussion, troubleshooting, and release updates. For bug reports and feature requests, please use [GitHub Issues](https://github.com/2716190547/Rclash/issues).

[LINUX DO](https://linux.do/) · Chinese-language technology community
