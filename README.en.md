<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/rclash-app-icon-dark-1024.png">
  <img src="assets/brand/rclash-app-icon-light-1024.png" alt="Rclash Logo" width="112" height="112">
</picture>

# Rclash

**A lightweight cross-platform proxy client built with Rust and Rune.**

[![Release](https://img.shields.io/badge/Release-Latest-3D6599?style=flat-square)](https://github.com/2716190547/Rclash/releases/latest)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-AD583B?logo=rust&logoColor=white&style=flat-square)](rust-toolchain.toml)
[![Rune](https://img.shields.io/badge/UI-Rune-3D6599?style=flat-square)](https://github.com/anomalyco/rune)
[![Platforms](https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20Android%20%7C%20iOS%20%7C%20Web-485260?style=flat-square)](https://github.com/2716190547/Rclash/releases/latest)
[![License](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-537566?style=flat-square)](LICENSE-MIT)

[简体中文](README.md) · **English** · [Website](https://2716190547.github.io/Rclash/) · [Download](https://github.com/2716190547/Rclash/releases/latest) · [Quick start](#quick-start) · [Guides](https://2716190547.github.io/Rclash/guide/quickstart/) · [Changelog](CHANGELOG.md)

</div>

Run a local proxy on your desktop, start a VPN on your phone, or manage an existing core from a browser. **Bring your own subscription URL or Clash YAML profile. Rclash does not provide proxy nodes.**

Curious which route a website took? Search for its domain in **Connections** to see the matched rule, proxy group and final exit.

| Light · Expanded sidebar | Dark · Collapsed sidebar |
| :---: | :---: |
| [![Light · Expanded sidebar](docs/screenshots/v0.2.0/home-en-light.png)](docs/screenshots/v0.2.0/home-en-light.png) | [![Dark · Collapsed sidebar](docs/screenshots/v0.2.0/home-en-dark.png)](docs/screenshots/v0.2.0/home-en-dark.png) |

<p align="center"><sub>Home on macOS. Nodes, traffic, and memory readings are sample data. Click either image to enlarge.</sub></p>

## Quick start

| Platform | Where to start |
| --- | --- |
| macOS, Windows, Linux | [Install Rclash](#download-and-install) and follow the steps below to use the bundled Concord core. You can also [migrate from Clash Verge, Clash Verge Rev or FlClash](https://2716190547.github.io/Rclash/guide/profiles/). |
| Android, iOS devices | [Add a subscription or scan a QR code](https://2716190547.github.io/Rclash/guide/mobile/), then start the VPN from **Home** and grant permission. The VPN routes IPv4 only. |
| Web | [Host the web controller](https://2716190547.github.io/Rclash/guide/web/) and connect to an existing Concord or Mihomo core. The web UI manages the remote core and cannot route local traffic. |

### Verify your first desktop connection

1. Under **Profiles → Profiles & Overrides**, add a subscription or create a local profile. Check that the intended profile is marked **Active**.
2. Start the proxy on **Home** and select **Rule** mode. Once **Connected**, open **Proxies**, test latency and select a node.
3. Enable **System Proxy** and open a new page in a browser that uses the system proxy. Search for the domain in **Connections → All** and check the rule and proxy chain.

**Connected** means Rclash can reach the core. If the request is missing, check your browser's proxy settings and follow the [System Proxy and TUN guide](https://2716190547.github.io/Rclash/guide/traffic/).

## Download and install

Get a [stable release](https://github.com/2716190547/Rclash/releases/latest) or use the [Gitee mirror](https://gitee.com/zeng_sc/rclash-releases/releases). Verify the file against `SHA256SUMS` from the same release. The table shows filename endings. For Arch and Nix, use the [packaging files](packaging/linux/README.md) attached to that release.

| Platform | File ending | Installation |
| --- | --- | --- |
| macOS · Apple Silicon | `macos-arm64.dmg`, `macos-arm64.zip` | Open the DMG or extract the ZIP and drag `Rclash.app` into Applications. The app has an ad-hoc signature and has not been notarized. |
| macOS · Intel x86_64 | `macos-x86_64.dmg`, `macos-x86_64.zip` | Requires macOS 13 or later. Install as above. |
| Windows · x86_64 | `windows-x86_64-setup.exe`, `windows-x86_64.zip` | Run the installer and launch Rclash from Start, or extract the entire ZIP and run `rclash_app.exe`. The app is unsigned. Enabling TUN installs the bundled Windows service via UAC. |
| Linux · x86_64 | `linux-x86_64.deb`, `linux-x86_64.tar.gz` | On Debian or Ubuntu, run `sudo apt install ./Rclash-*.deb`. Alternatively, extract the tar.gz and run `Rclash.AppDir/usr/bin/rclash_app`. |
| Arch Linux · x86_64 | `arch-x86_64.pkg.tar.zst`, `aur.tar.gz` | Run `sudo pacman -U ./Rclash-*.pkg.tar.zst` or extract the AUR files and run `makepkg -si` in `rclash-bin/`. |
| Nix / NixOS · x86_64 | `nixpkgs.tar.gz` | Extract into an empty directory and run `nix-build && ./result/bin/rclash` alongside `default.nix`. |
| Android arm64 | `android-arm64-v8a-test.apk` | Both channels keep the `-test` filename and bundle Concord. Add a subscription or paste YAML into a new local profile in Profiles, then start the VPN from Home and grant permission. Only IPv4 is routed through the VPN. Rclash itself bypasses the tunnel. |
| iOS | `ios-arm64-unsigned.ipa`, `ios-simulator-arm64.zip` | The device IPA includes Concord and a Packet Tunnel extension. [Sign both targets](docs/release-updates.md#ios-vpn), add a profile and approve the VPN prompt from Home. IPv4 only. The Apple Silicon simulator supports profiles and remote controllers only. |
| Web | `web-wasm.zip` | Serve over HTTP with the `application/wasm` MIME type. Prefer same-origin HTTPS. Connect to an existing controller to refresh status manually, change modes or nodes, and inspect connections and rules. |

### Upgrades and backups

Stable and [beta](https://github.com/2716190547/Rclash/releases) builds share the desktop data directory. Save drafts and back up your profiles and data before upgrading or switching channels. Turning off **Receive beta updates** does not downgrade the app.

- **Desktop** — Check for updates in **Settings → About & Diagnostics**. Supported macOS and Windows installations with a local managed core automatically download, verify and install updates. The core restarts briefly. Upgrade manually on portable Windows builds, Linux and remote-only setups.
- **Mobile** — Open **Settings → About & Diagnostics**. If the update option is missing, install a newer build manually. Check the VPN after replacing the Android app. Sign both the app and the extension for each iOS device install.

## User guides

| Task | Guide |
| --- | --- |
| Import subscriptions, schedule refreshes or troubleshoot a 403 | [Profiles & Subscriptions](https://2716190547.github.io/Rclash/guide/profiles/) · [Profile Overrides](https://2716190547.github.io/Rclash/guide/overrides/) |
| Test latency, select nodes automatically or set up a proxy chain | [Proxies & Routing](https://2716190547.github.io/Rclash/guide/proxies/) |
| Trace requests or check DNS settings | [System Proxy, TUN & Connections](https://2716190547.github.io/Rclash/guide/traffic/) · [DNS & Privacy](https://2716190547.github.io/Rclash/guide/dns/) |
| Switch cores or connect to an existing controller | [Cores & Endpoints](https://2716190547.github.io/Rclash/guide/cores/) · [Web Controller](https://2716190547.github.io/Rclash/guide/web/) |
| Configure silent startup, menu bar speed and hotkeys | [Desktop Settings & Updates](https://2716190547.github.io/Rclash/guide/desktop/) |
| Troubleshoot startup failures, port conflicts or timeouts | [FAQ](https://2716190547.github.io/Rclash/guide/faq/) |

Desktop packages include [stable Concord](https://github.com/concord-net/concord/releases/latest). Under **Settings → Local core**, download Mihomo, meow-rs or clash-rs, or select a local executable. Supply any GeoDB files required by your routing rules separately.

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

Use the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml). The UI uses [shared Rune components](crates/rclash_rune/src/ui.rs) and follows the [design system](docs/design/design-system.md). Desktop builds use [release-core.py](scripts/release-core.py) to fetch the latest stable Concord release and verify SHA256 digests for both the archive and the executable. Android and iOS device builds compile the latest stable Concord tag from source. The core updates with the app. The [desktop workflow](.github/workflows/desktop-package.yml) lists platform dependencies.

| macOS | Windows (PowerShell) | Linux |
| --- | --- | --- |
| `./packaging/build-macos.sh` | `./packaging/build-windows.ps1` | `./packaging/build-linux.sh` |

The Windows installer requires NSIS 3. The Linux DEB requires `dpkg-dev`. For archive-only builds, use `--no-dmg` on macOS, `-ZipOnly` on Windows, or `--tar-only` on Linux.

For local macOS updates, run `./packaging/build-macos.sh --install --no-dmg`. [Configure the update signing keys](docs/release-updates.md) before the first release. Sync the workspace version, lockfile, Android version and build number, and [CHANGELOG.md](CHANGELOG.md). Push the release commit to `main` and run `./scripts/release-macos.sh --parallel` from a clean checkout on an Apple Silicon Mac. Windows and Linux build on GitHub while the Mac packages both macOS architectures. For both stable and beta releases, GitHub also builds Android and the Mac signs the APK and packages Web and iOS. Rune release verifies that all packages match the release commit, signs the update manifest and publishes the draft. Stable releases sync to Gitee automatically. Never reuse a published tag.

## License and community

Rclash source is available under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE). The bundled Concord core has a separate [GPL-3.0 license](https://github.com/concord-net/concord/blob/fcd534e14290150415c52bff02509ad330499105/LICENSE).

QQ Group: **547372391** (Chinese) — for discussion, troubleshooting, and release updates. For bug reports and feature requests, please use [GitHub Issues](https://github.com/2716190547/Rclash/issues).

[LINUX DO](https://linux.do/) · Chinese-language technology community
