<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/rclash-app-icon-dark-1024.png">
  <img src="assets/brand/rclash-app-icon-light-1024.png" alt="Rclash Logo" width="112" height="112">
</picture>

# Rclash

**用 Rust 和 Rune 构建的轻量跨平台代理客户端**

[![Release](https://img.shields.io/github/v/release/2716190547/Rclash?label=Release&color=3D6599&style=flat-square)](https://github.com/2716190547/Rclash/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-1.100.0-AD583B?logo=rust&logoColor=white&style=flat-square)](rust-toolchain.toml)
[![Rune](https://img.shields.io/badge/UI-Rune-3D6599?style=flat-square)](https://github.com/anomalyco/rune)
[![Platforms](https://img.shields.io/badge/macOS%20%7C%20Windows%20%7C%20Linux-485260?style=flat-square)](https://github.com/2716190547/Rclash/releases/latest)
[![License](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-537566?style=flat-square)](LICENSE-MIT)

**简体中文** · [English](README.en.md) · [官网](https://2716190547.github.io/Rclash/zh-cn/) · [下载正式版](https://github.com/2716190547/Rclash/releases/latest) · [快速上手](#快速上手) · [交流群](#交流群) · [更新记录](CHANGELOG.md)

</div>

**桌面测试版**　[v0.2.8-beta.9 升级清单](docs/plans/v0.2.8-beta.9.md)介绍新版的配置兼容性、各端限制和后续迁移方向。已发布的测试包见 [GitHub Releases](https://github.com/2716190547/Rclash/releases)。正式版和测试版共用桌面数据目录，升级前请保存草稿并备份配置和数据。

在概览页看出口、测延迟、换节点。想知道某个请求为什么走了这条线路？在「连接」里搜索域名，就能查看命中的规则和实际代理链路。关闭主窗口后，Rclash 继续在托盘运行。

| 浅色 · 展开侧栏 | 深色 · 折叠侧栏 |
| :---: | :---: |
| [![浅色 · 展开侧栏](docs/screenshots/v0.2.0/home-zh-light.png)](docs/screenshots/v0.2.0/home-zh-light.png) | [![深色 · 折叠侧栏](docs/screenshots/v0.2.0/home-zh-dark.png)](docs/screenshots/v0.2.0/home-zh-dark.png) |

<p align="center"><sub>Rclash v0.2.0 · macOS 概览页。图中节点、流量和内存读数均为示例数据。点击图片查看原图。</sub></p>

## 下载与安装

从 [GitHub Releases](https://github.com/2716190547/Rclash/releases/latest) 或 [Gitee 镜像](https://gitee.com/zeng_sc/rclash-releases/releases) 下载对应平台的文件，用同页的 `SHA256SUMS` 核对校验值。

| 平台 | 安装包 | 使用方法 |
| --- | --- | --- |
| macOS · Apple Silicon | `macos-arm64.dmg`、`macos-arm64.zip` | 打开 DMG 或解压 ZIP，将 `Rclash.app` 拖入「应用程序」。应用使用 ad-hoc 签名，尚未公证。 |
| macOS · Intel x86_64 | v0.2.8-beta.9 · [DMG](https://github.com/2716190547/Rclash/releases/download/v0.2.8-beta.9/Rclash-v0.2.8-beta.9-macos-x86_64.dmg) · [ZIP](https://github.com/2716190547/Rclash/releases/download/v0.2.8-beta.9/Rclash-v0.2.8-beta.9-macos-x86_64.zip) · [SHA256SUMS](https://github.com/2716190547/Rclash/releases/download/v0.2.8-beta.9/SHA256SUMS) | macOS 13 及以上，此处直链本次 beta.9。请选 `macos-x86_64`，安装步骤同上。 |
| Windows · x86_64 | `windows-x86_64-setup.exe`、`windows-x86_64.zip` | 运行安装器后从开始菜单启动，或完整解压 ZIP 后运行 `rclash_app.exe`。程序未签名；开启 TUN 时按提示通过 UAC 安装内置系统服务。 |
| Linux · x86_64 | `linux-x86_64.deb`、`linux-x86_64.tar.gz` | Debian / Ubuntu 可用 `sudo apt install ./Rclash-*.deb` 安装。也可解压 tar.gz 后运行 `Rclash.AppDir/usr/bin/rclash_app`。 |
| Arch Linux · x86_64 | [rclash-bin 的 PKGBUILD](packaging/aur/rclash-bin) | 在源码目录执行 `cd packaging/aur/rclash-bin && makepkg -si`。 |
| Nix / NixOS · x86_64 | [nixpkgs 包定义](packaging/nix/package.nix) | 在源码根目录执行 `nix-build && ./result/bin/rclash`。 |

仓库内的 Arch 和 Nix 配方固定使用 beta.5 的 DEB。从 beta.6 起，请优先使用所选版本附件中的 Arch 安装包、AUR 或 nixpkgs 配方，详见[打包说明](packaging/linux/README.md)。

可用格式以所选版本的附件为准。Windows 和 Linux 用户请使用 v0.2.2 或更新版本，避免 v0.2.0 的启动闪退问题。

桌面版默认跟随系统语言，支持 12 种界面语言，也可以在「设置 → 界面语言」中单独选择。外观可跟随系统或固定为浅色、深色。

### Android、iOS 与 Web 预览

从[测试版附件](https://github.com/2716190547/Rclash/releases)选择对应文件，核对同一版本的 `SHA256SUMS`。以下文件名省略 `Rclash-<tag>-` 前缀。

| 平台 | 文件 | 使用范围 |
| --- | --- | --- |
| Android arm64 | `android-arm64-v8a-test.apk` | 从 beta.6 起内置 Concord。在「配置」添加订阅或新建本地配置并粘贴 YAML，在「概览」启动和授权 VPN。只接管 IPv4，应用自身绕过隧道。 |
| iOS | `ios-arm64-unsigned.ipa`、`ios-simulator-arm64.zip` | 真机 IPA 内含 Concord 和 Packet Tunnel 扩展。[签名安装](docs/release-updates.md#ios-vpn)后添加配置，在「概览」启动并允许添加 VPN。仅接管 IPv4。Apple Silicon 模拟器仅支持配置和远程端点。 |
| Web | `web-wasm.zip` | 用支持 `application/wasm` 的 HTTP 服务托管，建议 HTTPS 同源部署。连接已有控制器，手动刷新状态、切换模式和节点、查看连接与规则。 |

在 Android 和 iOS 的「配置与端点 → 配置与覆写」中，点「＋」展开添加表单。没有配置时表单直接显示。点订阅链接旁的扫码图标，识别到 HTTP(S) 订阅或 `clash://install-config` 二维码后自动下载并添加。请只扫描可信来源的二维码。取消扫码或拒绝相机权限会保留原输入，也可手动粘贴链接。

首次添加的配置会自动启用。未连接时，打开「代理」即可查看和搜索当前配置里的静态节点，点选节点可为下次连接预选线路。更新订阅或切换配置后，列表会自动刷新。测速和动态节点需要连接内核。

Android 和 iOS 真机连接 VPN 时也可以添加多份订阅和本地配置。新增配置不会切换当前连接。在订阅卡片的「更多」中点删除图标并确认。删除正在使用的配置前，请先启用另一份配置或断开 VPN。

Android 添加订阅时可点「取消」保留输入。系统 DNS 重试后仍无法解析 HTTPS 订阅域名时，可点「用阿里公共 DNS 重试一次」。仅本次导入会向阿里公共 DNS 查询原订阅域名，查询中不包含链接路径或令牌。

移动端暂不执行 JavaScript 覆写。远程端点在线不代表当前设备流量已由 VPN 接管。下文以桌面版为例。

### 应用更新

**移动端**　beta.7 及更早版本需先手动安装首个带更新入口的版本。之后可在「设置 → 关于与诊断」检查新版、查看包大小和发布说明。移动测试版默认接收 Beta，可关闭。自动检查仅获取版本信息。回到前台时也会补查到期订阅，订阅计划独立于应用更新开关。

- Android 在「下载更新」后校验 APK。点击「安装更新」，按系统提示允许此来源安装应用并确认。取消后可重试或删除缓存。覆盖安装可能断开 VPN，重开后请核对连接。
- iOS 真机点「查看下载」打开对应发布页，下载 IPA 后需[同时签名主应用和 VPN 扩展](docs/release-updates.md#ios-vpn)。

**桌面端**

已配置更新验证密钥的桌面版默认在启动 30 秒后检查更新，之后每 6 小时检查一次。可在「设置 → 关于与诊断」关闭自动更新或手动检查。

启用自动更新后，支持应用内安装的 macOS 和 Windows 版本会在后台下载并校验更新。下次启动时会离线重新验证已下载的包；有可用安装包时不再重复检查或下载。请在「设置 → 关于与诊断」点击「安装更新」确认安装并重启。托管代理会短暂重启，恢复失败时会尝试回滚。

要接收测试版，请在「设置 → 关于与诊断」打开「接收 Beta 测试版更新」。关闭此选项不会降级。从 beta.7 起，「更新说明 → 查看下载」始终可用，检测到新版后会打开该版本的发布页。仅使用远程端点、Windows 便携版或 Linux 时，请手动下载安装包或通过包管理器升级。

## 快速上手

请自备订阅链接或 Clash YAML 配置。Rclash 不提供节点。

1. 首次使用时，如果「概览」检测到 Clash Verge、Clash Verge Rev 或 FlClash，点击对应的「一键导入」即可。也可以在「配置与端点 → 配置与覆写」添加订阅或新建本地配置。
2. 点击「立即启动托管内核」。如果概览已显示「已连接」，直接进入「代理」页测速并选择节点。
3. 在「概览」选择「规则」模式，开启「系统代理」。用遵循系统代理的浏览器访问网页，再到「连接」搜索域名，确认请求的去向。

**使用便携版或未自动识别？** 在「配置与端点 → 配置与覆写 → 新建 / 导入」点击「选择目录…」。选择包含 `profiles.yaml` 的 Clash Verge 数据目录，或包含 `database.sqlite` 和 `profiles/` 的 FlClash 数据目录。选中目录后自动导入。

导入会复制订阅和本地 YAML，原客户端可继续运行。首次导入优先选中原客户端的当前配置，并在「导入报告」中列出跳过项。已有配置时保留 Rclash 当前选择。导入不会启动内核或切换系统代理、TUN。

- **Clash Verge / Rev** 支持迁移 Merge、JavaScript 和规则等覆写。新旧版并存时优先检测 Rev，也可手动选择旧版目录。
- **FlClash** 保留普通订阅地址和本地配置。自定义配置、加密订阅、额外脚本及应用内附加规则不随配置迁移。

**已有自己的内核？** 在「配置与端点」中添加 HTTP/HTTPS 控制端点即可。桌面包附带 [Concord 稳定版](https://github.com/concord-net/concord/releases/latest)，也可在设置中下载 Mihomo、meow-rs、clash-rs 或指定本地可执行文件。发布包不含 GeoDB，使用地理分流规则时请按配置补齐数据文件。

## 日常使用

- **更新 Concord**　在「设置 → 本地内核」查看当前版本、最新版本和更新说明。稳定版每 6 小时自动检查一次。普通托管模式下会自动下载并短暂重启内核。启用 TUN 或仍由特权服务托管时，下载后需点「安装更新」，按提示授权。切换失败会尝试恢复原内核。自定义通道和环境变量指定的内核不参与自动更新。
- **管理配置**　在「配置与覆写」选择配置，分别查看配置文件、单配置覆写和全局覆写。可叠加 YAML 合并和 JavaScript 脚本，应用前预览差异。
- **Windows TUN**　在概览手动开启时，Rclash 会检查活动的 IPv4 隧道路由和特权服务。首次安装、修复已停止的服务或同步旧版服务和内核时，按 UAC 提示授权。服务与内核已就绪时无需重复授权。若提示路由冲突，请按提示中的网卡名确认哪个应用正在接管流量。
- **Windows 和 Linux 托盘**　系统代理和 TUN 使用当前主题的强调色，TUN 图标右下角带角标。Windows 左键打开主窗口，右键打开菜单。
- **排查测速失败**　概览无法获取出口 IP 时，查看地址下方的查询错误。将鼠标移至测速按钮查看失败原因。Concord 返回 HTTP 504 表示测速超时，HTTP 503 表示内核测速失败。反馈时附上内核版本、实际混合端口和脱敏后的首条错误。
- **macOS TUN**　Concord 由系统服务托管时，开关 TUN 会原地重载配置，保留混合端口和系统代理设置。关闭 TUN 后，当前内核仍由服务托管。下次启动内核时，若 TUN 保持关闭，将使用普通用户权限。
- **静默启动**　在「设置 → 托盘与窗口」开启后，手动启动、开机自启和更新重启时只显示托盘或菜单栏图标。此选项默认关闭，与「开机自动启动」独立。应用已运行时，再次启动应用或在托盘菜单中选择「打开 Rclash」即可显示主窗口。托盘不可用时会自动显示主窗口。
- **菜单栏网速**　macOS 默认只显示状态图标。在「设置 → 托盘与窗口」打开「macOS 菜单栏实时网速」，即可在图标旁分两行查看上传和下载速度。
- **设置热键**　在「设置 → 全局热键」启用并录制快捷键，可切换面板、代理、系统代理和 TUN，进入轻量模式，或重新激活当前订阅。重新激活会刷新订阅，即使内容未变化也会重载运行中的托管配置。本地文件直接重载。没有可用托盘时会保留主窗口。
- **设置链式代理**　启动托管 Concord，在「代理 → 链式代理」选择静态 SOCKS5 落地节点，再选静态 SOCKS5 节点或静态 select 组作为前置出口。预览路径后确认。启用了全局或当前配置的 JS 覆写时无法静态预览。源配置自带的 `dialer-proxy` 需在源配置中修改。
- **切换线路**　置顶常用策略组，单独或整组测速。切换后可在概览查看出口和常用服务的连通状态。
- **排查连接**　按域名查找请求，对照规则、代理链路和实时速率。需要更多上下文时，可暂停日志并筛选记录。

### 订阅添加或刷新失败

新订阅从「高级设置」指定抓取方式和 `User-Agent`。可沿用默认值、选择 `clash-verge/v2.2.3` 或 `ClashX/1.118.0`，也可以选择「自定义」手动填写。已导入的订阅点卡片上的「⋯」修改，保存后再刷新。每条订阅独立保存，定时更新也使用同一设置。

- 「自动回退」遇到直连 HTTP 403 时，如果有可用的本地代理端口，会通过本地代理再试一次。仍然返回 403 时，请核对订阅权限、服务商要求的客户端标识和出口限制。请勿公开含令牌的订阅地址。
- 「直连抓取」和「走代理抓取」只用指定线路。Clash Verge 的系统代理设置会映射为 Rclash 本地代理，并在导入报告中提示。若订阅依赖代理，请先用可用配置启动代理。
- HTTP 401、407 或证书校验失败时会停止。请分别检查订阅授权、代理认证或证书。

### DNS 与防泄漏

「设置 → DNS 与防泄漏」默认选择「跟随配置」，保留订阅和覆写指定的上游。托管 Concord 和 Mihomo 开启 TUN 后，如果没有 DNS 配置或只有启用开关，会采用下方的规则防护预设，并补齐缺失的严格路由。托管 Concord 和 Mihomo 可选择以下策略，点「保存并应用」后替换运行配置的整个 `dns` 段。源文件保持不变。

- **规则防护**　启用 fake-ip 和 `respect-rules`。默认使用 Cloudflare DoH，节点域名、直连、引导解析和 `.cn` 使用阿里 DoH。切换路由模式后仍使用这些解析器，实际出口取决于内核、当前模式和分流规则。
- **自定义**　可编辑 DNS YAML。导入 Clash Verge 后，如果报告中列出 `dns_config.yaml`，可以把它读入编辑器。先检查监听地址、上游和备用 DNS，再保存。开启 `respect-rules` 时需设置 `proxy-server-nameserver`。

如果检查提示明文或系统上游、未启用规则路由，选择「规则防护」，开启「TUN 严格路由」，点「保存并应用」后重新检查。严格路由开关开启时会覆盖订阅中的 `strict-route: false`，补齐 UDP 和 TCP 53 接管，关闭时保留订阅设置。Concord 在 macOS 上通过自动路由设置系统 DNS，`strict-route` 本身不生效。

「检查运行配置」可发现明文上游、并发备用查询和部分 TUN、IPv6 配置风险。它无法确认实际 DNS 出口。未开启 TUN 时，绕过系统代理的应用可能自行解析。即使开启 TUN，53 端口接管也无法覆盖应用自带的 DoH 或 DoT。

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

- Windows 读取[进程工作集](https://learn.microsoft.com/en-us/windows/win32/memory/working-set)（`WorkingSetSize`），其中可以包含已驻留的只读字体映射页和共享库页面。
- macOS 优先读取[内存占用量](https://developer.apple.com/videos/play/wwdc2024/10173/)（`phys_footprint`），通常不计可从磁盘重新加载的只读映射页。该值为零时回退到 `resident_size`。

内核内存优先取自 `/memory`，必要时使用 `/connections` 快照。没有有效读数时显示「—」。实现细节见[数据订阅策略](crates/rclash_backend/src/external_backend.rs)、[定长缓冲区](crates/rclash_core/src/buffers.rs)和[窗口缓存管理](crates/rclash_rune/src/diagnostics.rs)。

## 开发与发布

[工具链](rust-toolchain.toml)固定为 Rust 1.100.0。界面复用 [Rune 共享控件](crates/rclash_rune/src/ui.rs)，配色与尺寸见[设计规范](docs/design/design-system.md)。桌面打包默认通过 [release-core.py](scripts/release-core.py) 获取 Concord 最新稳定版，分别校验预编译压缩包与可执行文件的 SHA256。Android 和 iOS 真机包从最新稳定版对应的提交编译 Concord，内核随应用更新。Windows 和 Linux 构建依赖见[桌面打包工作流](.github/workflows/desktop-package.yml)。

| macOS | Windows (PowerShell) | Linux |
| --- | --- | --- |
| `./packaging/build-macos.sh` | `./packaging/build-windows.ps1` | `./packaging/build-linux.sh` |

Windows 安装器需要 NSIS 3，Linux DEB 需要 `dpkg-dev`。仅生成压缩包时，三个平台分别传入 `--no-dmg`、`-ZipOnly`、`--tar-only`。

本机 macOS 更新使用 `./packaging/build-macos.sh --install --no-dmg`。请按[发布与签名流程](docs/release-updates.md)同步工作区版本、锁文件、Android 版本与构建号和 [CHANGELOG.md](CHANGELOG.md)。将发布提交推送到 `main` 后，在 Apple Silicon Mac 的干净工作区执行 `./scripts/release-macos.sh --parallel`。云端构建 Windows、Linux 和 Beta 的 Android 包，本机同步打包 macOS 和 Beta 的 Web、iOS 版本，签署 APK 后上传草稿。Rune release 核对同一提交的产物，签署更新清单并发布。仅正式版同步到 Gitee。已发布标签不重用。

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
