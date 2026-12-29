<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/rclash-app-icon-dark-1024.png">
  <img src="assets/brand/rclash-app-icon-light-1024.png" alt="Rclash Logo" width="112" height="112">
</picture>

# Rclash

**用 Rust 和 Rune 构建的轻量跨平台代理客户端**

[![Release](https://img.shields.io/badge/Release-Latest-3D6599?style=flat-square)](https://github.com/2716190547/Rclash/releases/latest)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-AD583B?logo=rust&logoColor=white&style=flat-square)](rust-toolchain.toml)
[![Rune](https://img.shields.io/badge/UI-Rune-3D6599?style=flat-square)](https://github.com/anomalyco/rune)
[![Platforms](https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20Android%20%7C%20iOS%20%7C%20Web-485260?style=flat-square)](https://github.com/2716190547/Rclash/releases/latest)
[![License](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-537566?style=flat-square)](LICENSE-MIT)

**简体中文** · [English](README.en.md) · [官网](https://2716190547.github.io/Rclash/zh-cn/) · [下载正式版](https://github.com/2716190547/Rclash/releases/latest) · [快速上手](#快速上手) · [使用文档](https://2716190547.github.io/Rclash/zh-cn/guide/quickstart/) · [交流群](#交流群) · [更新记录](CHANGELOG.md)

</div>

Rclash 可以在桌面上管理本地代理、在手机上启动 VPN，也可以通过浏览器管理已有的远程内核。**请自备订阅链接或 Clash YAML 配置，Rclash 不提供节点。**

想知道某个网站走了哪条线路？打开「连接」，搜索域名，就能看到命中的规则、策略组和实际出口。

| 浅色 · 展开侧栏 | 深色 · 折叠侧栏 |
| :---: | :---: |
| [![浅色 · 展开侧栏](docs/screenshots/v0.2.0/home-zh-light.png)](docs/screenshots/v0.2.0/home-zh-light.png) | [![深色 · 折叠侧栏](docs/screenshots/v0.2.0/home-zh-dark.png)](docs/screenshots/v0.2.0/home-zh-dark.png) |

<p align="center"><sub>macOS 概览页。图中节点、流量和内存读数均为示例数据。点击图片查看原图。</sub></p>

## 快速上手

| 使用场景 | 从这里开始 |
| --- | --- |
| macOS、Windows、Linux | [下载安装包](#下载与安装)，按下方步骤启动内置 Concord。已有 Clash Verge、Clash Verge Rev 或 FlClash 配置时，可[直接迁移](https://2716190547.github.io/Rclash/zh-cn/guide/profiles/)。 |
| Android、iOS 真机 | [添加订阅或扫码导入](https://2716190547.github.io/Rclash/zh-cn/guide/mobile/)，在「概览」启动并授权 VPN。移动端仅接管 IPv4。 |
| Web | [部署 Web 控制器](https://2716190547.github.io/Rclash/zh-cn/guide/web/)，连接已有的 Concord 或 Mihomo。网页只管理远程内核，无法接管本机流量。 |

### 在桌面上验证第一条连接

1. 在「配置与端点 → 配置与覆写」添加订阅或新建本地配置。确认要用的配置标有「当前启用」。
2. 在「概览」启动代理，选择「规则」模式。已显示「已连接」时，直接到「代理」页测速并选择节点。
3. 打开「系统代理」，用跟随系统代理的浏览器访问一个新页面。在「连接 → 全部」搜索该域名，核对「命中规则」和「代理链路」。

「已连接」只表示 Rclash 能与内核通信。没有找到请求时，先检查浏览器的代理设置，再看[系统代理与 TUN 排查步骤](https://2716190547.github.io/Rclash/zh-cn/guide/traffic/)。

## 下载与安装

从 [GitHub 正式版](https://github.com/2716190547/Rclash/releases/latest) 或 [Gitee 镜像](https://gitee.com/zeng_sc/rclash-releases/releases) 下载，并用同一发布页的 `SHA256SUMS` 核对文件。下表只列文件名末尾的部分。Arch 和 Nix 请使用所选版本的[配套附件](packaging/linux/README.md)。

| 平台 | 安装包 | 使用方法 |
| --- | --- | --- |
| macOS · Apple Silicon | `macos-arm64.dmg`、`macos-arm64.zip` | 打开 DMG 或解压 ZIP，将 `Rclash.app` 拖入「应用程序」。应用使用 ad-hoc 签名，尚未公证。 |
| macOS · Intel x86_64 | `macos-x86_64.dmg`、`macos-x86_64.zip` | 需要 macOS 13 及以上。安装步骤同上。 |
| Windows · x86_64 | `windows-x86_64-setup.exe`、`windows-x86_64.zip` | 运行安装器后从开始菜单启动，或完整解压 ZIP 后运行 `rclash_app.exe`。程序未签名；开启 TUN 时按提示通过 UAC 安装内置系统服务。 |
| Linux · x86_64 | `linux-x86_64.deb`、`linux-x86_64.tar.gz` | Debian / Ubuntu 可用 `sudo apt install ./Rclash-*.deb` 安装。也可解压 tar.gz 后运行 `Rclash.AppDir/usr/bin/rclash_app`。 |
| Arch Linux · x86_64 | `arch-x86_64.pkg.tar.zst`、`aur.tar.gz` | 用 `sudo pacman -U ./Rclash-*.pkg.tar.zst` 安装，或解压 AUR 配方后进入 `rclash-bin/` 运行 `makepkg -si`。 |
| Nix / NixOS · x86_64 | `nixpkgs.tar.gz` | 解压到空目录，在含 `default.nix` 的目录运行 `nix-build && ./result/bin/rclash`。 |
| Android arm64 | `android-arm64-v8a-test.apk` | 沿用带 `-test` 的文件名，内置 Concord。在「配置」添加订阅或新建本地配置并粘贴 YAML，在「概览」启动和授权 VPN。只接管 IPv4，应用自身绕过隧道。 |
| iOS | `ios-arm64-unsigned.ipa`、`ios-simulator-arm64.zip` | 真机 IPA 内含 Concord 和 Packet Tunnel 扩展。[签名安装](docs/release-updates.md#ios-vpn)后添加配置，在「概览」启动并允许添加 VPN。仅接管 IPv4。Apple Silicon 模拟器仅支持配置和远程端点。 |
| Web | `web-wasm.zip` | 用支持 `application/wasm` 的 HTTP 服务托管，建议 HTTPS 同源部署。连接已有控制器，手动刷新状态、切换模式和节点、查看连接与规则。 |

### 升级与备份

正式版和 [Beta](https://github.com/2716190547/Rclash/releases) 共用桌面数据目录。切换通道或升级前，请保存草稿并备份配置和数据。关闭「接收 Beta 测试版更新」不会自动降级。

- **桌面端**　在「设置 → 关于与诊断」检查更新。支持应用内安装的 macOS 和 Windows 安装版使用本机托管内核时，会自动下载、验签并安装，期间内核会短暂重启。Windows 便携版、Linux 和仅连接远程端点的用户请手动升级。
- **移动端**　在「设置 → 关于与诊断」查看更新。没有该入口时，先手动安装新版。Android 覆盖安装后请核对 VPN 状态，iOS 真机每次安装都要为主应用和扩展签名。

## 使用指南

| 想做什么 | 操作入口 |
| --- | --- |
| 导入订阅、设置刷新周期或排查 403 | [订阅与配置](https://2716190547.github.io/Rclash/zh-cn/guide/profiles/) · [配置覆写](https://2716190547.github.io/Rclash/zh-cn/guide/overrides/) |
| 测速、自动选择节点或设置链式代理 | [节点与分流](https://2716190547.github.io/Rclash/zh-cn/guide/proxies/) |
| 查看请求去向或检查 DNS | [系统代理、TUN 与连接](https://2716190547.github.io/Rclash/zh-cn/guide/traffic/) · [DNS 与防泄漏](https://2716190547.github.io/Rclash/zh-cn/guide/dns/) |
| 切换内核或连接已有控制器 | [内核与端点](https://2716190547.github.io/Rclash/zh-cn/guide/cores/) · [Web 控制器](https://2716190547.github.io/Rclash/zh-cn/guide/web/) |
| 设置静默启动、菜单栏网速和热键 | [桌面设置与更新](https://2716190547.github.io/Rclash/zh-cn/guide/desktop/) |
| 排查启动失败、端口冲突或测速超时 | [常见问题](https://2716190547.github.io/Rclash/zh-cn/guide/faq/) |

桌面版内置 [Concord 稳定版](https://github.com/concord-net/concord/releases/latest)，也可在「设置 → 本地内核」下载 Mihomo、meow-rs、clash-rs 或指定本地可执行文件。发布包不含 GeoDB，使用地理分流规则时请按配置补齐数据文件。

## 如何降低常驻占用

Rust 和 Rune 直接绘制 GPU 加速的桌面界面，无需随应用分发 Chromium。Tokio 在后台处理内核通信和订阅更新，界面根据当前页面决定要接收哪些数据。

| 使用场景 | 客户端做了什么 |
| --- | --- |
| 查看概览 | 优先从 `/traffic` 读取累计流量。进入概览时立即请求 `/connections`，接收完整响应但只解析统计值。上次有至少 1,000 条活跃连接或请求失败时，等 8 秒再请求，否则等 3 秒。只有「连接」页订阅实时连接流。 |
| 查看节点和规则 | 进入代理页才请求代理集合。默认排序且无筛选时直接使用原始行号。离开规则页时释放规则明细，保留默认出口名。 |
| 编辑配置 | 后台刷新同步配置索引，打开文件编辑器时再加载 YAML。离开页面时保留未保存的草稿。 |
| 查看日志 | 仅在日志页订阅内核日志，按批处理。默认保留最近 5,000 条，流量图保留 60 个采样点，避免历史数据无限增长。 |
| 隐藏或关闭主窗口 | 暂停页面采集，释放活动连接、规则明细和差异预览。开启 macOS 菜单栏网速时保留流量订阅。定时订阅刷新和启用的更新检查继续运行。 |

「概览」通常分别显示应用和内核的内存占用。Android 内置 Concord 与界面共用进程，因此「运行内存」优先显示整个进程的 PSS，无法获取时标注 RSS。移动端退到后台时，日志和暂停快照各保留最近 256 条，已关闭连接保留最近 64 条。参见[移动端内存对比](docs/specs/rust-rune.md#移动端内存对比)。

应用内存由[操作系统提供](crates/rclash_backend/src/telemetry.rs)，Rclash 不会额外加上 Rune 的文字排版缓存或字形图集。跨平台比较时请注意统计口径的差异。

- Windows 优先显示私有工作集（`PrivateWorkingSetSize`），无法获取时回退到[进程工作集](https://learn.microsoft.com/en-us/windows/win32/memory/working-set)（`WorkingSetSize`）。
- Linux 优先显示 PSS，按共享进程数分摊共享页。
- macOS 优先读取[内存占用量](https://developer.apple.com/videos/play/wwdc2024/10173/)（`phys_footprint`），通常不计可从磁盘重新加载的只读映射页。该值为零时回退到 `resident_size`。

内核内存优先取自 `/memory`，必要时使用 `/connections` 快照。没有有效读数时显示「—」。实现细节见[数据订阅策略](crates/rclash_backend/src/external_backend.rs)、[定长缓冲区](crates/rclash_core/src/buffers.rs)和[窗口缓存管理](crates/rclash_rune/src/diagnostics.rs)。

## 开发与发布

Rust 版本由 [rust-toolchain.toml](rust-toolchain.toml) 指定。界面复用 [Rune 共享控件](crates/rclash_rune/src/ui.rs)，配色与尺寸见[设计规范](docs/design/design-system.md)。桌面打包默认通过 [release-core.py](scripts/release-core.py) 获取 Concord 最新稳定版，分别校验预编译压缩包与可执行文件的 SHA256。Android 和 iOS 真机包从最新稳定版对应的提交编译 Concord，内核随应用更新。Windows 和 Linux 构建依赖见[桌面打包工作流](.github/workflows/desktop-package.yml)。

| macOS | Windows (PowerShell) | Linux |
| --- | --- | --- |
| `./packaging/build-macos.sh` | `./packaging/build-windows.ps1` | `./packaging/build-linux.sh` |

Windows 安装器需要 NSIS 3，Linux DEB 需要 `dpkg-dev`。仅生成压缩包时，三个平台分别传入 `--no-dmg`、`-ZipOnly`、`--tar-only`。

本机 macOS 更新使用 `./packaging/build-macos.sh --install --no-dmg`。请按[发布与签名流程](docs/release-updates.md)同步工作区版本、锁文件、Android 版本与构建号和 [CHANGELOG.md](CHANGELOG.md)。将发布提交推送到 `main` 后，在 Apple Silicon Mac 的干净工作区执行 `./scripts/release-macos.sh --parallel`。正式版和 Beta 均由云端构建 Windows、Linux 和 Android，本机同步打包 macOS、Web 和 iOS，签署 APK 后上传草稿。Rune release 核对同一提交的产物，签署更新清单并发布。仅正式版同步到 Gitee。已发布标签不重用。

## 交流群

欢迎加入 Rclash 开源交流群，交流使用经验、排查问题或关注版本更新。问题追踪与功能建议仍建议提交至 [GitHub Issues](https://github.com/2716190547/Rclash/issues)。

<p align="center">
  <img src="assets/community/qq-group-qr.png" alt="Rclash 开源交流群 QQ 二维码（群号：547372391）" width="220">
  <br>
  <sub>开源交流群 · QQ 群号：<code>547372391</code></sub>
</p>

## 许可与友链

Rclash 源码可选用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 许可。随包分发的 Concord 使用独立的 [GPL-3.0 许可](https://github.com/concord-net/concord/blob/fcd534e14290150415c52bff02509ad330499105/LICENSE)。

友情链接　[LINUX DO](https://linux.do/) · 技术交流社区
