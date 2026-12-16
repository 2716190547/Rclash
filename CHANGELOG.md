# 版本记录

## 0.2.2

- macOS Apple Silicon 和 Windows 默认安装版可在后台下载更新。校验完成后，点击概览右上角或「设置 → 关于与诊断」中的「安装更新」即可安装并自动重启。Windows 便携版和 Linux 提供下载入口。
- 使用 Ed25519 验证更新清单，用 SHA-256 核对安装包。重启后检查托管内核、代理端口、系统代理和 TUN 状态，失败时尝试回滚。
- 增加 [Gitee 正式版镜像](https://gitee.com/zeng_sc/rclash-releases/releases)。GitHub 连接失败时可从镜像获取更新，两个渠道共用同一份签名清单。
- 连接列表在后台排序，日志按需分批处理，减少代理和规则页的重复搜索。断开数据流后自动重连。
- 修复 Windows 和 Linux 启动时因快捷键解析失败而直接退出的问题。命令面板在这两个平台使用 `Ctrl+K`，macOS 继续使用 `⌘K`。
- 为 Windows 应用、开始菜单、任务栏、安装器和卸载器补齐带底图标。统一 Linux 桌面图标和 macOS 备用图标，并更新官网与文档站的深浅色标志。
- 首次使用时，可从概览页导入 Clash Verge、Clash Verge Rev 或 FlClash 的配置。
- 优化概览、代理、连接和日志页的刷新，减少大列表排序和后台采样对界面的影响。
- 内置 [Concord 0b9ec3d](https://github.com/concord-net/concord/tree/0b9ec3d6200428f03647bda4de7a534878021aa7)。macOS 新增 ZIP，Linux 新增 DEB。

从旧版升级请手动安装 v0.2.2。Windows 用户可运行 `Rclash-v0.2.2-windows-x86_64-setup.exe` 覆盖安装。使用便携版时，请完整解压新 ZIP 后再启动 `rclash_app.exe`。

## 0.2.0

Rclash 首个正式版，支持 macOS（Apple Silicon）、Windows（x86_64）和 Linux（x86_64）。

### 本次更新

- 重新设计概览页，集中显示当前出口、节点延迟、实时流量和常用服务的连通状态。
- 支持 12 种界面语言。首次启动跟随系统语言，也可在「设置 → 界面语言」单独选择。
- 连接速率按实际采样间隔计算，减少刷新间隔变化造成的读数偏差。
- 优化日志和连接列表的数据共享。关闭主窗口时释放临时缓存，保留托盘和代理服务。

### 安装与升级

下载对应平台的安装包，使用同页的 `SHA256SUMS` 核对文件。首次使用请自备订阅链接或 Clash YAML 配置。升级会保留已保存的内核和语言选择。

- **macOS** 使用 ad-hoc 签名，尚未公证。
- **Windows** 运行 `Rclash-v0.2.0-windows-x86_64-setup.exe` 安装后从开始菜单启动，或完整解压 ZIP 后运行 `rclash_app.exe`。安装包未签名，尚未接入 Windows 服务宿主。
- **Linux** 解压后运行 `Rclash.AppDir/usr/bin/rclash_app`。

仅内置 [Concord b7828ab](https://github.com/concord-net/concord/tree/b7828ab388e230a3cb85219d937a35a52be93cb7)。需要其他内核时可在设置中下载。发布包不含 GeoDB，使用地理分流规则时请按配置要求补齐数据文件。

## 0.1.2

- 三平台仅附 Concord b7828ab，新配置默认选用 Concord。其他内核保留设置页下载入口。
- 0.1.1 构建已取消，未发布。

## 0.1.1

- 修复 Windows 注册表 API 返回值的类型比较，并显式启用托盘窗口类需要的 GDI。
- 0.1.0 的 Windows 编译失败，未生成发布。

## 0.1.0

- 首次打包 macOS arm64、Linux x86_64 和 Windows x86_64 桌面客户端。
- 将通用控件和动效迁入 Mark UI 0.1.0，统一设置页布局与主题接口。
- 使用 Cargo 工作区版本生成 macOS 版本信息及发布包名称。
