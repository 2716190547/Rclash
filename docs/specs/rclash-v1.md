# Spec: Rclash v1.0

> 领域术语统一遵循 [GLOSSARY.md](../../GLOSSARY.md)，视觉与控件令牌见 [design-system.md](../design/design-system.md)，架构决策记录见 [ADR-0001](../adr/0001-two-phase-dual-backend-architecture.md) 至 [ADR-0006](../adr/0006-destroy-on-close-window-lifecycle-and-cross-platform-tray.md)。

## Problem Statement

Clash Verge Rev 当前基于 WebView + MUI 的前端在视觉与交互上存在明显痛点：外层描边叠套、留白松散、高密度监控视图可读性差；常驻后台时 WebView 内存占用偏高；跨平台原生桌面体验（macOS 透明标题栏与菜单栏速率、Linux Wayland 窗口装饰与无 GTK 托盘、Windows 原生托盘响应）不够精细。同时，用户在日常代理工作流中高度依赖真实生产配置——包括 400+ 行 `Script.js` 动态分流覆写、多策略组高频切换、System Proxy 与 TUN 双开——若在重写前端时割裂这些能力或冒险与 Clash Verge 共写同一配置目录，会直接破坏日常使用稳定性。

## Solution

构建 **Rclash**——一款基于 Rust + GPUI 的跨平台（macOS / Windows / Linux）原生桌面代理客户端与 Mihomo 内核控制器。Rclash 直接复用 ZMark 已升级并验证的 `gpui-pre = 0.3.16` + `gpui-component = 0.13.0` 依赖基线与「一层容器、无多余描边、温润克制」设计语言，针对高频网络监控升级等宽数字、语义状态色阶与响应式双栏布局，并通过 **两阶段、六阶段可独立交付** 的演进路线落地：
- **阶段 1–3（Phase 1）**：通过统一传输层连接外部/本机已运行的 Mihomo 内核，零风险完成全套原生 GPUI 前端、三端托盘与高负载性能验收。
- **阶段 4–6（Phase 2）**：引入独立数据目录、只读 Clash Verge 一键导入器、隔离沙箱 JS 覆写引擎、托管 Mihomo 内核、崩溃安全多网卡 System Proxy 与双轨制 TUN 服务，成为完全独立的桌面客户端。

## User Stories

### 连接与多端点发现
1. As a macOS/Windows/Linux 用户，I want Rclash 启动时自动探测本机运行中的 Clash Verge Socket/Named Pipe 或常见 Mihomo 控制端口（并将 `401` 识别为「需输入密钥」），so that 我无需手动配置即可在 Phase 1 立即接管节点与监控。
2. As a 拥有软路由或 NAS 远端 Mihomo 的用户，I want 添加并切换多个本地或远程 `http://` / `https://` `Core Endpoint`（支持 `Bearer` Secret 与可选自签证书/LAN 放行），so that 一套客户端即可管理多台设备上的内核。
3. As a 同时运行 Clash Verge Rev 的 Phase 1 用户，I want Rclash 根据 `BackendCapabilities` 自动隐藏或只读化外部不可控的 `System Proxy` / `TUN` / `Profiles` 变更入口，so that 两个客户端不会互抢系统代理或导致 `verge.yaml` 静默漂移。

### Home 与实时监控
4. As a 日常用户，I want 在 Home 页通过 `Routing Mode` 分段控件一键切换 `Rule` / `Global` / `Direct`，并在 60 秒双线平滑面积图上观察实时上下行速率与内存占用，so that 我能一眼确认流量走向与核心健康度。
5. As a 长时间挂机用户，I want Home 页优先从 1Hz `/traffic` 获取累计流量，轮询 `GET /connections` 获取活跃连接数及备用统计值，并在关闭主窗口时挂起非必要 WebSocket，so that 后台常驻不会产生多余的网络与内存开销。
6. As a 高频切换用户，I want 在 Home 页置顶 1–2 个常用 `Selector` 策略组快捷卡片，so that 不必切去 Proxies 页就能完成常用节点切换。

### Proxies 与测速
7. As a 拥有十余个自动生成策略组的用户，I want Proxies 页在宽窗下展示「左策略组列表 + 右节点网格/列表」双栏并在窄窗（`<= 820px`）自动退化为单栏，so that 切换策略组与节点时不必在超长单列手风琴中反复滚动。
8. As a 用户，I want 对节点进行组内搜索、按延迟/名称排序、隐藏不可用节点、切换紧凑网格或密集列表，并触发整组批量测速（`GET /group/{name}/delay`，对 CJK/Emoji/`/` 正确编码），so that 我能快速选出低延迟可用节点。
9. As a 使用外部节点集的用户，I want 在 Proxies 页查看并手动刷新 `Proxy Provider` 状态与节点数量，so that 我能随时同步机场更新。

### Connections、Rules 与 Logs
10. As a 排障用户，I want 在 Connections 页使用支持多列排序、冻结表头与右侧详情抽屉的虚拟化表格查看活跃与已关闭连接，并支持单条或全部关闭连接，so that 上千条并发连接下界面依然流畅不卡顿。
11. As a 分流规则用户，I want 在 Rules 页对 10 万级规则进行后台防抖检索，并查看或刷新 `Rule Provider`，so that 搜索规则时不会阻塞 UI 主线程。
12. As a 调试用户，I want 在 Logs 页实时查看带有级别过滤（`Silent`/`Error`/`Warning`/`Info`/`Debug`）、暂停滚动与脱敏复制的 5,000 条环形缓冲日志，so that 排查连接问题既直观又不会泄露密钥。

### 外观、国际化、壳层与系统托盘
13. As a 偏好简洁原生质感的用户，I want Rclash 默认跟随系统明暗（浅色暖纸 `#FAF9F6` + 鼠尾草绿强调，深色温润炭黑），同时保留 ZMark 全部 8 套调色板、自定义主题编辑与界面缩放，so that 视觉风格既克制统一又可个性化调节。
14. As a 双语环境用户，I want 首版内置完整 EN / ZH-CN 双语支持（默认跟随系统并在设置页即时切换），so that 界面与术语在两种语言下都清晰一致。
15. As a 键盘流用户，I want 使用 `Cmd/Ctrl+K` 打开全局命令面板完成页面跳转、模式切换、切节点、切 Profile 与切端点，并支持可折叠左侧边栏与底部运行态微缩摘要，so that 高频操作无需频繁移动鼠标。
16. As a 三端桌面用户，I want 关闭主窗口时销毁窗口释放显存并驻留系统托盘（macOS 主线程支持可选固定宽度防抖动菜单栏网速与 Dock 隐藏开关，Windows 独立 STA 线程响应迅速，Linux 使用纯 Rust `ksni` 无 GTK 依赖且无 watcher 时优雅退化），so that 后台挂机轻量且符合各操作系统原生习惯。

### Phase 2 独立客户端、覆写与 TUN
17. As a Clash Verge Rev 迁移用户，I want 使用只读一键导入器（支持便携版目录选择）迁移我的订阅、本地 YAML、Merge、JS Script、链式规则与 GeoDB，并获得跳过项报告，so that 零风险迁入 Rclash 独立数据目录且不改动原 Clash Verge 目录。
18. As a 重度分流用户，I want 在托管模式下使用 6 阶段 `OverridePipeline`（展开 YAML `<<` 锚点、全局/单配置 Merge、隔离沙箱执行 `main(config, profileName)`、注入控制通道保护、`mihomo -t` 校验），配合内置 `tree-sitter` 高亮编辑器、异步限流 `Diff` 预览与捕获的 `console` 日志，so that 即使脚本写错或死循环也会自动回滚到 `last_good` 而不崩掉客户端。
19. As a 独立运行用户，I want Rclash 内置官方稳定版 `mihomo` Sidecar 与基线 GeoDB（支持设置页更新/切 Alpha/自定义内核），在启动前检测端口与 TUN 冲突，并在启用 `System Proxy` 后即使遭遇 `SIGKILL` 也能通过持久化快照或 `rclash_service` 自动恢复原代理设置，so that 不会断网。
20. As a TUN 模式用户，I want 在日常普通权限运行 `System Proxy` 的同时，按需一键安装 `rclash_service` 实现无密码开启 `TUN`（或在未装服务时走单次授权 / Linux `setcap` 降级），so that 既守住最小权限安全红线又免去每次弹窗输密码的麻烦。

## Implementation Decisions

### 1. ZMark 最新依赖基线直接复用（对齐 ZMark Commit `4a62b35`）

已核实 [ZMark](file:///Users/apple/Documents/工作区/ZMark) 提交 `4a62b35`（`chore(deps): upgrade gpui-pre to 0.3.16 and gpui-component to 0.13.0`），Rclash 独立仓库直接复用其已验证的 toolchain、编译 profile 与精确版本矩阵：

- **Toolchain（`rust-toolchain.toml`）**：`channel = "1.100.0"`，`profile = "minimal"`，`components = ["rustfmt"]`。
- **Workspace Profiles（根目录 `Cargo.toml`）**：
  - `[profile.dev]`: `debug = "line-tables-only"`
  - `[profile.dev.package."*"]`: `opt-level = 1`, `debug = false`
  - `[profile.release]`: `strip = true`, `lto = "thin"`, `codegen-units = 4`, `opt-level = "s"`
- **GPUI 与 UI 组件（复用自 `crates/zmark_app/Cargo.toml`，仅补充 Rclash 所需的 3 个 `tree-sitter` 特性）**：
  - `gpui = { package = "gpui-pre", version = "=0.3.16", default-features = false, features = ["font-kit", "wayland", "x11", "windows-manifest"] }`
  - `gpui_platform = { package = "gpui-pre-platform", version = "=0.3.16", default-features = false, features = ["font-kit", "wayland", "x11", "runtime_shaders"] }`
  - `gpui-component = { version = "=0.13.0", default-features = false, features = ["gpui-pre", "tree-sitter-yaml", "tree-sitter-javascript", "tree-sitter-diff"] }`
  - `gpui-base = { version = "=0.13.0", default-features = false, features = ["gpui-pre"] }`
  - `gpui-kit-assets = { version = "=0.13.0", default-features = false, features = ["gpui-pre"] }`
- **GPUI 无头测试 `dev-dependencies`（精确复用 ZMark）**：
  - `gpui = { package = "gpui-pre", version = "=0.3.16", default-features = false, features = ["font-kit", "test-support"] }`
  - `gpui-component = { version = "=0.13.0", default-features = false, features = ["gpui-pre", "test-support"] }`
  - `gpui_platform = { package = "gpui-pre-platform", version = "=0.3.16", default-features = false, features = ["font-kit", "wayland", "x11", "runtime_shaders", "test-support"] }`
- **共享基础库复用（来自 `zmark_core` & `zmark_app`）**：`serde 1.0` (`derive`)、`serde_json 1.0`、`toml 0.8`、`thiserror 2.0`、`dirs 6.0`、`tempfile 3.17`、`percent-encoding 2.3`、`futures 0.3`、`semver 1.0`、`hex 0.4`、`ring 0.17`、`image 0.25.10` (`png`, `jpeg`, `gif`, `webp`)、`usvg 0.49`；Windows 构建依赖 `embed-resource 3.0`；macOS 平台依赖 `cocoa 0.26`、`objc 0.2.7`、`core-foundation 0.10`、`core-graphics 0.24`、`foreign-types 0.5`。
- **Rclash 新增专用依赖**：`tokio`（2-worker `TokioBridge`）、`async-channel`、`hyper 1.13`、`tokio-tungstenite 0.30`、`tokio-rustls` + `webpki-roots`、`serde_yaml_ng 0.10`、`tray-icon = "=0.28.0"`（Linux `default-features = false, features = ["ksni"]`）、`muda = "=0.22.2"`（Linux `features = ["snapshot"]`）、`sysproxy 0.3`、`boa_engine 0.22`、`boa_runtime 0.22`。
- **已验证的 `0.3.16` 异步开窗模式**：沿用 ZMark `4a62b35` 验证的 `cx.open_window(...)` 异步返回 `Task` 模式，在 `cx.spawn(async move |_| ...).detach()` 中等待句柄并存入全局状态槽位。

### 2. Workspace 模块与接口边界

5-Crate 单向依赖拓扑：`rclash_app` → `rclash_backend` → `rclash_core`；独立可执行辅助 crate：`rclash_script_runner`（Phase 2）、`rclash_service`（Phase 2）。

- **`rclash_core`**（零 GPUI、零 Tokio）：
  - 领域模型：`CoreEndpoint`、`Profile`、`Subscription`、`Override`、`RuntimeConfig`、`RoutingMode`、`TrafficTakeover`、`ProxyGroup`、`ProxyNode`、`ProxyProvider`、`RuleProvider`、`ConnectionSnapshot`、`RuleEntry`、`LogEntry`。
  - 能力契约：`BackendCapabilities`（`is_managed`、`is_remote`、`can_manage_profiles`、`can_control_sysproxy`、`can_control_tun`、`allow_runtime_config_patch`）与 `CoreBackend`、`MihomoTransport`、`PlatformAdapter`、`ScriptEngine` trait。
  - 持久化与多语言：`Preferences`（`preferences.toml`）与 `ProfileIndex`（`profiles.toml`），均带 `schema_version = 1` 与前向兼容迁移器；静态枚举驱动的 `En` / `ZhCn` 双语表；8 套调色板 + WCAG ≥ 4.5:1 `readable()` 求解器 + 语义状态色；`TrafficHistory(60)` 与 `LogBuffer(5_000)` 有界环形缓冲。
- **`rclash_backend`**（Tokio 运行时）：
  - `MihomoTransport`：`Http { base_url, secret, tls_mode }`、`UnixSocket { path }`、`NamedPipe { path }` 统一承载于 `AsyncRead + AsyncWrite + Unpin + Send`；自动探测本机端口/Socket/Pipe 并将 `401` 标记为 `RequiresSecret`；Windows Pipe 处理 `ERROR_PIPE_BUSY (231)` 退避重试与 HTTP/1.1 keep-alive 池；全动态路径段严格百分号编码。
  - 四态流控：关窗挂起 `/connections`、`/logs`、`/memory`（仅 macOS 开启菜单栏实时速率时保留 `/traffic`）；Home 用 1Hz `/traffic` + `GET /connections` 轮询（首次立即请求，通常间隔 3s，活跃连接数 ≥ 1,000 或请求失败后间隔 8s）；Connections `<= 2Hz` 合并推送；Logs `<= 4Hz` 批量推送；Rules/Connections 检索 120ms 后台防抖。
  - Phase 2 组件：`CoreSupervisor`（冲突检测 + `mihomo` 托管）、`OverridePipeline`（6 阶段确定性管道 + `apply_merge()` + `mihomo -t` 校验 + `last_good` 回滚）、`ClashVergeImporter`（只读导入 + 跳过项报告）、GeoDB 供给与更新、订阅抓取（解析 `Subscription-Userinfo` + 可配 UA + `Direct`/`Via Proxy`/自动回退）、`0600`/owner-ACL 与密钥脱敏、`sysproxy_backup.json` + `sysproxy_dirty.lock` 崩溃恢复。
- **`rclash_script_runner`**（Phase 2 无 GUI 独立沙箱二进制）：
  - `boa_engine 0.22` + `boa_runtime 0.22` 暴露捕获版 `Console` 与 `structuredClone`/`atob`/`btoa`（零 I/O）；自定义计数 `#[global_allocator]` 在三端统一硬限 `256 MiB` 堆内存；配合 `RuntimeLimits` 与 5 秒超时强杀。
- **`rclash_service`**（Phase 2 跨平台提权守护进程）：
  - LaunchDaemon / Windows Service / systemd；仅从 root/SYSTEM 属主目录执行已验证二进制（Linux `fexecve`、macOS/Windows ACL + SHA-256）；强制将 `mihomo -d` 置于 root/SYSTEM 属主每用户目录；全路径字段 YAML 清洗与长连接 IPC 鉴权（`SO_PEERCRED` / `LOCAL_PEERCRED` / Windows DACL + `ImpersonateNamedPipeClient` SID），IPC EOF 立即停核并按 OS 精确恢复代理（macOS `networksetup`、Windows `HKEY_USERS\<client-SID>`、Linux 停核 + 用户会话脏标记恢复）。
- **`rclash_app`**（GPUI 前端）：
  - `TokioBridge` 全局状态（2-worker Tokio + `AbortOnDropHandle` + `async-channel`）；`QuitMode::Explicit` 关窗销毁/托盘重建（状态存 `RclashAppState`）；ZMark 对齐的三端窗口装饰（防止 Linux SSD 双标题栏）；三端托盘线程模型（macOS 主线程、Windows STA `HWND_MESSAGE` + `PostMessageW(WM_APP + 1)`、Linux `ksni` + `muda/snapshot`）；7 大页面 + `Cmd/Ctrl+K` 命令面板。

### 3. 任务拆解：6 个可独立交付阶段

#### Stage 1：Workspace 基座、ZMark 依赖复用与 Mihomo 统一传输层（Phase 1 底座）
- **目标**：搭建与 ZMark 对齐的 Rust Workspace 与独立工具链，完成 `rclash_core` 基础模型及 `rclash_backend` 外部 Mihomo 通信闭环。
- **核心交付物**：
  - `rust-toolchain.toml`、`Cargo.toml`（复用 ZMark `4a62b35` 编译配置与精确 GPUI 版本矩阵）。
  - `rclash_core`：领域类型、`BackendCapabilities`、`CoreBackend`、`Preferences`/`ProfileIndex` (`schema_version = 1`)、i18n (`En`/`ZhCn`)、主题/WCAG 计算、环形缓冲。
  - `rclash_backend`：`MihomoTransport`（HTTP/HTTPS+WS、Unix Socket、Named Pipe 含 `ERROR_PIPE_BUSY` 重试）、端点自动发现（含 `401` 识别）、REST/WS 核心接口封装。
- **依赖前提**：无（起点阶段）。
- **出口门禁**：`cargo check --workspace` 与 `cargo tree -d` 在三端 CI 通过（无重复 `gpui`）；Mock Mihomo HTTP/UDS/Named Pipe 无头测试全绿；8 套明暗主题 WCAG ≥ 4.5:1 测试通过。

#### Stage 2：应用壳层、设计系统、三端托盘与 Home / Proxies 核心闭环（Phase 1 MVP）
- **目标**：跑通可交互的 GPUI 主窗口、三端窗口装饰与系统托盘，连入本机 `verge-mihomo` 完成日常切节点与看流量核心闭环。
- **核心交付物**：
  - `rclash_app`：`TokioBridge`、异步 `open_window`、`QuitMode::Explicit` 关窗销毁与托盘重建、`RclashAppState`、`design-system.md` 令牌与主题同步。
  - 三端窗口装饰（macOS 静态红绿灯安全区、Windows 自绘按钮、Linux `WindowDecorations::Server` + 条件 CSD）与三端托盘（macOS 主线程含固定宽度网速、Windows STA `HWND_MESSAGE`、Linux `ksni` 含无 watcher 降级）。
  - `ShellView`（可折叠左侧栏 + 底部运行态摘要 + `Cmd/Ctrl+K` 命令面板）、`HomeView`（受 `BackendCapabilities` 门控 + 60s 流量图 + 3s 连接摘要）、`ProxiesView`（响应式双栏 + 网格/列表 + 组测速）。
- **依赖前提**：Stage 1 完成。
- **出口门禁**：本机 macOS 实连 `verge-mihomo.sock` 正常渲染流量图、策略组与节点切换；三端托盘菜单与开关窗不崩溃、Linux 不出现双标题栏。

#### Stage 3：Connections / Rules / Logs / Profiles（端点态）/ Settings 与 Phase 1 性能验收（Phase 1 Complete）
- **目标**：补齐全部监控、诊断与设置页面，完成高负载性能压测与三端实机冒烟，交付完整可用的 Phase 1 客户端。
- **核心交付物**：
  - `ConnectionsView`（`gpui-component 0.13` 虚拟化多列排序 `DataTable` + 详情抽屉 + 单条/批量关闭，≤2Hz 推送）。
  - `RulesView`（10 万级规则 120ms 后台防抖检索 + Rule Providers 刷新）。
  - `LogsView`（5,000 条环形缓冲 + 级别过滤 + 脱敏复制，≤4Hz 推送）。
  - `ProfilesView`（Phase 1 多端点管理器 + 只读 Runtime Config 检视）与 `SettingsView`（ZMark 一层容器设置页：外观/缩放/8 调色板/自定义主题/语言/端点/测速/托盘/Dock/关于）。
- **依赖前提**：Stage 2 完成。
- **出口门禁**：1,000 活跃连接 + 20,000 规则 + 100 日志/秒合成压测下帧时间 `p95 < 16.7ms`、5 分钟 RSS 增量 `< 15 MB`、关窗托盘空闲 RSS `< 60 MB`、关窗停网速时活跃 WS 为 `0`；macOS / Windows 11 / Linux 三端冒烟清单通过。

#### Stage 4：独立存储、Clash Verge 导入器、覆写管道与 JS 沙箱（Phase 2 Config Engine）
- **目标**：建立不依赖 Clash Verge 的配置管理、迁移与 `Script.js` 覆写能力。
- **核心交付物**：
  - OS 标准独立数据目录、`0600`/owner-ACL 安全写入与日志密钥脱敏。
  - `ClashVergeImporter`（自动定位 + 便携版目录选择，只读迁移订阅/本地配置/Merge/Script/链式规则/GeoDB 与跳过项报告）。
  - `rclash_script_runner`（`boa_engine 0.22` + `boa_runtime 0.22` + `256 MiB` 计数分配器 + 5s 超时强杀）与 6 阶段 `OverridePipeline`（YAML `apply_merge()`、`mihomo -t` 校验、`last_good` 回滚）。
  - Profiles 页升级为完整托管态：`Subscription-Userinfo` 进度条、`tree-sitter` YAML/JS 编辑器、后台限流 `Diff` 预览、捕获 `console` 面板、外部编辑器跳转。
- **依赖前提**：Stage 3 完成。
- **出口门禁**：版本库内 400+ 行合成 `Script.js` 黄金测试、`256 MiB` 内存炸弹与 5s 死循环负向测试、校验失败回滚测试、以及 Clash Verge 零写入导入黄金测试在三端 CI 全绿。

#### Stage 5：托管 Mihomo 内核、GeoDB 供给与崩溃安全系统代理（Phase 2 Standalone Core）
- **目标**：脱离外部 Mihomo，实现独立拉起、订阅更新与安全系统代理接管。
- **核心交付物**：
  - `CoreSupervisor`：内置官方稳定版 `mihomo` Sidecar、启动前端口/TUN 冲突检测弹窗、设置页内核更新/切 Alpha/自定义内核路径。
  - GeoDB 生命周期（基线随包初始化 + 设置页一键更新）与订阅抓取器（UA/代理模式/自动回退）。
  - 崩溃安全 `PlatformAdapter` 系统代理：`sysproxy_backup.json` + `sysproxy_dirty.lock` 多网卡快照与重启恢复 + Linux 平铺 WM 环境变量复制回退。
- **依赖前提**：Stage 4 完成。
- **出口门禁**：在无 Clash Verge 运行的纯净三端环境下独立启动并代理流量；模拟 `SIGKILL` 后重启确认系统代理自动恢复原状。

#### Stage 6：`rclash_service` 提权服务、双轨 TUN 与三端独立发行打包（Phase 2 TUN & Release）
- **目标**：补齐三端无密码 TUN 能力与完整安装包交付，达成 Rclash v1.0 正式发布标准。
- **核心交付物**：
  - `rclash_service`：三端服务安装/卸载（LaunchDaemon / Windows Service / systemd）、root/SYSTEM 属主内核与 `-d` 目录隔离、`fexecve`/ACL+SHA-256、全路径 YAML 清洗、长连接 IPC 鉴权与 EOF 实时停核 + OS 精确代理恢复。
  - 非服务 TUN 降级路径（macOS/Windows 单次授权、Linux `setcap 'cap_net_admin,cap_net_bind_service,cap_net_raw=+ep'` + `pkexec`）。
  - 三端发行打包脚本与产物（macOS `.app`/DMG、Windows 安装包、Linux 包，内置 `mihomo`、`rclash_script_runner` 与基线 GeoDB）。
- **依赖前提**：Stage 5 完成。
- **出口门禁**：`rclash_service` 全套安全越权/TOCTOU/路径穿越/IPC EOF 自动化测试通过；三端独立安装包实机验证 System Proxy 与 TUN 双轨切换全链路可用。

## Testing Decisions

采用高层次行为验证接缝（Verification Seams），测试外部契约而非脆弱内部实现，并直接复用 ZMark 的 `test-support` dev-dependency 方案：

1. **Domain & Theme Seam（`rclash_core`）**：无头单测验证状态机、`BackendCapabilities` 矩阵、`schema_version = 1` 序列化与迁移、EN/ZH-CN 键全覆盖、8 套明暗主题 WCAG ≥ 4.5:1 对比度。
2. **Transport & Stream Seam（`rclash_backend`）**：使用进程内 Mock Mihomo 服务器（同时提供 HTTP/TLS + WS、Unix Socket、Windows Named Pipe 含人为 `ERROR_PIPE_BUSY` 注入）验证请求 framing、百分号编码、`401` 自动发现分类与流控节流。
3. **GPUI UI Integration Seam（`rclash_app`）**：使用 ZMark 同款 `gpui-pre` + `gpui-component` `test-support` 特性，注入 Fake `CoreBackend` 在 `gpui::TestAppContext` 中验证三模式 UI 门控、Proxies 响应断点、表排序与快捷键路由。
4. **Override & Sandbox Seam（`rclash_backend` + `rclash_script_runner`）**：真实拉起编译后的 `rclash_script_runner` 子进程，对版本库受控的 400+ 行合成 `Script.js`、`<<` 锚点 YAML、死循环（≤5s 强杀）、内存炸弹（≤256 MiB 拦截）及 `mihomo -t` 失败回滚进行端到端验证。
5. **Privilege Boundary & Importer Seam（`rclash_service` + `ClashVergeImporter`）**：验证服务对非 root 内核路径、`..`/符号链接/`tls`/`listeners`/`geox-url` 越界路径、无密钥非回环控制器的拒绝行为，以及 IPC 断开即时停核；使用只读黄金目录测试 Clash Verge 导入器零写入保证。

## Out of Scope

以下能力明确排除在 Rclash v1.0 之外（留待 v1.x 按需扩展）：
- WebDAV 配置云同步。
- 流媒体解锁（Streaming Unlock）批量检测页面。
- 独立 Test 测速卡片页面（测速能力内聚于 Proxies 与 Settings）。
- 全局操作系统级快捷键（Global OS Hotkeys）。
- 直接读写 Clash Verge Rev 的运行目录或 `verge.yaml` / `profiles.yaml`。
- 在 Linux 上引入 GTK3 / `libappindicator3` 运行时依赖。
- 在 `Cargo.toml` 中通过本地路径直接依赖 ZMark 仓库。

## Further Notes & Risks

- **GPUI 上游演化风险**：`gpui-pre` 与 `gpui-component` 迭代迅速；通过与 ZMark `4a62b35` 同步精确 `=` 锁定版本并由 CI `cargo tree -d` 守护可完全隔离意外破坏。
- **Linux 桌面碎片化风险**：部分极简 Wayland 合成器缺少 `StatusNotifierWatcher`；`ksni` 启动探测失败时自动降级为关窗退出并给出明确设置提示，平铺 WM 下系统代理提供一键环境变量复制回退。
- **真实生产脚本边缘语法风险**：部分用户 `Script.js` 可能依赖少数非标准 JS 写法；通过 `ScriptEngine` trait 抽象与捕获 `console` 报错回滚 `last_good`，既保证安全可用也为极端兼容场景保留替换通道。
- **系统代理与运行态安全回滚**：所有配置替换均经 `mihomo -t` 校验并原子落盘，所有系统代理变更均先持久化多网卡备份快照并由 `rclash_service` IPC EOF 与重启脏标记双保险兜底。
