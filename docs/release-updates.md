# 发布应用更新

## Windows 便携版

运行 `packaging/build-windows.ps1 -Portable -ZipOnly` 可生成便携版 ZIP。包内的 `rclash.portable` 标记会让应用把配置和运行数据保存到可执行文件目录下的 `data`。安装版继续使用用户目录。解压后的副本也可以通过 `rclash_app.exe --portable` 启用同样的行为。

从 v0.2.2 开始，正式版优先从 GitHub Releases 获取 `Rclash-update.json`，连接失败时可从 [Gitee 镜像](https://gitee.com/zeng_sc/rclash-releases/releases) 获取。旧客户端需要先手动安装一次。更新使用独立的 Ed25519 密钥，macOS 仍使用 ad-hoc 签名，Windows 安装器仍未做 Authenticode 签名。

## 首次配置

如果已有用于 Rclash 更新的密钥，请沿用原密钥。首次生成可在仓库外的安全目录中用 OpenSSL 3 执行以下命令。

```bash
umask 077
openssl genpkey -algorithm ED25519 -out rclash-update.pem
openssl pkey -in rclash-update.pem -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n'
echo
```

在仓库的 **Settings → Secrets and variables → Actions** 中配置下列各项。妥善保管私钥的离线备份，避免将私钥写入仓库、构建日志或聊天。

| 类型 | 名称 | 内容 |
| --- | --- | --- |
| Repository variable | `RCLASH_UPDATE_PUBLIC_KEY` | 第二条命令输出的 64 位十六进制公钥 |
| Repository secret | `RCLASH_UPDATE_PRIVATE_KEY` | 完整的未加密 PKCS#8 PEM，含首尾行与换行 |
| Repository secret | `GITEE_RELEASE_TOKEN` | 用于创建 Gitee 发行版和上传附件的访问令牌，仅镜像任务使用 |

客户端编译时嵌入公钥。直接切换密钥会导致已安装版本拒绝新清单，需要先用旧密钥发布支持新公钥的过渡版本。限制发布标签和工作流的写权限。

## 发布流程

从 v0.2.8 正式版起，**正式版和 Beta 均须从同一提交发布六端**。桌面脚本统一构建 `rclash_rune`，在标准包内保留 `rclash_app` 文件名。实际文件名和收包校验见[附件清单](../scripts/release_assets.py)。表中文件名省略 `Rclash-<tag>-` 前缀。

| 平台 | 文件或格式 | 份数 |
| --- | --- | ---: |
| macOS | Apple Silicon、Intel 各一份 DMG 和 ZIP | 4 |
| Windows | x86_64 安装器和便携 ZIP | 2 |
| Linux | x86_64 DEB、tar.gz、Arch 包、AUR 与 nixpkgs 配方 | 5 |
| Android | `android-arm64-v8a-test.apk`，沿用客户端识别的文件名和签名证书 | 1 |
| iOS | `ios-arm64-unsigned.ipa`、`ios-simulator-arm64.zip` | 2 |
| Web | `web-wasm.zip` | 1 |

以上 15 份文件加上 `Rclash-update.json`、`SHA256SUMS` 共 17 份附件。GitHub 发行页另显示两份自动生成的源码归档，共 19 项。源码归档不计入签名、校验文件或镜像。

移动端和 Web 复用 Cargo.lock 锁定的 Rune CLI、Android Activity 和 iOS 模板。每版将 [AndroidManifest.xml](../packaging/android/AndroidManifest.xml) 的 `versionName` 与工作区版本同步，并递增 `versionCode`。iOS 的 `CFBundleShortVersionString` 取去掉预发布后缀的版本号，`CFBundleVersion` 复用 `versionCode`。打包与收包共用同一个 Manifest 读取函数。

### 移动端发布前验证

Android 工作流并行构建 Rune 客户端和最新稳定版 Concord。查询稳定版后再查找缓存，缓存键包含发布标签和提交、NDK 版本、工具链、接口约束与编译脚本。客户端通过 NDK 和 Cargo 构建 Rust 动态库，再由 Gradle 8.13（JDK 17、Android SDK 36）编译锁定的 Rune Kotlin 宿主并合并 ZXing 的 AAR 资源和清单。通过 `useLegacyPackaging` 压缩客户端原生库。合包任务压缩 arm64 内核，加入许可文件，经 `zipalign -P 16` 对齐后输出 `unsigned.apk` 并打印包体大小。这样可减小下载体积，安装时系统会将两个原生库解压到设备存储。

本地签名阶段复核原生库、许可文件、版本和提交。单机从干净的发布提交运行 `bash scripts/build-android.sh` 可重现完整构建。

- Android 首次进入概览，添加订阅或新建本地 YAML 后启动。测试拒绝授权、再次授权、节点切换、后台运行、从系统设置断开、重新启动和主动停止。分别检查实际出口、DNS、前台通知及控制器状态。当前支持 IPv4 隧道，应用自身绕过 VPN，订阅、节点和配置复用桌面逻辑。移动端不执行 JS 覆写。
- iOS 真机与模拟器共用页面和沙盒配置存储。真机版包含独立 VPN 扩展，需按下方说明签名。模拟器仅验证配置、扫码入口和远程端点。
- 检查小屏竖屏、横屏、软键盘与安全区。桌面检查 Windows 标题栏按钮、macOS 红绿灯和 Linux 窗口按钮，确认拖动空白区域和点击工具栏互不干扰。

<a id="ios-vpn"></a>
### iOS 真机 VPN 签名与验收

`scripts/package-previews.sh local` 在真机版中调用 [build-ios-tunnel.sh](../scripts/build-ios-tunnel.sh)，单独编译 `libconcord_ios.a`，链接进 `PlugIns/PacketTunnel.appex`。模拟器不打包扩展。公开分发的 IPA 保持未签名。

1. 在同一 Apple 开发团队下注册两个明确的 App ID，例如 `com.example.rclash` 和 `com.example.rclash.PacketTunnel`。为两者启用 [Network Extensions 的 Packet Tunnel 能力](https://developer.apple.com/documentation/networkextension/nepackettunnelprovider) 和同一个 App Group `group.com.example.rclash`。组名必须是 `group.` 加主应用 ID。
2. 为两个 ID 分别生成允许该真机安装的开发或 Ad Hoc 描述文件。签名证书及私钥留在本机钥匙串。使用[签名脚本](../scripts/sign-ios.sh)按扩展、主应用的顺序签署。脚本从描述文件读取 ID，写入对应的标识和权限。保留相同的主应用 ID、团队和共享组以便覆盖升级。

```bash
./scripts/sign-ios.sh Rclash-v0.2.8-ios-arm64-unsigned.ipa \
  app.mobileprovision tunnel.mobileprovision 'Apple Development: 姓名 (团队标识)' Rclash-signed.ipa
```

3. 使用 Xcode 的 Devices and Simulators 安装签名后的 IPA。导入配置，在「概览」点启动，确认系统添加 VPN 的提示。若已连接远程控制端点，先断开该端点。仅有普通应用签名时无法启动扩展。
4. 真机核对首次拒绝授权后重试、IPv4 出口、域名解析、节点测速、切换配置及无效配置回退。再检查锁屏、Wi-Fi 与蜂窝网络切换、退出并重开主应用、系统设置断开与重新连接。分别记录主应用和扩展的内存峰值。

扩展通过公开的 `NEPacketTunnelFlow` 读写 IPv4 数据包。系统 IPv6 流量不在此隧道覆盖范围内。主应用仅共享运行配置、节点选择和本地控制器凭据，扩展从共享容器读取配置。系统设置单独启动 VPN 时会复用上次保存的运行配置。

### 移动端应用更新

beta.7 及更早的移动客户端需要手动升级一次。新客户端与桌面共用 Ed25519 公钥，Android CI 读取仓库变量，iOS 本地构建通过 `gh variable get` 获取。每次发布移动包都要同时提升 SemVer 和 `versionCode`。Android APK 继续使用同一应用 ID 和签名证书。不要变更已发布版本的附件或复用构建号。

- 客户端在启动约 30 秒后、前台运行期间及回到前台时判断是否到期。自动检查距上次请求至少 6 小时，手动检查不受该间隔限制。关闭自动检查不影响到期订阅刷新。系统暂停或终止进程期间不保证执行定时任务。
- 从 GitHub 最近 10 个发布中筛选对应通道、架构和真机文件。移动测试版默认接收预发布，关闭后不降级。正式版和 Beta 均带移动附件。移动正式版默认只接收正式更新。验证固定仓库中的签名清单、版本、构建号、文件名、大小和摘要格式后才提示下载。检查失败、没有对应包和已是最新版分别显示。
- Android 经用户点击才下载到私有目录。离线恢复时重验清单与 APK。安装时核对包名、签名证书、版本名和构建号，在写入 `PackageInstaller` 会话时复核大小及 SHA-256。系统授权和安装确认都由用户完成。这个流程用于 GitHub 分发，若将来上架 Google Play，需按商店政策使用商店更新机制。
- iOS 真机只打开对应发布页。用户下载 IPA 后自行重签安装。模拟器不接收真机安装包。

**升级验收**

1. 用递增的两个测试构建验证手动检查、自动检查节流、离线恢复和切换 Beta 通道。确认仅桌面包的更高版本不挡住可用移动包。断网、清单签名错误、包被替换、错误证书和旧构建号均不能触发安装。
2. Android 在 API 26–27 和 35 及以上覆盖未知来源授权拒绝和授权后继续、取消、重试、缓存删除、存储不足及进程重建。分别在 VPN 开启和关闭时升级。下载和确认阶段不主动停止 VPN，系统覆盖安装可能断开。重开后核对配置、偏好和 VPN 提醒，确认没有自动建立隧道。
3. iOS 真机检查发布链接与重签说明。两端用远程端点和未启动内核的状态检查版本。将到期订阅带回前台，核对只刷新一次、失败退避及手动编辑期间的冲突保护。

### 构建和签名

两条通道都需要安装 wasm-bindgen-cli 0.2.130、JDK、Android Build Tools 的 apksigner，以及 wasm32-unknown-unknown、aarch64-apple-ios 和 aarch64-apple-ios-sim Rust 目标。可用 WASM_BINDGEN 指定可执行文件、APKSIGNER_JAR 指定签名工具。妥善离线备份 `~/.config/rclash-release/` 中的 `android-beta.p12` 和 `android-beta.pass`，私钥仅在本机使用。脚本固定了证书 SHA-256，换证会影响覆盖升级。

若签名工具安装在发布机的 Android Build Tools 缓存目录中，可在运行发布脚本前设置 `export APKSIGNER_JAR="$HOME/.cache/rclash-android-sign/android-16/lib/apksigner.jar"`。使用其他 SDK 位置时改为对应路径。

在 Apple Silicon Mac 上准备项目工具链、Xcode 和支持返回运行链接的 GitHub CLI，用 `gh auth login` 登录有发布权限的账号。同步版本、锁文件、移动构建号和更新记录，推送到 `main` 后，在同一提交的干净工作区运行

```bash
./scripts/release-macos.sh --parallel
```

1. 脚本先从 `main` 触发只构建的 Rune release（`platform=all`），同时触发 Rune Android。保留脚本输出的构建链接。Windows、Linux 在各自 runner 上构建并校验预编译 Concord，Arch 和 Nix 复用 Linux 生成的 DEB。同时本机制作 Web、iOS 真机和模拟器包，再构建 macOS 两种架构的 DMG 与 ZIP，检查签名和架构。最后下载并签署 Android 包。无需等待常规 CI 的 macOS runner。打包脚本不会安装或重启应用，也不会带入个人 GeoDB 和自定义内核。DMG 供手动安装，ZIP 供应用内更新。
2. 本机把四份 macOS 包和四份移动端及 Web 包上传到目标为当前提交的草稿，正文记录公钥和 SHA-256。确认桌面构建成功且远端 `main` 未移动后，脚本以 `publish_tag` 和 `desktop_run_id` 触发第二次 Rune release。它只接收本仓库、同一 `main` 提交、手动触发且成功的 Rune release 产物，检查 Windows 与 Linux 编译时的更新公钥和附件集合。脚本输出的最后一个链接是发布任务，需跟进到成功。
3. 发布任务核对草稿状态、提交、公钥及下载摘要。[签名脚本](../scripts/sign-update.py)只在 GitHub 的签名步骤读取私钥，为八份桌面包、最终签名后的 Android APK 和未签名的 iOS 真机 IPA 共十份文件签署更新清单，同时签入整数 `mobile_build`。Web、模拟器和[三份发行版附件](../packaging/linux/README.md)仅计入 `SHA256SUMS`。发布前逐项核对 17 份附件，`SHA256SUMS` 应有 16 行，覆盖除自身之外的全部上传文件。缺少任何平台的包都要停止发布并补齐。发布时用对应版本的变更记录替换草稿正文。
4. 含预发布标识的版本仅发布为 Pre-release。正式版同步全部 17 份附件到 Gitee，并从 `website` 分支部署官网。跟进两项任务直至成功。只有开启 Beta 通道的客户端接收测试版。

### 独立 `macos-x86_64`（Intel Mac）包

从 `v0.2.8-beta.3` 起提供独立的 `Rclash-<tag>-macos-x86_64.{dmg,zip}`，不与 `arm64` 合并为 Universal 包。在 Apple Silicon Mac 上直接交叉构建：

1. **前置工具链**（仅首次）：执行 `rustup +1.100.0 target add x86_64-apple-darwin`，使用 Xcode 的 `clang -arch x86_64`。
2. **构建与缓存**：[build-macos.sh](../packaging/build-macos.sh) 支持 `--target x86_64-apple-darwin`，显式设置 `MACOSX_DEPLOYMENT_TARGET=13.0`（与 `Info.plist` 的 `LSMinimumSystemVersion` 对齐），产物输出到 `dist/macos/x86_64/Rclash.app` 与 `dist/macos/Rclash-macos-x86_64.{dmg,zip}`，并拒绝在 `arm64` 宿主机上 `--install`。 [release-core.py](../scripts/release-core.py) 按目标架构隔离 `.cache/concord-prebuilt/<tag>/<target>/` 缓存，避免覆盖 `arm64`。
3. **自动更新与发布**：[app_update.rs](../crates/rclash_backend/src/app_update.rs) 与 [app_updater.rs](../crates/rclash_backend/src/app_updater.rs) 已接入 `("macos", "x86_64") => "macos-x86_64.zip"`；[release-macos.sh](../scripts/release-macos.sh)、[release-draft.py](../scripts/release-draft.py)、[release.yml](../.github/workflows/release.yml)、[sign-update.py](../scripts/sign-update.py) 与 [mirror-gitee.py](../scripts/mirror-gitee.py) 使用四份 macOS 包和八份桌面包的命名约定。
4. **验收范围**：本机可借 Rosetta 2 做基础启动冒烟测试，GPU 渲染、TUN 与特权服务仍需在 Intel Mac 实机验收。

### 分步操作与恢复

使用旧版 GitHub CLI 或需要单独准备移动端与 Web 包时，可分步执行。先准备预览包，再运行不带参数的 `./scripts/release-macos.sh` 完成 macOS 打包、上传和云端构建发布。

```bash
gh workflow run android.yml --ref main
./scripts/package-previews.sh local
gh run list --workflow android.yml --commit "$(git rev-parse HEAD)"
# 取上面成功运行的编号作为 RUN_ID
./scripts/package-previews.sh android "$RUN_ID"
```

脚本核对工作流、提交、分支和归档元数据后才签署 APK。四包和摘要暂存于 `target/packages/<提交 SHA>/`。每包的 `rclash-build.json` 同目录必须含 `Twemoji-NOTICE.txt` 与 `Anton-OFL.txt`。收包时还会核对两份 iOS 包内的短版本、构建号与目标平台，真机 IPA 的 Packet Tunnel 扩展、Android 的两个原生库，以及两端的 Concord 版本和许可文件。

- 仅打本机包用 `./packaging/build-macos.sh`。在 Rune release 留空 `publish_tag` 时，`platform` 默认 `windows` 只构建 Windows 产物，`linux` 只构建 Linux、Arch 和 Nix 产物，`all` 构建全部桌面产物，均不会签名或发布。仅填写 `publish_tag` 或推送标签时重新构建全部云端桌面包。单独运行 Linux distribution packages 可重打仓库配方固定的公开版本。
- `./scripts/release-macos.sh --stage-only` 只上传草稿。随后在同一提交上手动运行 Rune release 并填写 `publish_tag`，或推送对应的版本标签。两种方式选其一。单独推标签无法生成 macOS 包。
- 草稿完整但触发失败时，在同一提交的 `main` 手动运行 Rune release，填写 `publish_tag`。已成功构建全部桌面包时，将首次 Rune release 运行链接末尾的数字填入 `desktop_run_id`。若产物过期，留空该编号以重新构建。云端任务中断时优先重跑原任务的失败步骤，保留已上传且摘要相同的附件。不要修改草稿正文或手动发布。若草稿不完整、版本或摘要不符，先检查对应提交和文件，仅在确认未发布后清理错误草稿，已发布标签不得重用。

### 构建耗时与缓存

Windows、Linux 和 Android 发布任务只在 `main` 写入 Rust 依赖缓存。测试分支可恢复主分支缓存。推送到 `main` 的 Cargo 清单、锁文件、Rust 工具链、Cargo 配置或桌面构建工作流变更会触发 Windows 预热。精确命中时跳过预热编译，其他情况使用发布参数构建，不上传安装包。实际发布始终编译客户端。桌面任务摘要记录精确命中、恢复了部分编译依赖或未恢复编译依赖，以及 Cargo 耗时。

桌面打包默认由 `scripts/release-core.py` 查询 Concord 官方 GitHub 最新稳定版。脚本从同一份发布元数据读取目标平台压缩包和独立可执行文件的 SHA256，分别校验下载和解压结果。缓存按完整标签与平台隔离，复用前会重新核对二进制摘要。缺少目标文件或摘要时打包失败。包内的 `Concord-version` 保存完整标签，包括 `+3` 这类数字构建号。使用 `--rebuild` 编译固定源码或通过 `RCLASH_CONCORD_BIN` 指定文件时，脚本不写入官方标签。

桌面端的 Concord 稳定版独立于 Rclash 应用更新通道。程序在启动一分钟后首次检查，随后每六小时检查一次。下载文件先按 GitHub 发布元数据中的 SHA256 校验，存放在按摘要命名的目录。切换前用候选内核验证运行配置。特权服务继续使用原槽位，用户确认安装并授权后才同步到备用槽位。新内核通过控制器版本、混合端口和 TUN 状态检查后才写入 `concord-current.json`。切换失败会尝试重启旧内核。后续启动优先使用版本较新的随包内核或已验证的下载版本。

Android 和 iOS 真机包分别在构建时解析上游最新稳定版。GitHub 自动生成的源码归档没有单独的发布摘要，因此脚本用 Git 获取指定标签、校验对象并比对解析时记录的完整提交。标签移动、C 接口不匹配或源码准备失败时构建中止。两端使用独立的 `cargo build --locked` 编译内核，保留 CA 文件的 SHA256 校验，默认跳过可选的 Tailscale 动态库。Android 额外核对动态库导出符号。内核和许可文件以 SHA256 校验缓存，移动包的 `Concord-version` 记录标签和提交。手机通过安装新版应用更新原生库。

| 场景 | 如何减少重复工作 |
| --- | --- |
| 本机 macOS 安装 | `./packaging/build-macos.sh --install --no-dmg` 使用开启增量编译的 `release-local`，跳过 DMG 和 ZIP。资源准备与编译并行。已有归档不会刷新。需要分发时运行不带参数的脚本，签名后同时生成 ZIP 与 DMG。 |
| 日常 CI | 仅改网站、文档或根目录 Markdown 时跳过 Rust CI。其余变更运行预览包校验用例、共享库测试和移动端库构建。三桌面平台先构建 Rune 客户端与独立脚本运行器，再执行工作区测试。Web 与移动应用打包见上方发布步骤。 |
| 正式发布 | macOS 保留原生和 Intel 交叉编译缓存。云端优先从 `main` 触发。客户端恢复 Rust 依赖缓存，桌面端打包直接下载并校验预编译 Concord，Android 命中缓存时跳过源码构建。 |
| 打包与签名 | 每个平台只下载本次工作流的客户端归档，打包时直接拉取预编译 Concord。`--package-only` 和 `-PackageOnly` 跳过客户端编译，仅供已有匹配产物的打包任务使用。发布任务只收集 `desktop-*` 最终产物和本机草稿。 |

macOS 的 `release-local` 安装包在签名前裁剪本地符号。排查崩溃时，可使用同一次构建保存在 `target/release-local/` 下的原始可执行文件。

macOS 默认不随包附带 GeoDB，也不会自动读取 `.cache/core-assets/`。已有安装继续使用用户目录中的数据库。若要让新安装离线使用地理分流规则，打包时将 `RCLASH_GEODB_DIR` 指向备有相应数据的目录。例如，在 Apple Silicon 上使用已缓存的数据库时运行以下命令。

```bash
RCLASH_GEODB_DIR="$PWD/.cache/core-assets/arm64/geodb" ./packaging/build-macos.sh --install --no-dmg
```

脚本只打包该目录中已有且非空的 `Country.mmdb`、`geoip.dat`、`geosite.dat` 和 `ASN.mmdb`。指定目录中没有符合条件的文件时，脚本会在编译前退出。

#### 调度调整前的基线

[beta.5 发布记录](https://github.com/2716190547/Rclash/actions/runs/51598048081)共用 31 分 14 秒。两平台均未命中 Concord 缓存。下表取 Cargo 输出，不含排队、环境准备、归档与上传。

| 平台 | 客户端 | Concord | 原串行编译合计 |
| --- | ---: | ---: | ---: |
| Windows | 12 分 18 秒 | 14 分 27 秒 | 26 分 45 秒 |
| Linux | 5 分 29 秒 | 6 分 47 秒 | 12 分 16 秒 |

下次比较时分别记录冷构建和缓存命中。对照 Actions 中 `client` 与 `concord` 的起止时间，按较晚结束的任务计算等待时间。再计入 `package`、发行版打包和发布耗时。额外 runner 的排队、传输和启动也计入总时间。镜像同步单独记录。

#### v0.2.2 编译耗时记录

以下取自 [首次构建](https://github.com/2716190547/Rclash/actions/runs/49758688728) 和 [发布构建](https://github.com/2716190547/Rclash/actions/runs/49763913326) 的 Cargo 日志。首次构建在上传安装包并保存内核缓存后取消，以便纳入字体修复。发布构建复用了 Rust 依赖和固定版本的 Concord。两次提交有少量差异，数据用于定位耗时，不含排队、恢复缓存、打包和上传。

| 平台 | 首次编译 Rclash | 首次编译 Concord | 缓存命中后合计 |
| --- | ---: | ---: | ---: |
| macOS arm64 | 9 分 42 秒 | 9 分 37 秒 | 3 分 03 秒 |
| Linux x86_64 | 7 分 51 秒 | 8 分 26 秒 | 2 分 13 秒 |
| Windows x86_64 | 11 分 14 秒 | 14 分 00 秒 | 3 分 13 秒 |

### Gitee 正式版镜像

发布任务直接调用 [镜像工作流](../.github/workflows/mirror-gitee.yml)。手工在 GitHub 发布正式版时也会触发同步。镜像只存放发行附件和下载说明，源码保留在 GitHub。草稿和预发布版不参与同步。

[镜像脚本](../scripts/mirror-gitee.py) 读取 GitHub 发行页，只下载缺失的附件，按 GitHub 提供的 SHA-256 校验后上传。从 v0.2.8 起，确认八个桌面包、三份发行版附件和四份移动端及 Web 包都已就位，再依次同步 `SHA256SUMS` 和原始的 `Rclash-update.json`。客户端只使用镜像 API 提供的稳定版标签，在固定域名下载并按内置公钥验证。

发布前确认 Gitee 仓库的剩余附件配额。v0.2.8 的全套附件约占 400 MB。若上传返回配额不足，保留未完成的镜像，先扩容或取得明确授权后清理指定的旧版镜像附件。清理前对照 GitHub 的同版文件名与大小，保留 GitHub 原件。

若镜像失败，保留已发布的 GitHub 版本，在 **Mirror stable release to Gitee** 中指定原标签补传即可。也可待线上任务结束后，在已登录 `gh` 并配置了 `GITEE_TOKEN` 的发布机上执行 `python3 -Bu scripts/mirror-gitee.py v0.2.8`。省略标签时同步最新正式版。不要重建同名安装包或重签清单。

## 下载与提示

配置了验证公钥且使用受支持安装目录的桌面版会在启动 30 秒后检查更新，之后每 6 小时一次。发现新版后自动下载、验签并交给更新助手安装和重启。「接收 Beta 测试版更新」控制是否接受预发布清单。切换通道后，按新通道重新验证缓存。仅远程端点、Windows 便携版、Linux 及不支持的安装位置继续手动下载或通过包管理器升级。

「关于与诊断」中的「下载更新」在应用内下载并校验安装包。「更新说明 → 查看下载」打开已验证候选版本的发布页。未发现候选版本时，正式通道打开最新正式版，Beta 通道打开版本列表。此入口也适用于没有验证公钥、仅使用远程端点或不支持应用内安装的环境。

客户端在数据目录的 `updates/` 保存已校验的安装包和签名清单 `release.json`。启动时在后台重新验证签名、版本、平台、文件大小和 SHA-256。验证通过后，即使离线也能显示「安装更新」，此时跳过重复检查。安装时会再次验证独立副本。包丢失或校验失败时允许重新检查更新。

## 切换与恢复

macOS 支持 `Rclash.app` 以及兼容的 `Rclash Rune.app`，后者会保留原启动项路径和可执行文件名。Windows 需要安装版目录及卸载器（支持自定义安装路径）。手动点击「安装更新」或后台自动更新都会先核对本机托管状态、系统代理、TUN 和 mixed port，再将安装包展开到同卷临时目录。交接前再次核对代理状态和端口。Windows 使用 NSIS 的 `/S /RCLASHSTAGE` 模式，暂不改动快捷方式和卸载信息。启用 TUN 时，在旧代理运行期间预先同步受信任内核。取消授权或准备失败会终止更新。

更新助手收到回滚配置和明确的安装信号后，等待原进程退出，再将原安装移入备份目录。切换会短暂重启托管内核。新应用确认配置匹配、托管内核运行、端口可连、系统代理与 TUN 状态恢复后，助手才清理备份。外部内核由用户自行管理。

正常启动失败时助手尝试恢复原安装和偏好设置并重新启动。若系统锁定文件导致无法复原目录，助手会尝试从同级 `.rclash-update-*/previous` 启动，并保留备份。遇到断电、磁盘损坏或回滚失败时，请保留该目录，先确认代理和应用的运行状态，再处理安装文件。
