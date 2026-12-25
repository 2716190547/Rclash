# Rclash 架构与分阶段实施计划（Revision 3）

> 本文记录 GPUI 桌面版的设计基线。当前六端代码归属和验收范围见 [统一客户端规格](../specs/rust-rune.md) 和 [迁移任务表](../specs/rust-rune-tasks.md)。从 beta.5 起桌面打包已切换到 Rune。下文的 `rclash_app` crate 只在旧版源码中保留。

> 本文档为 Rclash 的权威工程规划，已通过独立审查代理三轮对抗式复审（结论：`NO_UNRESOLVED_OBJECTIONS`）。正式技术规格与六阶段任务拆解见 [rclash-v1.md](../specs/rclash-v1.md)（对齐 ZMark 提交 `4a62b35` 的依赖基线），领域术语统一遵循 [GLOSSARY.md](../../GLOSSARY.md)，UI 视觉与控件规范见 [design-system.md](../design/design-system.md)。

---

## 1. 产品定位与核心决策总览

| 决策项 | 最终结论 | 关联 ADR |
|---|---|---|
| **产品形态** | 分阶段双后端：Phase 1 连接外部/本机 Mihomo 跑通全套前端；Phase 2 内置完整后端成为独立客户端 | [ADR-0001](../adr/0001-two-phase-dual-backend-architecture.md) |
| **目标平台** | macOS + Windows + Linux 三端同步交付 | [ADR-0006](../adr/0006-destroy-on-close-window-lifecycle-and-cross-platform-tray.md) |
| **语言国际化** | 首版内置 EN / ZH-CN 静态双语，默认跟随系统语言 | — |
| **v1.0 功能范围** | Home / Proxies / Profiles（YAML Merge + JS Script）/ Connections / Rules / Logs / Settings + 三端托盘；暂缓 WebDAV / Unlock / 独立 Test 页 / 全局热键 | [ADR-0001](../adr/0001-two-phase-dual-backend-architecture.md) |
| **UI 技术栈** | `gpui-pre = 0.3.16` + `gpui-component = 0.13.0` + `TokioBridge`（独立仓库，不依赖 ZMark 路径） | [ADR-0002](../adr/0002-gpui-0-3-16-and-gpui-component-0-13-stack.md) |
| **传输与自动发现** | HTTP/HTTPS + WS / Unix Socket / Named Pipe 统一传输；自动探测本机端口与 Socket/Pipe（识别 `401` 需密钥）；多端点切换 | [ADR-0003](../adr/0003-unified-transport-layer-over-http-uds-and-named-pipe.md) |
| **数据目录与兼容** | 独立 OS 标准目录（`schema_version = 1` TOML 元数据）+ 只读一键导入 Clash Verge Rev 配置 | [ADR-0004](../adr/0004-independent-data-dir-and-clash-verge-importer.md) |
| **TUN 提权与脚本沙箱** | 双轨制（普通用户态系统代理 + 按需安装 `rclash_service` + 降级授权）；独立无 GUI 沙箱进程 `rclash_script_runner`（`boa_engine 0.22` + `256 MiB` 计数分配器硬限） | [ADR-0005](../adr/0005-dual-track-tun-privilege-and-sandboxed-script-engine.md) |
| **窗口与托盘** | `QuitMode::Explicit` 关窗销毁、托盘重建；ZMark 对齐的三端窗口装饰；macOS 主线程 / Win STA+`HWND_MESSAGE` / Linux `ksni` 托盘 | [ADR-0006](../adr/0006-destroy-on-close-window-lifecycle-and-cross-platform-tray.md) |
| **设计规范** | 继承 ZMark 一层容器与暖纸 `#FAF9F6`（默认浅色）+ 8 套调色板 + 自定义主题，升级等宽数字与 WCAG ≥ 4.5:1 网络状态色阶 | [design-system.md](../design/design-system.md) |

---

## 2. 5-Crate Workspace 架构与依赖矩阵

```
rclash/
├── crates/
│   ├── rclash_core            # 纯 Rust：领域模型、Preferences/ProfileIndex、i18n、主题/WCAG、环形缓冲、CoreBackend trait、Service IPC 协议
│   ├── rclash_backend         # Tokio：MihomoTransport、自动发现、流控节流、Phase 2 CoreSupervisor/OverridePipeline/Importer/GeoDB/Sysproxy
│   ├── rclash_app             # GPUI 前端：TokioBridge、ShellView、7大页面、Cmd/Ctrl+K、三端窗口装饰与托盘
│   ├── rclash_script_runner   # [Phase 2] 无 GUI 独立沙箱可执行文件：boa_engine 0.22 + boa_runtime 0.22 + 256 MiB 计数全局分配器
│   └── rclash_service         # [Phase 2] 跨平台提权守护进程：LaunchDaemon / Windows Service / systemd，安全运行 TUN 内核
```

### 2.1 核心依赖锁定矩阵

| Crate | 版本与关键 Features | 用途 |
|---|---|---|
| `gpui` (`gpui-pre`) | `=0.3.16`, `default-features = false`, `["font-kit", "wayland", "x11", "windows-manifest"]` | 核心 GPU UI 引擎 |
| `gpui_platform` (`gpui-pre-platform`) | `=0.3.16`, `default-features = false`, `["font-kit", "wayland", "x11", "runtime_shaders"]` | 平台窗口与事件循环 |
| `gpui-component` | `=0.13.0`, `default-features = false`, `["gpui-pre", "tree-sitter-yaml", "tree-sitter-javascript", "tree-sitter-diff"]` | 控件、`DataTable`、`chart`、`Diff`、`command` |
| `gpui-base` / `gpui-kit-assets` | `=0.13.0`, `default-features = false`, `["gpui-pre"]` | 基础样式与图标资源 |
| `tray-icon` | `=0.28.0`（Linux：`default-features = false, features = ["ksni"]`） | 三端原生系统托盘 |
| `muda` | `=0.22.2`（Linux：`features = ["snapshot"]`） | 托盘上下文菜单 |
| `hyper` / `tokio-tungstenite` / `tokio-rustls` | `1.13` / `0.30` / `rustls` + `webpki-roots` | HTTP/HTTPS + WS + UDS + Named Pipe 统一传输 |
| `serde_yaml_ng` / `sysproxy` | `0.10` / `0.3` | YAML 解析与合并 / 系统代理 |
| `boa_engine` / `boa_runtime` | `0.22` / `0.22` | 纯 Rust JS 覆写引擎与 Console 绑定 |

---

## 3. `BackendCapabilities` 与三模式 UI/托盘契约

为消除 Phase 1 外部内核与 Phase 2 托管内核之间的能力冲突，`CoreBackend` 必须暴露精确能力矩阵：

```rust
pub struct BackendCapabilities {
    pub is_managed: bool,                 // 仅 Phase 2 ManagedCoreBackend 为 true
    pub is_remote: bool,                  // 非回环 HTTP/HTTPS 端点为 true
    pub can_manage_profiles: bool,        // == is_managed
    pub can_control_sysproxy: bool,       // == is_managed
    pub can_control_tun: bool,            // == is_managed
    pub allow_runtime_config_patch: bool, // 自动探测的本地 Verge 端点默认 false；手动 HTTP/远程及托管模式为 true
}
```

| 界面 / 托盘位置 | Phase 1：本地外部（如 Verge Socket） | Phase 1：远程外部（软路由 / NAS） | Phase 2：托管内核（Managed Core） |
|---|---|---|---|
| **Home：Routing Mode** | 启用（`PATCH /configs`） | 启用（`PATCH /configs`） | 启用（`PATCH /configs`） |
| **Home：System Proxy** | 隐藏或只读徽标「由外部接管」（绝不改 OS 代理） | 隐藏 | 启用开关 + 网卡状态 |
| **Home：TUN** | 只读状态徽标（默认不发送 `PATCH` 以免与 `verge.yaml` 漂移） | 只读徽标（`allow_runtime_config_patch` 时可改） | 启用开关（走 `rclash_service` 或降级授权） |
| **Profiles 页** | Core Endpoints 管理器 + 只读 `Runtime Config` 与 Providers 检视 | 同左 | 完整订阅/覆写/编辑器/Diff/导入器 + 端点切换 |
| **Proxies / Connections / Rules / Logs** | 完整实时功能 | 完整实时功能 | 完整实时功能 |
| **托盘：System Proxy / TUN** | 菜单中不渲染（杜绝无效控件） | 菜单中不渲染 | 可勾选复选菜单项 |

---

## 4. 传输层、Tokio 桥接与流控节流架构

### 4.1 `TokioBridge`（Tokio ↔ GPUI 异步桥接）

- `rclash_app` 启动时初始化全局 `TokioBridge`（2-worker `tokio::runtime::Runtime`），避免在 GPUI 后台执行器上 poll `hyper`/`tokio-tungstenite` 触发 `there is no reactor running` panic。
- 所有后台订阅任务包装为 `AbortOnDropHandle`，在视图或端点销毁时自动取消；通过有界 `async-channel` 向 GPUI 前台 `cx.spawn` 响应式推送更新（零轮询定时器）。

### 4.2 四态流控与内存控制矩阵

| 应用状态 | `/traffic` WS | `/memory` WS | `/connections` | `/logs` WS | UI 刷新节流 |
|---|---|---|---|---|---|
| **主窗口关闭（驻留托盘）** | 仅 macOS 开启菜单栏网速时保留；否则挂起 | 挂起 | 挂起 | 挂起 | 托盘仅拓扑变更 250ms 防抖重建 |
| **Home 活跃** | 1Hz 订阅，优先使用累计值 | 1Hz 订阅 | 立即 `GET /connections`，后台只解析总计与连接数；活跃连接数 ≥ 1,000 或请求失败后间隔 8s，否则 3s | 挂起 | 图表/KPI 1Hz 刷新 |
| **Connections 活跃** | 1Hz（底部摘要） | 挂起 | WS 订阅，Tokio 线程完成解析/过滤/排序 | 挂起 | `<= 2Hz` 合并推送；检索 120ms 防抖 |
| **Logs 活跃** | 1Hz（底部摘要） | 挂起 | 挂起 | 订阅写入 5,000 条环形缓冲 | `<= 4Hz` 批量刷新 |

- **大规则集与大 YAML Diff 防护**：10 万级规则检索在 Tokio 线程防抖过滤返回行索引；超过 `1 MB` 或 `15,000` 行的 YAML Diff 在后台线程计算并截取前 500 个 hunk 预览，附带「在外部编辑器打开」。

---

## 5. Phase 2 托管引擎、安全边界与 Clash Verge 迁移

### 5.1 6 阶段确定性 `OverridePipeline` 与 `rclash_script_runner`

1. 解析基础 Profile YAML（`serde_yaml_ng`）并显式调用 `Value::apply_merge()` 展开 `&anchor` / `<<: *anchor`。
2. 应用全局 YAML Merge（深度合并 + 兼容 Verge `prepend-*` / `append-*` / `delete-*` 列表语法）。
3. 按链顺序应用单配置 YAML Merge。
4. 通过子进程 `rclash_script_runner` 执行全局 JS Script（`main(config, profileName)`）。
5. 通过子进程 `rclash_script_runner` 执行单配置 JS Script。
6. 强制注入 Rclash 托管运行态参数（`mixed-port`、`allow-lan`、`ipv6`、`log-level`、`tun`、控制器 Socket/Pipe），防止脚本意外切断控制通道。
7. 调用 `mihomo -t -d <runtime_dir> -f <candidate.yaml>` 校验通过后原子替换，失败则自动回滚至 `runtime_config.last_good.yaml` 并在 Profiles UI 展示报错与捕获的 `console` 日志。

**`rclash_script_runner` 沙箱设计**：
- 独立无 GUI 链接的轻量二进制，安装自定义计数 `#[global_allocator]` 在 **macOS / Windows / Linux 三端统一硬限 `256 MiB` 堆内存**（解决 macOS 忽略 `RLIMIT_AS` 问题，Windows Job Object / Linux `RLIMIT_AS` 仅作纵深防御）。
- 使用 `boa_engine 0.22` + `boa_runtime 0.22` 暴露捕获版 `Console` 与纯内存辅助（`structuredClone`、`atob`/`btoa`），零文件/网络/环境变量 API；配合 `RuntimeLimits` 与 **5s 超时强杀**。

### 5.2 `rclash_service` 特权边界与 OS 级崩溃恢复

- **二进制与目录隔离**：`rclash_service` 仅执行位于 root/SYSTEM 属主不可写目录内的 `mihomo`（自定义内核需一次性提权安装拷贝），Linux 校验 `uid == 0` 与哈希后通过 `fexecve` 执行，macOS/Windows 校验 root/Admin ACL 与 SHA-256。`mihomo -d` 强制指向 root/SYSTEM 属主的每用户运行时目录（预先拷贝配置与 GeoDB），彻底消除启动后符号链接 TOCTOU 提权。
- **配置全路径清洗**：剥离/覆盖 `external-controller-unix`/`pipe`；拒绝 `proxy-providers`、`rule-providers`、`external-ui`、`tls`、`listeners[*]`、`tunnels`、`geox-url` 中的 `..`、越界绝对路径、符号链接与 `file://`；禁止无密钥的非回环 `external-controller`。
- **长连接 IPC 鉴权与崩溃恢复**：通过 `SO_PEERCRED`（Linux）、`LOCAL_PEERCRED`（macOS）或 Windows Pipe DACL + `ImpersonateNamedPipeClient` SID 校验身份，并维持长连接会话；GUI 异常退出（含 `SIGKILL`）时内核立即触发 IPC EOF：
  - **macOS**：`rclash_service` 从校验过的快照恢复 `networksetup` 全部活跃网卡代理（无服务时由下次启动 `sysproxy_dirty.lock` 恢复）。
  - **Windows**：`rclash_service` 直接写回 `HKEY_USERS\<client-SID>\Software\Microsoft\Windows\CurrentVersion\Internet Settings`（绝不误写 `HKCU`/`.DEFAULT`）。
  - **Linux**：`rclash_service` 立即停掉高权限内核；用户会话级 `gsettings`/KDE 代理在下次启动通过 `sysproxy_dirty.lock` 恢复（平铺 WM 无代理守护时提供 `export HTTP_PROXY=...` 一键复制）。

### 5.3 GeoDB、订阅、冲突检测与 Clash Verge 导入器

- **GeoDB 生命周期**：安装包内置基线 `Country.mmdb`、`geoip.dat`、`geosite.dat`（可选 `ASN.mmdb`），首次启动初始化（或从 Clash Verge 导入），Settings 支持一键更新。
- **Clash Verge Rev 只读导入**：支持自动定位标准目录或手动选择便携版目录；导入 `remote` / `local` / `merge` / `script` / `rules` / `proxies` / `groups`（转换为有序 Merge）、活动配置、核心设置与 GeoDB；对跳过的 WebDAV、全局热键、Verge CSS 生成明确迁移报告；源目录零写入。
- **启动前冲突检测**：托管内核启动前检测 `mixed-port` 与 TUN 网卡冲突，发现 Clash Verge 运行中时弹出可操作解决引导。

---

## 6. 分阶段实施路线图

> 各阶段的详细交付物、依赖前提与出口门禁见 [rclash-v1.md](../specs/rclash-v1.md#3-任务拆解6-个可独立交付阶段)（Stage 1–3 对应 Phase 1，Stage 4–6 对应 Phase 2）。

### Phase 1：外部内核控制器 + 完整 GPUI 前端（Stage 1–3）
- **M1.1 底座与传输**：初始化 Workspace（`rclash_core` / `rclash_backend` / `rclash_app`），实现 `MihomoTransport`（HTTP/HTTPS+WS / UDS / Named Pipe）、`401` 感知自动发现、`TokioBridge` 与完整单元测试。
- **M1.2 壳层、设计系统与托盘**：落地 [design-system.md](../design/design-system.md) 令牌、8 套调色板 + WCAG 校验、EN/ZH-CN i18n、三端窗口装饰、`QuitMode::Explicit` 关窗销毁/重建与三端托盘（含 Linux `ksni` 与 Windows STA `HWND_MESSAGE`）。
- **M1.3 核心高频页**：实现 Home（受 `BackendCapabilities` 门控）、Proxies（响应式双栏 + 网格/列表 + 组测速）与 `Cmd/Ctrl+K` 全局命令面板。
- **M1.4 监控与设置页**：实现 Connections（虚拟化 `DataTable` + 详情抽屉）、Rules（10 万级后台防抖过滤）、Logs（5,000 条环形缓冲）、Profiles（Phase 1 端点管理与只读检视）与 Settings。
- **M1.5 压测与三端联调**：完成千连接/两万规则性能压测与 macOS / Windows 11 / Linux（Wayland CSD + X11 SSD）实机冒烟。

### Phase 2：独立完整客户端（Stage 4–6）
- **M2.1 独立存储与导入器**：实现 `schema_version = 1` TOML 配置存储、`0600`/ACL 权限、密钥脱敏与 `ClashVergeImporter`。
- **M2.2 覆写引擎与沙箱**：实现 6 阶段 `OverridePipeline`、`rclash_script_runner`（`256 MiB` 硬限 + `5s` 强杀）、Profiles 语法高亮编辑器与异步分块 `Diff` 预览。
- **M2.3 托管内核与安全系统代理**：实现 `CoreSupervisor`、port/TUN 冲突检测、GeoDB 供给、`Subscription-Userinfo` 抓取与崩溃安全多网卡 `sysproxy` 恢复。
- **M2.4 特权服务与双轨 TUN**：实现 `rclash_service` 三端安装/卸载、IPC 鉴权、YAML 全路径清洗、EOF 恢复与 Linux `setcap`/`pkexec` 降级。
- **M2.5 三端打包与独立验收**：三端独立安装包（含 `mihomo` Sidecar、`rclash_script_runner`、基线 GeoDB）与无 Clash Verge 环境全链路验收。

---

## 7. 可量化验收标准

### Phase 1 验收门禁
1. **三端编译与依赖纯净度**：macOS / Windows / Linux CI 通过 `cargo check --workspace`，且 `cargo tree -d` 确认无重复 `gpui` / `gpui-pre` 版本。
2. **无头测试套件（`cargo test --workspace`）**：覆盖 HTTP+TLS / UDS（macOS/Linux）/ Named Pipe 含 `ERROR_PIPE_BUSY` 重试（Windows）、CJK/Emoji/`/` URL 编码、`401` 端点探测、`BackendCapabilities` 三模式、8 套明暗主题 WCAG ≥ 4.5:1 对比度、EN/ZH-CN 键完整对齐、`schema_version = 1` 序列化与迁移。
3. **性能与内存基准**：在合成 Mock Mihomo 压测（1,000 活跃连接 + 20,000 规则 + 100 日志/秒）下：UI 帧时间 `p95 < 16.7ms`；5 分钟压测 RSS 增量 `< 15 MB`；关窗驻留托盘空闲 RSS `< 60 MB`；关窗且关闭 macOS 菜单栏网速时活跃 WebSocket 连接数为 `0`。
4. **三端实机冒烟清单**：macOS（Apple Silicon）、Windows 11、Linux（GNOME Wayland CSD + KDE/X11 SSD）验证零配置连入本机内核、无双标题栏、关窗销毁/托盘重建、托盘切节点，以及 Linux 无 `StatusNotifierWatcher` 时的优雅降级。

### Phase 2 验收门禁
1. **无头安全与沙箱测试**：
   - 版本库内 400+ 行合成 Clash Verge 风格 `Script.js` 测试（含 YAML `&anchor`/`<<` 展开、`console.log` 捕获、`mihomo -t` 校验、异常回滚 `last_good`）。
   - 恶意脚本负向测试：死循环 `<= 5s` 被强杀；内存炸弹（`"a".repeat(1e9)`）在三端均于 `<= 256 MiB` 被计数分配器拦截，宿主 UI 零受影响。
   - `rclash_service` 安全测试：拒绝用户可写内核路径、`..` 路径穿越、符号链接逃逸、`tls`/`listeners`/`geox-url` 越界路径、注入 `external-controller-unix`/`pipe`、无密钥非回环控制器、跨用户 IPC 越权；验证 IPC 断开（模拟 `SIGKILL`）立即停核并执行 `-d` 属主校验。
   - Clash Verge 导入器黄金用例：验证源目录零写入与跳过项报告。
2. **三端独立运行冒烟**：无 Clash Verge 运行环境下独立启动、端口冲突提示、System Proxy `SIGKILL` 后崩溃恢复、以及 `rclash_service` 与降级路径 TUN 开启验证。

---

## 8. 独立规划审查记录（Independent Review Record）

- **最终审查版本**：Revision 3 (R3)
- **审查结论**：**`NO_UNRESOLVED_OBJECTIONS`**（无未决实质性异议，无未决假设或问题）
- **审查演进摘要**：
  - **R1 → R2**：补齐 `BackendCapabilities` 三模式契约；将关窗隐藏改为 `QuitMode::Explicit` 销毁重建并锁定 Linux `ksni` 无 GTK 托盘；补充 `TokioBridge`、UDS/Pipe/TLS/401 发现细节、四态流控矩阵、GeoDB、崩溃恢复与 Linux `WindowDecorations::Server` 防双标题栏；量化全部验收阈值。
  - **R2 → R3**：引入独立无 GUI 沙箱进程 `rclash_script_runner`（`256 MiB` 自定义计数分配器硬限解决 macOS 忽略 `RLIMIT_AS`）；将 `rclash_service` 崩溃感知改为长连接 IPC EOF 并修正 Windows `HKEY_USERS\<client-SID>` / Linux 会话级恢复边界；将 `-d` 运行时目录迁入 root/SYSTEM 属主目录并扩大 YAML 全路径键清洗；明确 Windows STA 托盘线程 `HWND_MESSAGE` + `PostMessageW(WM_APP + 1)` 派发机制。
