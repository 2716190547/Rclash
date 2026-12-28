# Rclash 设计规范

适用于 `crates/rclash_rune` 的界面与品牌视觉表达。本规范基于 **暖纸霁蓝（Warm Paper × Calm Cerulean）** 品牌体系与 **纸面抬升（Paper Elevation）** 原则，面向高密度实时监控、高频节点切换与多维表格检索。

新增或修改页面时，优先使用以下共享实现，不在页面内重复定义尺寸、色值或动效：
- **布局与主题**：`crates/rclash_core/src/layout.rs` 和 `theme.rs` 提供跨端布局与配色。`crates/rclash_rune/src/tokens.rs` 提供界面尺寸和字阶，页面通过 `tk` 引用。
- **控件与动效**：`crates/rclash_rune/src/ui.rs` 提供 `Palette`、卡片、按钮、表单与交互反馈。旧版组件名仅用于描述设计意图，接口以 Rune 实现为准。

### 移动端尺寸

iOS 和 Android 使用独立的共享尺寸，单位为逻辑点。正文、标签、辅助文字分别为 15、16、13，控件和卡片圆角分别为 11 和 16。常规控件高度在 iOS 为 44，Android 为 48。开关保留较小的可见轨道，外层承接完整的触控区域。虚拟列表的行距计算与行组件使用同一高度，避免滚动错位。用户设置的界面缩放继续独立生效。

### 桌面调试预览

运行 `cargo run -p rclash_rune -- --mobile-preview` 可在常驻应用旁打开独立的 390 × 844 预览窗口。它使用临时配置，初始没有端点，不启动本机托管内核，也不创建第二个托盘图标。预览版自带可刷新的本机测试订阅，含 36 个示例节点和 4 个策略组。在概览页点击启动按钮可模拟连接，再次点击断开。出口地址、节点延迟、服务探测和流量都是示例数据，仅在概览页可见且模拟连接已建立时更新流量，不转发真实流量。预览进程退出时会关闭本地订阅端口，清理临时配置。

桌面调试版的窗口最小宽度为 320。在「设置 → 外观 → 界面模拟」选择「自动」「桌面」「iOS」或「Android」，下方显示当前生效的尺寸方案和常规控件高度。每次启动默认为「自动」，可用窗口逻辑宽度低于 480 时采用 iOS 尺寸，达到 480 时恢复桌面尺寸。导航仍在 640 处独立切换。手动选择只影响本次运行的共享尺寸，窗口缩放、系统安全区、键盘、原生手势和平台功能仍由宿主决定。

正式桌面版始终使用桌面尺寸。iOS 和 Android 始终使用对应平台的尺寸。页面从 `Palette.sizes` 读取当前帧的可变尺寸，固定间距和断点继续使用 `tk`。

---

## 1. 核心原则

1. **纸面抬升（Paper Elevation）**：放弃浑浊的黄调透明叠色，改用「温润暖纸画布 + 微沉暖纸侧栏 + 宣纸白抬升卡片 + `1px` 极细暖石边 + 极轻环境阴影 `card_shadow()`」拉出克制明快的纸面层次。分段滑块使用 `thumb_shadow()` 与 `thumb_border()`，侧栏悬停态使用低存在感 `sidebar_hover_bg()`，避免与当前选中项产生双高亮歧义。严禁「卡片内套灰盒 → 灰盒内套白圆 → 白圆再套状态点」的多层套娃结构。
2. **语义聚焦而非装饰描边**：代理页 Proxy Node 选中态使用内缩 `2.5px` 圆角胶囊指示条（`render_selection_bar`）+ 柔和 `control_selection_bg()` 铺底（由主题 `accent` 低比例混入 `surface`）；节点名称中的 `♻️` / `🔄` / `🔀` 前缀在渲染层统一替换为单色线性 SVG 图标（`render_node_label`）。配色样卡预留 `2px` 外框占位（未选中 `hairline()`，选中 `accent`），切换时不产生布局抖动。
3. **对齐一条线与全量缩放**：分区标题、卡片文字、内容区左边缘严格对齐一条垂直基线；卡片默认内边距为 `CARD_PX`（`16px`），窄屏左右内边距为 `NARROW_CARD_PX`（`12px`），所有字号、宽高与间距均通过 `ui_rem()` 响应用户缩放设置（`WINDOW_MIN_W` 除外）。
4. **原生字重与等宽数字**：UI 采用原生 `.SystemUIFont`。概览的出口 IP、上下行速率和运行状态主数字使用系统粗体（700），启用 OpenType `tnum` 使数字等宽，标点保持自然宽度。延迟、累计流量、时间戳等辅助数据沿用 `DEFAULT_MONO_FONT`（macOS `.AppleSystemUIFontMonospaced` / Windows `Consolas` / Linux `DejaVu Sans Mono`）。
5. **清晰克制的状态对比**：所有网络状态标签（延迟、路由动作、内核健康度）均通过 `readable()` WCAG 对比度求解器保证在 `surface` / `card_bg` / `pill_bg` 上至少达到 `4.5:1`；主按钮文字通过 `on_accent_text()` 自动适配亮/暗主色。
6. **克制点状符号**：彩色状态圆点仅用于真正承载实时连接健康度的锚点（侧栏底部、窄窗标题栏或概览运行状态标签），单屏不超过 1–2 处；禁止使用圆点做流量图例或重复装饰已着色的延迟数值；减少 `·` 中点串接，优先使用结构化间距或 `1px` `hairline()` 竖向分隔线；禁止在未连接或空值状态下渲染悬挂 `—` 占位符或拼接 `— · v...`。

---

## 2. 尺寸与排版 Tokens

### 2.1 共享基础 Tokens（`crates/rclash_rune/src/tokens.rs`）

| Token | 值 | 用途 |
|---|---|---|
| `BASE_REM_SIZE` | `14px` | 根 `rem` 基准字号（`rem16` 特性为 `16px`） |
| `CONTROL_H` | `28px` | 按钮、分段控件、输入框、页头刷新钮统一高度 |
| `CONTROL_PX` | `12px` | 按钮与胶囊左右内边距 |
| `CHECK_SIZE` | `16px` | 复选框尺寸 |
| `HEADER_H` | `40px` | 页头基准高度。与系统窗口按钮同行时，页头与侧栏品牌行使用 Rune 返回的 `chrome.height`，标题和操作控件垂直居中。页头操作区与右侧系统按钮之间保留 `GAP_TOOLBAR`（12px） |
| `PAGE_TOP_PAD` | `16px` | 无窗口按钮或仅右侧有同行按钮时在安全区下方留白。Windows 页头按 `chrome.height` 避开右侧窗口按钮，操作区右缘对齐正文。左侧无窗口按钮时，侧栏品牌行从顶部安全区下沿开始。左侧窗口按钮挤占侧栏品牌区时，品牌和页头一起移至按钮下方 |
| `HERO_ACTION_SIZE` | `64px` | `render_play_pause_button` 主操作按钮边长 |
| `HERO_ACTION_RADIUS` | `15px` | `render_play_pause_button` 静止态圆角 |
| `HERO_ACTION_ICON` | `28px` | `render_play_pause_button` 中心实心图标边长 |
| `RADIUS` | `6px` | 按钮、分段轨道、输入框、导航项、紧凑节点格圆角 |
| `RADIUS_INNER` | `4px` | 分段滑块、小徽标圆角（轨道 `6px` − 内缩 `2px`） |
| `RADIUS_CARD` | `10px` | 纸面抬升卡片、设置分组卡、代理节点卡片、调色板样卡 |
| `TRACK_INSET` | `2px` | 分段轨道与滑块间距 |
| `GAP_INLINE` | `4px` | 紧密图文间距 |
| `TITLE_GAP` | `6px` | 分区标题到卡片间距 |
| `GAP_COMPACT` | `8px` | 高密度网格（代理卡片、快速节点格）间距 |
| `GAP_TOOLBAR` | `12px` | 工具栏到列表、状态栏内部分隔间距 |
| `ROW_PY` | `12px` | 设置行上下内边距 |
| `GAP_CARD` | `14px` | 仪表盘主卡片之间垂直与水平间距 |
| `CARD_PX` | `16px` | 纸面卡片内边距（横向与纵向共用） |
| `SECTION_GAP` | `20px` | 设置页与独立表单页分区垂直间距 |
| `CONTENT_PAD` | `24px` | 页面内容区四边内边距 |
| `SIDEBAR_W` | `200px` | 左侧导航栏默认展开宽度 |
| `SIDEBAR_MIN_EXPANDED_W` | `156px` | 左侧导航栏拖拽最小展开宽度 |
| `SIDEBAR_MAX_W` | `300px` | 左侧导航栏拖拽最大展开宽度 |
| `SIDEBAR_COLLAPSED_W` | `56px` | 左侧导航栏折叠宽度（Linux / Windows） |
| `SIDEBAR_COLLAPSE_THRESHOLD` | `76px` | 非 macOS 拖拽自动收起阈值 |
| `NAV_GAP` | `4px` | 导航项与滑动选中底共用间距 |
| `NAV_ITEM_H` | `36px` | 侧栏导航项高度 |
| `NAV_COLLAPSED_W` | `46px` | 折叠侧栏导航项最大宽度 |
| `NAV_COLLAPSED_RADIUS` | `11px` | 折叠侧栏选中、悬停与焦点圆角 |
| `SIDEBAR_BRAND_ICON` | `22px` | 侧栏顶部品牌标志尺寸 |
| `SIDEBAR_BRAND_TEXT` | `15.5px` | 侧栏顶部品牌字样字号 |
| `SIDEBAR_NAV_ICON` | `17.5px` | 侧栏导航项图标尺寸 |
| `SIDEBAR_TOGGLE_ICON` | `16.5px` | 侧栏折叠切换按钮图标尺寸 |
| `PROFILE_EDITOR_H` / `PROFILE_EDITOR_SPLIT_H` | `360px` / `560px` | 配置编辑器单栏与双栏默认高度。Windows 双栏使用标签页下方可用高度，正文独立滚动，溢出时常显可拖动的滚动条 |
| `TABLE_ROW_H` | `32px` | Connections / Rules 虚拟化表格行高 |

### 2.2 应用扩展 Tokens（`crates/rclash_rune/src/tokens.rs`）

#### 窗口与平台壳层

| Token | 值 | 用途 |
|---|---|---|
| `WINDOW_MIN_W` / `WINDOW_MIN_H` | `400px` / `520px` | 主窗口最小宽度与高度，不随应用内缩放变化 |
| `NARROW_PAGE_W` | `480px` | 扣除侧栏后的页面逻辑宽度低于该值时切换到窄屏布局 |
| `NARROW_CONTENT_PAD` / `NARROW_CARD_PX` / `NARROW_SECTION_GAP` | `16px` / `12px` / `16px` | 窄屏页面内边距、卡片左右内边距与分区间距 |
| `RULE_STACKED_ROW_H` | `56px` | 窄屏规则列表双行高度 |
| `DESKTOP_BREAKPOINT` | `840px` | 达到此窗口逻辑宽度时恢复桌面侧栏折叠偏好 |
| `BOTTOM_NAV_BREAKPOINT` | `640px` | 窗口逻辑宽度低于该值时启用底部导航 |
| `SIDEBAR_COLLAPSED_W_MACOS` | `80px` | 左侧导航栏折叠宽度（macOS，兼容红绿灯安全区） |
| `MACOS_TRAFFIC_LIGHT_GAP` | `5px` | macOS 原生窗口按钮间距 |
| `MACOS_TRAFFIC_LIGHT_SAFE_W` | `80px` | macOS 窄窗/折叠侧栏顶部安全区（等于 `SIDEBAR_COLLAPSED_W_MACOS`） |
| `WIN_CAPTION_BTN_W` | `46px` | Windows/CSD 自绘标题栏控制按钮单宽 |

#### 概览连接卡与动效

| Token | 值 | 用途 |
|---|---|---|
| `HOME_LINE_HEIGHT` | `1.3` | 概览页面正文行高倍数 |
| `HOME_HERO_PAD_Y` | `27px` | 宽窗连接卡上下内边距 |
| `HOME_ACTION_INSET` | `8px` | 连接卡右侧主按钮内缩留白 |
| `HOME_HERO_H` | `80px` | 地区标志、连接信息与控件组的对齐高度 |
| `HOME_MODE_W` / `HOME_MODE_H` | `252px` / `32px` | 出站模式分段控件宽度与高度 |
| `HOME_HERO_INLINE_W` | `774px` | 连接卡单行横排所需逻辑内宽 |
| `HOME_CONTROLS_INLINE_W` | `560px` | 下移控件横排所需逻辑内宽 |
| `HOME_MARK_W` | `94px` | 地区标志默认宽度 |
| `HOME_MARK_COMPACT_W` | `75.2px` | 紧凑地区标志宽度（`HOME_MARK_W * HERO_ACTION_SIZE / HOME_HERO_H`） |
| `HOME_MARK_COMPACT_BELOW` | `408px` | 启用紧凑地区标志的卡片内宽阈值 |
| `HOME_MARK_BODY_ALPHA` / `HOME_MARK_TIPS_ALPHA` | `0.15` / `0.36` | 地区标志主体与两端混合 `accent` 的透明度 |
| `HOME_ORBIT_SIZE` | `232px` | 十二瓣轨道背景 SVG 尺寸 |
| `HOME_ORBIT_OFFSET_X` / `HOME_ORBIT_OFFSET_Y` | `41px` / `16px` | 十二瓣轨道相对按钮中心的右/上偏移 |
| `HOME_ORBIT_IDLE_ALPHA` / `START` / `RUNNING` | `0.04` / `0.10` / `0.075` | 轨道静止、启动、运行三态透明度 |

#### 概览流量、快捷节点与服务状态

| Token | 值 | 用途 |
|---|---|---|
| `HOME_RAIL_W` / `HOME_SPLIT_W` | `132px` / `568px` | 流量右栏宽度与分栏内宽阈值 |
| `HOME_STATUS_W` | `352px` | 概览右侧运行状态与服务栏宽度 |
| `HOME_RATE_LINE_H` | `26px` | 速率数字行高 |
| `HOME_RATE_INK_MIX` | `0.35` | 速率数字在次墨中混入主墨的比例 |
| `QUICK_NODE_MIN_W` | `204px` | 快捷节点区估算列数的目标最小宽度 |
| `QUICK_NODE_H` / `QUICK_NODE_ROWS` | `48px` / `4` | 概览快捷节点行高与可见行数上限 |
| `QUICK_GRID_H` | `216px` | 四行加三处 `GAP_COMPACT`，由 token 计算 |
| `QUICK_NODE_DELAY_W` | `58px` | 有测速结果或正在测速的延迟点击区宽度 |
| `TRAFFIC_CHART_H` / `TRAFFIC_AXIS_W` | `176px` / `80px` | 含刻度的流量图高度与右侧 Y 轴刻度预留宽度 |
| `TRAFFIC_TIME_AXIS_H` / `TRAFFIC_TIME_TICK_W` | `26px` / `106px` | 时间轴高度及估算刻度数量的间距 |
| `TRAFFIC_PAIR_W` | `460px` | 上下布局时并排显示上下行指标的最小内宽 |
| `HOME_SERVICE_ROW_H` / `SERVICE_ICON_SIZE` | `38px` / `17px` | 概览服务测试行高与服务图标尺寸 |

#### 代理 / 日志 / 设置页面

| Token | 值 | 用途 |
|---|---|---|
| `PROXIES_GROUP_COL_W` | `240px` | Proxies 双栏布局左侧策略组与代理集合纸卡列表宽度 |
| `PROXIES_SPLIT_BREAKPOINT` | `820px` | 内容区逻辑宽度低于该值时 Proxies 退化为单栏 |
| `PROXY_CARD_H` | `56px` | 网格模式 Proxy Node 紧凑卡片固定高度 |
| `PROXY_ROW_H` | `36px` | 列表模式 Proxy Node 紧凑行高度 |
| `LOG_LEVEL_W` | `64px` | 日志等级列宽度 |
| `LOG_ACTION_LABELS_W` | `720px` | 日志页头扣除两侧边距与窗口按钮后的可用宽度达到此值时显示操作文字，低于此值时保留图标和提示 |
| `SETTINGS_THEME_W` | `264px` | 设置页外观模式三段选择器宽度 |
| `SETTINGS_LANGUAGE_W` | `176px` | 设置页界面语言下拉按钮与菜单最小宽度 |

### 2.3 字阶规范

| Token | 字号与字重 | 用途 |
|---|---|---|
| `HOME_IP_SIZE` | `26px` 系统粗体，等宽数字 | 概览宽窗出口 IPv4 主数字 |
| `TEXT_METRIC_HERO` | `24px` 半粗 | 概览未连接主标题 |
| `TEXT_TITLE` | `22px` 半粗 | 单行页面主标题；概览紧凑宽度 IPv4 |
| `TEXT_TRAFFIC_RATE` / `_LONG` | `22px` / `18px` 系统粗体，等宽数字 | 概览上下行速率（数值超过 6 字符时降为 `18px`） |
| `HOME_STAT_SIZE` | `21px` 系统粗体，等宽数字 | 概览运行状态主数字 |
| `HOME_PROFILE_SIZE` | `19px` 半粗 | 概览已停止状态的当前配置名 |
| `HOME_TITLE_SIZE` | `18px` 半粗 | 概览页面主标题 |
| `TEXT_SECTION` | `15px` 半粗 | 概览服务测试、流量、快捷节点与运行状态分区标题；长 IP 地址 |
| `TEXT_NAV` | `14px` 常规/半粗 | 侧栏导航项 |
| `TEXT_SUBTITLE` | `14px` 半粗/图标尺寸 | 概览出口 IP 加载/重试提示、快捷节点测速图标 |
| `TEXT_LABEL` | `13px` 常规/中等 | 设置行标题、Proxy Group 名称、Proxy Node 名称、概览运营商详情 |
| `TEXT_BODY` | `12px` 常规 | 说明文字、按钮文字、分区标题（灰色中等字重）、表格正文 |
| `TEXT_SMALL` | `11px` 常规 | 协议徽标、延迟胶囊、角标附注、摘要条与日志元信息 |

---

## 3. 色彩体系与品牌视觉

### 3.1 默认主题与调色板矩阵（`crates/rclash_core/src/theme.rs`）

- **默认跟随系统明暗**：支持 `System` / `Light` / `Dark` 三态切换。
- **默认浅色（Warm Paper Light）**：
  - 侧栏底色（`sidebar_bg()`）：`#EFECE5`
  - 主画布底色（`bg`）：`#F4F2ED`（Warm Linen）
  - 抬升纸卡底色（`surface`）：`#FAF9F6`（宣纸白）
  - 卡片细边框（`border`）：`#DFDCD3`（暖石边）
  - 主墨 / 次墨：`#232321` / `#6D6A62`（经 `ensure_wcag` 自动保障全表面 ≥ `4.5:1`）
  - 主强调色（`accent`）：`#3D6599`（暖纸霁蓝 Calm Cerulean，纸底对比度 `5.5:1`）
- **默认深色（Warm Paper Dark / Warm Charcoal）**：
  - 侧栏底色（`sidebar_bg()`）：`#161615`
  - 主画布底色（`bg`）：`#1B1B1A`（Warm Charcoal）
  - 抬升纸卡底色（`surface`）：`#232321`
  - 卡片细边框（`border`）：`#31302D`
  - 主墨 / 次墨：`#F0EDE6` / `#B8B5AC`
  - 主强调色（`accent`）：`#729BD1`（暗夜清蓝 Soft Cerulean，炭底对比度 `6.1:1`）
- **完整调色板矩阵（9 套内置 + 自定义）**：`Warm Paper`（`default`，默认暖纸霁蓝）、`Moss Sage`（`moss-sage`，暖纸松绿 `#36634E`）、`Claude Warm`（`claude`）、`macOS Vibrant`（`macos`）、`Tokyo Night`（`tokyo-night`）、`Nord`（`nord`）、`GitHub Light`（`github`）、`Solarized Light`（`solarized`）、`One Dark Pro`（`one-dark`），以及 `Custom`（`custom`）自定义 HEX 覆盖（仅在选中 `Custom` 时通过 `CollapsibleSection` 展开编辑面板）。

### 3.2 表面与控件语义角色（`ThemeColors`）

| 角色 | 默认浅色取值 | 默认深色取值 | 用途 |
|---|---|---|---|
| `sidebar_bg()` | `#EFECE5` | `#161615` | 左侧导航栏背景（`default`/`moss-sage` 微沉 1 阶，其余取 `bg`） |
| `canvas_bg()` | `self.bg` (`#F4F2ED`) | `self.bg` (`#1B1B1A`) | 主内容区画布底色 |
| `card_bg()` | `self.surface` (`#FAF9F6`) | `self.surface` (`#232321`) | 抬升卡片、设置组、表格容器底色 |
| `card_border()` | `self.border` (`#DFDCD3`) | `self.border` (`#31302D`) | 卡片 `1px` 极细边框 |
| `hairline()` | `border` (`0.75` alpha) | `border` (`0.85` alpha) | 卡片内部分隔线、表头底线 |
| `control_bg()` | `text_primary` (`0.055` alpha) | `text_primary` (`0.075` alpha) | 次要按钮、分段轨道、胶囊底槽 |
| `control_hover_bg()` | `text_primary` (`0.095` alpha) | `text_primary` (`0.13` alpha) | 控件悬停态、开关关闭态轨道 |
| `hover_bg()` | `text_primary` (`0.04` alpha) | `text_primary` (`0.055` alpha) | 列表行与图标按钮轻量悬停底色 |
| `sidebar_hover_bg()` | `text_primary` (`0.028` alpha) | `text_primary` (`0.04` alpha) | 侧栏导航项极克制悬停态 |
| `control_selection_bg()` | `accent` 混入 `surface` (`13%`) | `accent` 混入 `surface` (`20%`) | 选中节点底铺、活动过滤标签 |
| `sidebar_selection_bg()` | `accent` 混入 `surface` (`19%`) | `accent` 混入 `surface` (`24%`) | 侧栏导航选中滑块底色 |
| `selection_text()` | `readable(accent, [control_selection_bg])` | 同左（`solarized` 取专用高对比色） | 选中项高对比文本与图标色 |
| `on_accent_text()` | `#FAF9F6` | `#1B1B1A` | 主色按钮内高对比文字（按 `accent` 相对亮度 `0.32` 自动切换） |
| `destructive_text()` | `#B42318` | `#FF8A80` | 危险操作按钮文字 |
| `text_subtle()` | `text_muted` (`0.78` alpha) | `text_muted` (`0.80` alpha) | 次要提示与弱化元信息 |
| `segmented_track_bg()` / `segmented_thumb_bg()` | `control_bg()` / `surface` | `control_bg()` / `lighten(surface, 0.07)` | 分段轨道与滑块底色 |
| `thumb_border()` | `border` (`0.55` alpha) | `text_primary` (`0.08` alpha) | 分段滑块描边 |
| `card_shadow()` / `thumb_shadow()` | 暖褐微阴影 | 深黑环境阴影 | 纸面卡片与分段滑块抬升阴影 |
| `readable_on(fg, bgs)` | `readable(fg, bgs, 4.5)` | 同左 | 对动态合成背景实时求解 WCAG ≥ `4.5:1` 前景色 |

### 3.3 品牌标志与网络语义色阶

- **悬臂星门双色纯路径标志**：由 `assets/brand/rclash-symbol-ink.svg`（壁垒块 + 圆节点，着 `text_primary`）与 `assets/brand/rclash-symbol-bridge.svg`（中央悬臂飞桥，着 `accent`）叠加渲染（`render_brand_symbol`），随主题与缩放实时自适应。
- **macOS Dock / 应用图标（`packaging/macos/AppIcon.icon/`）**：采用与软件内完全一致的 **暖纸霁蓝** 体系——浅色模式为宣纸暖白渐变底（`#FAF9F6 → #EFECE5`）搭配暖墨（`#232321`）+ 霁蓝（`#3D6599`）玻璃层；深色模式为暖炭渐变底（`#262523 → #161615`）搭配暖象牙白（`#F0EDE6`）+ 暗夜清蓝（`#729BD1`）玻璃层。
- **实时流量双线**：下载为主线使用经卡面可读性校正的 `theme.chart_download`（`1.85px` 线宽 + 纵向 `20%→0%` 线性渐变填充 + 末端实时光点），上传为辅助线使用低饱和暖陶土橙（默认 `#C27646` / 深色 `#D99366`，`1.25px` 细线无面积填充；`Claude Warm` 保留雾青区分），采用 Fritsch-Carlson 单调三次插值贴紧基线，搭配虚线水平网格与右侧 Y 轴刻度。
- **延迟 / 路由 / 健康度**：延续 `readable(..., [surface, card_bg, pill_bg], 4.5)` 校验，保证 Fast `< 150ms`（翠绿）、Medium `150–400ms`（琥珀）、Slow `> 400ms`（砖红）与 `DIRECT`/`PROXY`/`REJECT` 在所有 18 种内置主题态下均满足 WCAG AA ≥ `4.5:1`。

---

## 4. 共享组件与动效规范

### 4.1 Rune 共享控件（`crates/rclash_rune/src/ui.rs`）

| 组件 | 共享接口 |
|---|---|
| 页头与分区 | `page_header`、`page_header_sized`、`card` |
| 设置与表单 | `setting_row`、`setting_card`、`switch`、`segmented`、`input` |
| 操作与等待态 | `button`、`ButtonKind`、`icon_button`、`loading_button`、`play_pause_button` |
| 状态与内容 | `label`、`mono_label`、`metric_digits`、`badge`、`empty_state` |
| 节点与选择 | `node_label`、`selection_bar` |

### 4.2 动效与无障碍规范

- **减弱动态效果**：响应用户偏好与系统设置；启用后立即切换至目标状态，等待圆弧与加载图标保持静止。
- **切页**　原生客户端用当前页面作为主容器的键。Web 滚动区的键同时区分登录状态、页面和代理分组层级。各端都使用 `ui::page_body`。旧页面立即移除，新页面由主容器统一淡入并上浮 `5px`，时长 `180ms`。只在页头与滚动区子树使用 `mount_whole()`，避免挂载时叠加动画。单独切换标签、策略组和筛选列表时，`ui::tab_body` 让新内容淡入并上浮 `4px`，时长 `150ms`。列表和空态使用同一过渡。
- **布局与容器过渡**　复用 `ui::motion` 与 `press_feel`。收起时不留多余间距，展开后不裁切卡片阴影。
- **主操作按钮与轨道动效（`render_play_pause_button` + `ConnectionOrbit`）**：
  - 底板启动时先轻收再随圆角增大加速旋转至圆形，停止时反向还原；中心图标始终正向实心，在弹簧进度 `10%–90%` 之间通过锚点插值完成三角与双竖条形变；等待间隙显示每 `1.05s` 旋转一圈的细圆弧。
  - 十二瓣背景图形（`assets/brand/home-petals.svg`）按 `HOME_ORBIT_*` 定位并由卡片裁切，转速采用五次缓入缓出曲线：启动 `520ms` 加速至 `48°/s`，连接后 `1.35s` 过渡至 `45s` 一圈并叠加 `6s` ±`1.6%` 呼吸缩放，停止或失败用 `1.5s` 减速至静止并保留停止角度。

---

## 5. 导航外壳与页面规范

### 5.1 壳层（`shell.rs`）

- **左侧边栏**：支持点击按钮折叠（`sidebar_width ↔ 56px / 80px macOS`）与右缘拖拽调节宽度（`156px–300px`，双击重置为 `200px`）；拖拽过程中小于安全区（macOS `80px` / 其他平台 `76px`）或松手小于 `124px` 时自动收起；展开态顶部展示双色悬臂星门 Logo + `Rclash` 字样（支持窗口拖拽）与折叠按钮；折叠态导航项和选中底色居中，默认尺寸为 `46px × 36px`，圆角为 `11px`，顶部直接展示品牌 Logo，悬停时平滑切换为展开侧栏图标。
- **导航选中态**：在展开和折叠时共用 `sidebar_selection_bg()`。滑块采用无描边、无阴影的纯色填充（在 `surface` 上混入浅色模式 `19%`、深色模式 `24%` 的 `accent`）。图标和文字按选中底色校正对比度至至少 `4.5:1`，键盘焦点用实线边框标出，鼠标悬停使用低对比 `sidebar_hover_bg()`。导航项与 `SlideThumb` 共用行高（`36px`）与间距（`4px`）。
- **运行状态**：展开时显示健康圆点、本地化连接状态和路由模式，折叠时保留圆点。悬停查看端点名称和实时上下行速率，点击进入配置与端点页。
- **页面宽度**：壳层通过 `PageLayout` 将主内容区宽度除以应用缩放倍率，统一计算页面间距、网格列数和动画测量宽度。页面逻辑宽度低于 `480px` 时，页面边距与分区间距均为 `16px`，标准卡片左右内边距为 `12px`。默认缩放下，`400px` 窗口的卡片可用宽度约为 `344px`（未计细边框）。
- **中等宽度导航**：窗口逻辑宽度在 `[640px, 840px)` 时默认折叠侧栏，可手动展开，折叠状态只在当前区间内生效。侧栏展开和拖拽时为页面预留至少 `400px` 逻辑宽度。回到 `840px` 及以上时恢复桌面折叠偏好。
- **窄窗导航**：窗口逻辑宽度（`viewport_w / zoom`）低于 `BOTTOM_NAV_BREAKPOINT`（`640px`）时，底部等宽排列「概览、代理、配置与端点、设置」四项。从「概览」页头进入「连接」，从「配置与端点」页头进入「规则」，从「设置」页头进入「日志」。进入子页后，底部滑块停留在所属主入口。七个页面保留原有快捷键和命令面板入口，页面只占用导航上方可用高度。macOS 顶部保留红绿灯、拖拽区域及运行状态；恢复宽窗时沿用原有侧栏宽度及折叠偏好。

### 5.2 概览（`home.rs` — 极致克制一屏仪表盘）

- **页面与窗口**：默认窗口 `1100 × 800`。概览标题 `18px`，分区标题 `15px`，正文 `13px`，辅助信息 `12px`，行高 `1.3` 倍。页头右侧放 `28px` 刷新按钮，刷新期间旋转并遵循减弱动态效果偏好。托盘可用时，刷新按钮左侧显示同尺寸的羽毛图标按钮，间距为 `GAP_COMPACT`。点击后关闭主窗口并进入轻量模式，代理继续在后台运行，Dock 图标遵循用户设置。保留卡片外框；服务测试项沿用卡面，快捷节点使用浅底，选中时使用 `control_selection_bg()` 和加重文字，不加常态描边或指示条；状态和延迟文字按实际合成背景检查至少 `4.5:1` 对比度。
- **连接卡与响应式断点**：
  - 宽窗连接卡上下留白 `27px`（`HOME_HERO_PAD_Y`），左侧留白 `28px`。地区标志、状态信息与控件组按 `80px`（`HOME_HERO_H`）高度对齐。
  - **地区标志（`ConnectionMark`）**：主体与两端分别以 `15%` 和 `36%` 的 `accent` 混合卡面底色。未连接、连接中或无有效两字母地区码时展示原形；取得出口地区码后以 `Morph` 展开，进度至 `36%` 时右倾 `10°` 的 Anton 大写字形（随包附带轮廓与 OFL 许可）开始淡入并上移；断开时字母淡出、标志收回。
  - **右侧控件与主按钮**：模式分段（`252px × 32px`）和开关分两行显示，仅分段控件保留底板。未连接时两开关置灰，连接后按端点能力显示，保留外部管理提示与一键切换入口。最右侧使用 `render_play_pause_button`。
  - **响应式布局**：按缩放前逻辑内宽布局。低于 `774px`（`HOME_HERO_INLINE_W`）时保留状态与主按钮同排，控件组下移铺满内宽；`560px–774px` 之间模式与开关横排，低于 `560px`（`HOME_CONTROLS_INLINE_W`）时分两排。低于 `408px`（`HOME_MARK_COMPACT_BELOW`）时地区标志缩至 `75.2px` 与启停按钮等高，出口 IP 与运营商另起一行左右对齐。卡片内宽低于 `252px` 时隐藏地区标志，为连接状态和启停按钮留出空间。已有运营商时省略重复国家名，悬停查看完整信息。卡片高度通过 `SmoothHeight` 过渡，TUN 引导卡片通过 `CollapsibleSection` 管理展开间距。
- **出口信息**：连接状态旁显示当前策略组可用的测速结果。宽窗 IPv4 地址使用 `26px` 系统粗体与 `tnum` 等宽数字，长地址或窄窗自动缩至 `22px` / `15px`，悬停查看完整地址，点击刷新。
- **实时流量**：左侧显示最近 60 秒双线曲线，右侧分两行显示下载与上传，方向箭头沿用曲线配色。速率数字在次墨中混入 `35%` 主墨（`HOME_RATE_INK_MIX`）并按卡面校正对比度；标签和单位使用 `12px` 次墨，累计流量使用 `11px` 次墨。内宽不足 `568px`（`HOME_SPLIT_W`）时改为上下布局，低于 `460px`（`TRAFFIC_PAIR_W`）时上下行指标纵向堆叠。
- **快捷节点**　点击标题切换策略组，标题右侧依次为「测速」和「查看所有 →」。普通节点与主画布共用 `canvas_bg()`。悬停时在节点底色上叠加 `hover_bg()`，选中时使用 `control_selection_bg()`。选中节点名使用半粗选中文字色，协议名保持次要色。页面逻辑宽度低于 `480px` 时快捷节点固定单列。节点最多两列四行（`QUICK_GRID_H: 216px`），超出后在卡内滚动。节点右端可单独测速并按延迟分级着色。
- **服务连通性**：两列显示 Google、GitHub、YouTube 与 OpenAI，保留批量和单项重测；Google 使用四色图标，其余使用单色图标（资源与许可位于 `assets/services`）。
- **运行状态**：运行时长置于标题右侧，应用内存、内核内存与活跃连接分三列显示。Android 使用内置 Concord 时，运行内存与活跃连接分两列显示。Android 的进程内存标题标注 PSS，回退时标注 RSS，数值单位为 MiB。主数字使用 `21px` 系统粗体与 `tnum` 等宽数字，单位使用 `12px` 系统字体。宽度不足时，服务与运行状态移至节点卡下方。

### 5.3 其余 6 页规范

- **Proxies（代理）**　宽屏（`>= 820px`）左侧可滚动栏（`240px`）容纳策略组纸卡（`SlideThumb` 滑动选中态，支持除 `GLOBAL` 外的组拖拽排序）与代理集合卡（带旋转刷新动效），右侧节点区独立滚动并采用 `4/3/2/1` 列响应式网格（`PROXY_CARD_H: 56px`，列表模式 `PROXY_ROW_H: 36px`）。桌面端切换分组、视图或排序时，旧节点区立即移除，新节点区整体浮现。复用行时图标不单独淡出。非分栏布局中，策略组最多占工作区高度的四分之一，超出后独立滚动。页面逻辑宽度低于 `480px` 时节点网格固定单列。
  - 移动端和窄屏不显示代理集合卡片，节点列表占满剩余高度。订阅可在「配置与端点」的配置卡片上刷新。
  - Android 和 iOS 未连接控制器时，代理页显示「离线」标记，按当前配置和 YAML 覆写展示静态节点与手动选择组。支持搜索和预选，连接后使用内核返回的列表并开放测速。仅含动态节点的配置提示连接后加载。
- **Profiles（配置与端点）** 默认打开「配置与覆写」。窄屏（页面逻辑宽度低于 `480px`）优先展示配置列表，卡片依次展示名称与启用状态、用量、常用操作。订阅周期、抓取选项和删除确认收在「更多」中。点页头「＋」展开添加与导入，无配置时直接展示表单。桌面端内核运行且已有配置时，允许添加订阅、新建本地配置和导入，保留当前启用项。点「编辑配置」进入文件与覆写编辑页，返回时保留未保存的草稿。移动端次要按钮使用 `13px`，主按钮和分段使用 `14px`，触控高度沿用平台标准。
  - Android 和 iOS 在订阅链接输入框右侧提供扫码图标。识别有效链接后自动按当前抓取选项添加订阅。下载期间和失败后保留安全输入框，另行展示协议、主机和非默认端口，编辑链接后隐藏来源提示。Android 在当前页面用 ZXing 全屏取景，只识别二维码。返回或切入后台时取消扫码并释放相机，不保存图像。
  - Android 连接 VPN 时仍显示添加入口，并允许删除未启用的配置。当前配置在删除位置提示先切换配置或断开 VPN。
  - 移动端配置卡片的「更新订阅」使用图标按钮，触控区域保持平台常规控件高度，更新时图标原位旋转。
  - 宽屏保留常驻添加订阅表单和编辑区。分栏时订阅刷新使用图标按钮。订阅添加和更新串行执行，仅操作中的按钮旋转。
  - Windows 分栏时，页面可以滚过添加订阅表单。左右两栏的高度上限为正文可用高度，长列表在卡片内滚动，右栏在文件与覆写标签下方滚动，列表上圆角与标签始终完整可见。
  - 桌面端支持从检测到的 Clash Verge（含 Rev）和 FlClash 一键导入，也可通过「选择目录…」指定便携版数据目录。导入期间显示加载状态，完成后显示数量、跳过项和警告。
- **Connections / Rules / Logs**：工具栏与列表相隔 `12px`（`GAP_TOOLBAR`）；统一外层 `card(theme)`，默认行高为 `TABLE_ROW_H`（`32px`）。`Connections` 进程标签至多占目标列的 `40%`（悬停查看全文），详情抽屉采用 `SmoothWidth` 横向滑入；`Rules` 表格全宽铺满，规则集合收敛为顶部可折叠横向网格条（带旋转刷新动效）且空规则数显示 `—`。页面逻辑宽度低于 `480px` 时，规则列表隐藏表头，首行展示序号、类型与策略，次行展示匹配内容，悬停可查看全文。此时连接页筛选和搜索框分行显示。`Logs` 操作与计数置于页头，等级筛选与搜索框同组，列表内边距 `8px`、等级列固定 `64px`、正文左对齐且严格全宽截断。
- **Settings（设置）**：外观卡片按行排列主题模式（`264px` 三段选择器）、缩放（`render_zoom_stepper`）、减少动态效果和界面语言（`176px` 下拉菜单，以各语种原名显示并勾选当前语言）。调色板名称随界面语言更新，配置仍保存原 ID。调色板与延迟测试之间保留 `20px`（`SECTION_GAP`）间距。提供「局域网代理」开关与局域网 IP 复制按钮；调色板采用 `5/4/3/2` 列响应式网格，GeoDB 与关于诊断在宽屏采用 2 列布局，选中 `Custom` 时通过 `CollapsibleSection` 平滑展开自定义 HEX 表单；异步操作钮统一带旋转加载动效。
