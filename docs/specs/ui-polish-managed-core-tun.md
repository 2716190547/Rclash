# Spec: UI 去碎化精炼、Managed Core 内置与 System Proxy / TUN 双轨落地

> 领域术语统一遵循 [GLOSSARY.md](../../GLOSSARY.md)，视觉与控件令牌遵循 [design-system.md](../design/design-system.md)，前置基线见 [rclash-v1.md](./rclash-v1.md) 与 [ADR-0005](../adr/0005-dual-track-tun-privilege-and-sandboxed-script-engine.md)。

> 本文记录旧版方案。[旧内核下载脚本](https://github.com/2716190547/Rclash/blob/v0.2.8-beta.8/scripts/fetch-core-assets.sh)已归档，当前 Concord 打包与 GeoDB 配置见[发布流程](../release-updates.md)。

## Problem Statement

当前 Rclash 已完成 Phase 1 外部端点控制闭环与 Phase 2 后端模块骨架，但在实际桌面使用（结合最新实机截图反馈）与独立客户端演进上存在三类明确痛点：

1. **视觉碎片化与侧栏交互瑕疵**：
   - 左侧栏顶部品牌标志（`18px`）与导航图标（`15px`）偏小，视觉分量不足；
   - 侧栏导航项的选中高亮（`SlideThumb`）与 `hover` 态热区不对齐：因 `SlideThumb` 绝对定位在带 `px(8px)` 内边距的同一 `.relative()` 容器内，选中胶囊撑满侧栏全宽而 `hover` 胶囊内缩 `8px`；
   - 单屏圆点与中点过密（单页同时出现 7 处圆点 + 5 处 `·` 中点 + 多处悬挂 `—` 占位符），包括流量图例双圆点、服务探测双圆点、图表右下角双层光晕点、状态栏双圆点等，整体观感细碎；
   - 断开外部端点或停止核心后未清空旧运行态快照，导致界面同时出现「未运行 / 未连接」与残留的 `v1.19.34`、`TUN 已开启`、历史曲线、`活跃连接 52` 与 `G 181ms`。
2. **Managed Core 尚未完成端到端内置闭环**：
   - `packaging/build-macos.sh` 仅在外部手动传入 `RCLASH_SIDECAR_MIHOMO` / `RCLASH_GEODB_DIR` 时才打包内核与 GeoDB，默认安装包缺少 `mihomo` 二进制与基线 GeoDB；
   - 应用启动始终走外部端点发现，未按 `managed_mode_enabled` 自动拉起 `Managed Core`；缺少设置页内内核下载/更新能力；校验环节仍使用 `YamlSyntaxValidator` 而非真实 `mihomo -t`；切换 `Profile` 或更新 `Override` 后未自动热重载；退出应用时未优雅停止托管进程与恢复代理。
3. **System Proxy 与 TUN 模式未真正打通生产链路**：
   - `toggle_system_proxy` 在 GPUI 主线程同步执行多轮 `networksetup` 命令导致 UI 卡顿，缺乏单网卡容错、端口变更热同步与 `sysproxy_bypass` 设置界面；
   - `toggle_tun` 仅向非提权进程发送注定失败的 `PATCH /configs`，`rclash_app` 从未调用 `ServiceIpcClient::start_core` 切换至 `rclash_service` 提权会话；macOS 服务安装命令未将 `rclash_service` 与 `mihomo` 部署到 `root:wheel` 受信任目录；`rclash_service` 的 `ReloadConfig` 仅落盘未通知内核热重载；开启 `TUN` 时 `OverridePipeline` 未补全缺失的 `tun` 路由与 `dns` 基线参数。

## Solution

将后续交付划分为 **三个可独立验证与发版的递进步骤（Step 1 → Step 2 → Step 3）**，先收口当前界面质感与状态一致性，再落稳独立 `Managed Core`，最后打通崩溃安全 `System Proxy` 与双轨制 `TUN` 流量接管（`Traffic Takeover`）：

- **步骤一（Step 1）：界面去碎化精炼与侧栏交互修复** — 放大侧栏品牌标志与导航图标、彻底对齐选中态与 `hover` 范围、消除全屏多余圆点与中点/空占位符、修复断开连接时的运行态残留。
- **步骤二（Step 2）：Managed Core 内置供给与完整生命周期** — 随包内置官方 `mihomo` 与基线 GeoDB、补齐设置页内核下载/渠道管理、打通自启动、`mihomo -t` 校验、配置热重载、崩溃捕获与退出清理。
- **步骤三（Step 3）：System Proxy 生产级打磨与双轨制 TUN 落地** — 异步非阻塞多网卡 `System Proxy` 及其绕过列表配置；修复 `rclash_service` 提权安装与安全热重载；实现「普通托管进程 ↔ `rclash_service` 提权会话」无感切换与 `TUN` 基线参数自动补全。

## User Stories

### 步骤一：界面去碎化、侧栏反馈修复与状态一致性
1. As a 日常用户，I want 侧栏顶部的 Rclash 标志和各页面导航图标尺寸更大、比例更协调，so that 侧栏在展开态与折叠态都具备清晰的视觉锚点。
2. As a 桌面用户，I want 侧栏导航项的选中高亮胶囊与鼠标悬停（`hover`）高亮区域在左右边界、高度和圆角上完全重合，so that 浏览导航时不会出现错位与割裂感。
3. As a 仪表盘用户，I want Home 页减少分散的装饰性圆点、中点（`·`）和空占位破折号（`—`），改用清晰的图标/短线图例、语义色彩排版与结构化间距，so that 一屏信息更整洁、聚焦而不细碎。
4. As a 连接切换用户，I want 在断开外部 `Core Endpoint` 或停止 `Managed Core` 后，界面立即清空旧的版本号、流量曲线、活跃连接数、探测延迟与 `TUN` 只读徽标，且不重复显示两行「未运行」，so that 界面状态与真实运行态严格一致。

### 步骤二：Managed Core 内置供给与托管生命周期
5. As a 独立客户端用户，I want 安装后的 `Rclash.app` 开箱即内置经过 SHA-256 校验的官方 `mihomo` 二进制与基线 GeoDB，so that 无需预先安装 Clash Verge 或手动配置内核路径即可直接启动代理。
6. As a 进阶用户，I want 在设置页查看当前解析到的内核来源（内置 / 已下载 / 自定义）与版本，并一键下载或更新 `Stable` / `Alpha` 渠道内核，so that 随时安全升级内核而不必手动找包。
7. As a `Managed Core` 用户，I want 应用在开启托管模式后下次启动自动拉起本地 `Managed Core`，在切换 `Profile`、保存 `Override` 或刷新 `Subscription` 后自动通过 `mihomo -t` 校验并热重载（校验失败则回滚至 `last_good`），so that 日常换配置零中断、零宕机风险。
8. As a 排障与挂机用户，I want 当 `Managed Core` 启动失败或运行期意外退出时看到包含核心 stderr 摘要的明确错误，并在应用正常退出（`Cmd+Q` / 托盘退出）时自动停核，so that 不会残留孤儿进程或黑盒报错。

### 步骤三：System Proxy 完善与双轨制 TUN 流量接管
9. As a 日常用户，I want 在 Home 页或托盘一键切换 `System Proxy` 时界面顺滑无卡顿，即使本机存在虚拟/未连接网卡也不影响主网卡代理生效，且可在设置页编辑绕过列表（`sysproxy_bypass`），so that 代理开关响应迅速且可控。
10. As a 端口调整用户，I want 在 `System Proxy` 已开启时修改 `mixed-port` 会自动同步更新操作系统代理端口，并在退出 Rclash 或遭遇 `SIGKILL` 崩溃后自动恢复原有网络代理设置，so that 绝不会因代理残留导致断网。
11. As a `TUN` 用户，I want 在设置页或开启 `TUN` 引导中一键完成 `rclash_service` 安装（自动部署受信任的 `root` 属主服务与 `mihomo` 二进制），且弹窗授权期间主窗口保持响应不卡死，so that 后续开启/关闭 `TUN` 均免密无感。
12. As a `TUN` 与 `System Proxy` 双开用户，I want 开启 `TUN` 时 Rclash 自动补齐缺失的 `tun` 路由与 `dns` 基线配置、平滑从非提权 `Managed Core` 切换至 `rclash_service` 提权会话；关闭 `TUN` 时自动切回非提权普通托管进程，且独立保留 `System Proxy` 状态，so that 既满足系统级透明代理又严守最小权限原则。

## Implementation Decisions

### 步骤一：界面精炼、侧栏修复与视觉去碎化

- **Token 与设计规范同步**（`crates/rclash_app/src/tokens.rs`、`docs/design/design-system.md`）：
  - 新增并统一引用侧栏尺寸令牌：`SIDEBAR_BRAND_ICON = 22.0`（原硬编码 `18.0`）、`SIDEBAR_BRAND_TEXT = 15.5`（原 `14.5`）、`SIDEBAR_NAV_ICON = 17.5`（原硬编码 `15.0`）、`SIDEBAR_TOGGLE_ICON = 16.5`、`NAV_ITEM_H = 36.0`（原 `34.0`）。
  - 在 `design-system.md` 中新增「**克制点状符号**」约束：彩色状态圆点仅用于真正承载实时连接健康度的锚点，单屏不超过 1–2 处；禁止使用圆点做图例或重复装饰已着色的延迟数值，减少 `·` 中点串接，改用结构化间距或 `1px × 10px` `hairline()` 竖向分隔线。
- **侧栏选中与 `hover` 坐标盒统一**（`crates/rclash_app/src/views/shell.rs`）：
  - 将导航列表拆分为两层：外层容器负责 `.px(ui_rem(8.0))`，内层无内边距的 `.relative().flex().flex_col().gap(ui_rem(4.0))` 同时容纳 `SlideThumb`（`SlotLayout::Column { height: tk::NAV_ITEM_H }`、`.gap(4.0)`、`.inset(0.0)`）与 7 个导航项 `div()`。
  - 确保 `SlideThumb` 与导航项共享完全相同的宽度与垂直坐标起点，在折叠/展开弹簧动画与任意 `ui_zoom` 下选中框与 `hover` 框零像素偏差；并核查 `proxies.rs` 左侧策略组 `SlideThumb` 遵循同等结构。
- **Home 仪表盘与全局去碎化**（`crates/rclash_app/src/views/home.rs`、`traffic_chart.rs`、`shell.rs`、`proxies.rs`、`rules.rs`、`profiles.rs`、`settings.rs`）：
  - **流量图例（`traffic_metric_block`）**：移除 `7px` 圆点，改为同色方向图标（`icons/arrow-down.svg` / `icons/arrow-up.svg`）或与线宽呼应的 `12px × 2px` 圆角短线标；峰值与累计之间以 `gap(ui_rem(10.0))` 替代 `·`。
  - **服务探测条（`home-summary-probes`）**：移除 `5.5px` 彩色圆点；正常态直接展示等宽标签 + `delay_color` 延迟值（如 `G 181ms`），探测中显示淡色 `G …`，失败态保留柔和珊瑚红胶囊（去除胶囊内小圆点）；左侧「活跃连接」与「内存」之间用 `1px × 10px` 竖向 `hairline()` 替代 `·`。
  - **流量图末端光点（`traffic_chart.rs`）**：仅当存在非零实时流量（`last_sample.down_bps > 0` 或 `up_bps > 0`）时绘制简洁单层末端点（去掉 `12px` 外光晕圈），空闲/停止时曲线末端保持干净。
  - **区块 A 状态与占位符收口**：
    - 去除区块 A 状态行的冗余圆点（侧栏底部保留唯一常驻健康圆点，区块 A 顶部以简洁文字/胶囊呈现运行态与运行时长，时长为空时不渲染 `—`）；
    - 未连接时 Hero 区仅渲染单次清晰状态（如「未连接」+ 简洁引导说明），不再上下两行同时出现「未运行」与悬挂 `—`；
    - 右侧摘要卡仅在字段有效时展示传输方式与核心版本，禁止渲染 `— · v1.19.34`；外部接管只读胶囊改为简洁文案（如「外部接管 · TUN」或双独立轻量标签）。
- **断开/停核状态重置**（`crates/rclash_app/src/state.rs`）：
  - 新增统一内部方法 `AppStore::reset_runtime_telemetry(&mut self)`，在 `stop_managed_core` 与 `disconnect_external_endpoint` 中调用，统一清空：`version`、`core_config`、`traffic_history`、`latest_traffic`、`latest_memory`、`peak_up_bps`、`peak_down_bps`、`connected_since`、`exit_ip`、`connection_summary`、`connections_tracker`、`connections_rows`、`connections_active_count`、`connections_closed_count`、`proxies`、`proxy_providers`、`rules`、`filtered_rule_indices`、`rule_providers`、`service_probes`（重置为 `Idle`）。

### 步骤二：Managed Core 内置供给与完整生命周期

- **打包与资产供给脚本**（`scripts/fetch-core-assets.sh`、`packaging/build-macos.sh`）：
  - 新增可复用的构建资产拉取脚本 `scripts/fetch-core-assets.sh`，按目标架构（macOS `darwin-arm64` / `darwin-amd64`）从 MetaCubeX 官方 Release 拉取指定版本 `mihomo` 与基线 GeoDB（`Country.mmdb`、`geoip.dat`、`geosite.dat`），校验 SHA-256 并缓存至本地 `.cache/core-assets/`（不提交进 Git）。
  - 升级 `packaging/build-macos.sh`：优先使用显式环境变量 `RCLASH_SIDECAR_MIHOMO` / `RCLASH_GEODB_DIR`，若未设置则自动探测 `.cache/core-assets/` 或按需调用拉取脚本（提供 `--skip-core-fetch` 选项供离线构建），确保 `Rclash.app/Contents/Resources/sidecar/mihomo` 与 `Resources/geodb/*` 随包签名打包。
- **内核解析、下载与渠道管理**（`crates/rclash_backend/src/core_supervisor.rs`、`crates/rclash_app/src/state.rs`、`views/settings.rs`）：
  - 扩展 `resolve_core_binary` 返回结构化 `ResolvedCoreBinary { path: PathBuf, source: CoreBinarySource }`（区分 `EnvOverride` / `Custom` / `Downloaded(CoreChannel)` / `Bundled`），在设置页清晰展示当前生效内核路径与来源。
  - 新增 `CoreReleaseManager`：异步拉取 `Stable` / `Alpha` 官方版本清单、匹配当前 OS/Arch 压缩包、按 `SubscriptionProxyMode` 下载、校验 SHA-256、解压并通过 `install_core_binary` 原子安装至 `paths.cores_dir()`。
- **托管启动、真实校验、热重载与异常监控**（`crates/rclash_backend/src/core_supervisor.rs`、`override_pipeline.rs`、`crates/rclash_app/src/state.rs`、`main.rs`）：
  - **启动编排（`main.rs`）**：启动顺序改为 `run_startup_crash_recovery` → `refresh_geodb_statuses` → `refresh_service_status` → 若 `preferences.managed_mode_enabled` 且存在可用 `Profile` 则自动执行 `start_managed_core`（含冲突前检），否则执行 `discover_and_connect`。
  - **真实校验与自动热重载**：`start_managed_core` 与 `run_override_pipeline` 在解析到 `mihomo` 二进制时使用 `MihomoCliValidator { mihomo_bin }`（无二进制时回退 `YamlSyntaxValidator`）；托管运行态下激活 `Profile`、保存/启停 `Override` 或刷新活跃 `Subscription` 成功后，自动重跑 `OverridePipeline` 并调用 `ManagedCoreBackend::reload_runtime_config()`，失败自动保留 `last_good` 并上报错误。
  - **stderr 诊断与子进程存活监测**：`CoreSupervisor::spawn_and_wait` 读取子进程 `stderr` 末尾摘要（上限 4 KiB）写入启动失败错误；启动成功后派生轻量退出监测任务，若子进程非预期退出立即通知 `AppStore` 置为 `EndpointHealth::Error` 并停止流订阅。
  - **macOS 冲突检测补齐**：`detect_active_tun_collision()` 在 macOS 下检查已有 Mihomo/Clash 特征 `utun` 路由（避免与未退出的外部客户端抢占 TUN）。
  - **优雅退出钩子（`main.rs`）**：提取 `AppStore::shutdown_for_quit(&mut self, cx)`，在 `QuitApp` action 与托盘 `QuitApp` 事件中先执行清理（关闭 `System Proxy` 恢复网卡快照 → 停止 `Managed Core` 或关闭 `rclash_service` IPC 会话）后再调用 `cx.quit()`。

### 步骤三：System Proxy 生产级打磨与双轨制 TUN 落地

- **System Proxy 异步化、容错与配置完善**（`crates/rclash_backend/src/sysproxy.rs`、`crates/rclash_app/src/state.rs`、`views/settings.rs`）：
  - **后台阻塞池执行**：`toggle_system_proxy` 与端口热更新迁移至 `TokioBridge::spawn_blocking`，在 `AppStore` 新增 `sysproxy_busy: bool` 防并发重入与禁用开关防连点。
  - **macOS 网卡筛选与容错**：`OsSystemProxyDriver::apply_proxy` / `restore_snapshot` 对每个活动网络服务独立尝试，跳过不支持代理或暂离线的虚拟接口并记录跳过原因；只要至少一个有效网络服务成功写入即视为成功，仅当全部失败时返回错误并回滚。
  - **端口热同步与绕过列表 UI**：在 `set_managed_mixed_port` 或冲突切换端口后，若 `sysproxy_enabled == true`，自动重新调用 `set_system_proxy` 更新端口；设置页新增 `sysproxy_bypass` 文本编辑与「恢复默认绕过」按钮。
- **TUN 基线配置自动注入**（`crates/rclash_backend/src/override_pipeline.rs`）：
  - 在 `inject_runtime_params` 中，当 `tun_enable == Some(true)` 时，对缺失键做非破坏性补全（不覆盖用户已有显式配置）：
    - `tun.enable = true`、`tun.stack = "mixed"`、`tun.auto-route = true`、`tun.auto-detect-interface = true`、`tun.dns-hijack = ["any:53"]`；
    - 若根配置缺失 `dns` 或 `dns.enable != true`，补入最小可用 DNS 块（`dns.enable = true`、`dns.enhanced-mode = "fake-ip"`、`dns.nameserver = ["223.5.5.5", "119.29.29.29"]`），确保 macOS/Linux/Windows 开启 TUN 后立即可解析域名。
- **`rclash_service` 安装、安全部署与真正热重载**（`crates/rclash_backend/src/tun_service.rs`、`crates/rclash_service/src/ipc.rs`、`installer.rs`）：
  - **macOS 提权安装脚本修复（`service_install_command`）**：
    - 接受 `(service_bin, mihomo_bin)` 两个源路径（并通过单引号转义防路径空格/注入）；
    - 单次 `osascript ... with administrator privileges` 内原子执行：创建 `root:wheel` `0755` 的 `/Library/Application Support/Rclash/service/bin` 与 `runtime` 目录 → 复制 `rclash_service` 与 `mihomo` 至该目录并 `chown root:wheel && chmod 755` → 写入指向 `/Library/Application Support/Rclash/service/bin/rclash_service` 的 `/Library/LaunchDaemons/io.rclash.service.plist` → 先 `launchctl bootout system /Library/LaunchDaemons/io.rclash.service.plist 2>/dev/null || true` 再 `launchctl bootstrap system /Library/LaunchDaemons/io.rclash.service.plist`。
    - 在 `AppStore::install_rclash_service` / `uninstall_rclash_service` 中改为通过 `TokioBridge::spawn_blocking` 异步执行并维护 `service_busy: bool`，彻底杜绝主线程冻结。
  - **IPC 控制器协商与 `ReloadConfig` 修复（`rclash_service/src/ipc.rs`）**：
    - `ServiceRequest::StartCore` 若未显式指定 `controller_addr`，由服务侧在 `127.0.0.1` 分配空闲端口并生成随机 32 字节十六进制 `secret`，注入至清洗后的 `runtime_config.yaml`，并在 `ServiceResponse::Started` 中新增 `controller_addr: Option<String>` 与 `controller_secret: Option<String>` 回传给 `rclash_app`（保持 `#[serde(default)]` 前向兼容）。
    - `ServiceRequest::ReloadConfig` 写入隔离目录 `runtime_config.yaml` 后，立即通过服务记录的回环控制器地址与 `secret` 发送 `PUT /configs?force=true` 触发运行中的提权 `mihomo` 真正热重载。
- **无感权限轨切换状态机（`ManagedCoreBackend` + `AppStore::toggle_tun`）**：
  - 扩展 `ManagedCoreBackend` 持有内部运行模式枚举 `ManagedRuntimeHandle`：
    ```rust
    pub enum ManagedRuntimeHandle {
        /// 普通用户权限直接托管子进程（TUN 关闭）
        Unprivileged(CoreSupervisor),
        /// 通过 rclash_service 持久 IPC 会话托管提权内核（TUN 开启）
        ServiceElevated {
            ipc: ServiceIpcClient,
            pid: u32,
            isolated_runtime_dir: PathBuf,
        },
    }
    ```
  - 当 `ManagedRuntimeHandle::ServiceElevated` 被 `stop_managed()` 或进程崩溃丢弃时，持久 IPC 连接关闭触发 `rclash_service` 的 EOF 钩子：立即强杀提权 `mihomo` 并按 `sysproxy_backup_json` 恢复 OS 代理。
  - `AppStore::toggle_tun` 严格执行双轨状态机（带 `tun_busy: bool` 防连点）：
    1. **关闭 → 开启**：
       - 探测 `DualTrackTunManager::detect_available_track()`；
       - **Service 轨可达**：重跑 `OverridePipeline`（`tun_enable: Some(true)`）→ 停止当前非提权 `CoreSupervisor` → 通过 `ServiceIpcClient::start_core` 启动提权内核（携带受信任目录 `mihomo` 路径与 SHA-256、清洗前 YAML、GeoDB 路径清单与当前 `sysproxy_backup_json`）→ 用返回的回环控制器 + `secret` 构造 `MihomoClient` 与 `ManagedCoreBackend` → 重新挂载流与刷新状态；失败时自动回滚回非提权 `CoreSupervisor` 并重置 `tun_enabled = false`。
       - **Service 轨不可达（Fallback）**：不向非提权进程发注定失败的 `PATCH`，在界面展示明确引导卡片（提供「一键安装提权服务」主按钮，及 Linux 下的 `setcap` / `nosuid` 提示）。
    2. **开启 → 关闭**：
       - 重跑 `OverridePipeline`（`tun_enable: Some(false)`）→ 调用 `ServiceIpcClient::stop_core` 释放提权内核与 IPC 会话 → 立即以非提权 `CoreSupervisor` 启动本地内核 → 保持 `System Proxy` 状态不变并恢复流订阅。

## Testing Decisions

继续沿用现有高层次行为验证接缝（Verification Seams），不构造脆弱的内部私有测试钩子：

1. **Step 1 — UI Layout & State Reset Seam（`crates/rclash_app`）**：
   - 复用 `crates/rclash_app/src/views/slide_thumb.rs` 单测与 `crates/rclash_app/tests/stage2_ui_seams.rs`、`stage5_and_6_ui_seams.rs`（`gpui::TestAppContext`）：
     - 验证侧栏导航容器在展开/折叠及不同 `ui_zoom` 下，`SlideThumb` 与导航项几何宽度及水平偏移完全一致；
     - 验证 `disconnect_external_endpoint()` 与 `stop_managed_core()` 后所有运行态字段（`version`、`traffic_history`、`connections_active_count`、`proxies`、`service_probes`、`core_config.tun`）均清空归零，不残留旧连接状态；
     - 验证 Home 在断开态、外部连接态、托管连接态下均无渲染 panic 且符合最小圆点约束。
2. **Step 2 — Managed Core Lifecycle & Packaging Seam（`crates/rclash_backend` + `packaging/`）**：
   - 复用 `crates/rclash_backend/tests/stage5_core_geodb_sub_sysproxy.rs`：
     - 验证 `resolve_core_binary` 优先级顺序（`EnvOverride > Custom > Downloaded > Bundled`）；
     - 使用假 `mihomo` 可执行脚本验证 `MihomoCliValidator` 成功/失败回滚 `last_good`、`CoreSupervisor` 启动失败 stderr 透传与进程崩溃检测；
     - 验证 `CoreReleaseManager` 压缩包 SHA-256 校验通过/篡改拒绝测试；
     - 在 macOS 运行 `./packaging/build-macos.sh --dry-run`（及完整打包构建）验证 `Contents/Resources/sidecar/mihomo` 与 `geodb/` 目录结构完整。
3. **Step 3 — System Proxy & Dual-Track TUN Privilege Seam（`crates/rclash_backend` + `crates/rclash_service` + `crates/rclash_app`）**：
   - 复用 `stage5_core_geodb_sub_sysproxy.rs`（`MockSystemProxyDriver`）验证多网卡部分失败容错、端口热更新同步与退出/崩溃恢复；
   - 验证 `OverridePipeline` 在 `tun_enable = Some(true)` 时自动补全 `tun` 与 `dns` 基线且不覆盖用户显式配置；
   - 复用 `crates/rclash_service/tests/stage6_service_security.rs`：
     - 验证 `StartCore` 动态控制器地址/`secret` 下发、`ReloadConfig` 真正调用控制器重载、非受信任路径拒绝、IPC 断开 EOF 秒级停核与代理恢复；
   - 在 `stage5_and_6_ui_seams.rs` 验证 `toggle_tun` 在「服务不可达」时不误置开启状态并呈现安装引导，以及「服务可达」时 `Unprivileged ↔ ServiceElevated` 状态机与失败回滚行为。

## Out of Scope

以下内容明确不纳入本次三步骤规划：
- Windows 正式签名安装包（MSI/NSIS）与 Linux 发行版打包（AppImage/deb/rpm）的 CI 流水线建设（本轮仅保持跨平台代码契约可编译，重点在 macOS 完成全链路实机交付与验证）；
- Apple Developer 公证（Notarization）与自动应用更新框架（Sparkle）；
- TUN 高级精细化参数编辑表单（如自定义 `mtu`、`strict-route`、`exclude-interface` 完整 GUI，本轮通过安全默认值 + `Override` YAML 满足进阶自定义）；
- WebDAV 配置同步、全局 OS 快捷键、流媒体解锁检测页（延续 v1.0 Out of Scope）。

## Further Notes & Risks

- **macOS 权限与签名一致性风险**：`Rclash.app` 经 ad-hoc 签名并复制到 `/Applications/Rclash.app` 后，`rclash_service` 需从 `root:wheel` 属主目录运行；更新内置 `mihomo` 版本后若未同步更新 `/Library/Application Support/Rclash/service/bin/mihomo`，会导致 `StartCore` 校验哈希不匹配。应对策略：在启动提权内核前比对当前渠道 `mihomo` 与服务目录二进制的 SHA-256，不一致时通过一次管理员授权自动同步。
- **多工具并行冲突风险**：若本机同时运行 Clash Verge Rev 且已开启 TUN 或占用 `7890` 端口，贸然拉起 `Managed Core` 会导致路由表打架。应对策略：步骤二强制保留并增强启动前冲突检测（端口 + Verge Socket + macOS `utun` 路由），用户可一键换端口或退回外部接管。
- **分步发版验证节奏**：严格按「步骤一 → 实机验收并安装 `/Applications/Rclash.app` → 步骤二 → 实机验收 → 步骤三 → 实机验收」顺序推进，避免 UI 改版与提权内核改造耦合在同一大改动中难以定位回归。
