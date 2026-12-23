# Rclash 设计规范

适用于 `crates/rclash_app` 全界面与品牌视觉表达。本规范基于 **暖纸霁蓝（Warm Paper × Calm Cerulean）** 品牌体系与 **纸面抬升（Paper Elevation）** 原则构建，针对代理客户端**高密度实时监控、高频节点切换、多维表格检索**的特性设计。

界面实现采用双层共享结构：
- **共享基座（`mark-ui`）**：位于上游 `MarkUI` 仓库，随仓同步于 `vendor/mark-ui/`，经 `views::{motion, slide_thumb, tooltip}` 与 `views::components` 重导出；提供基础 Tokens、`Theme` trait、通用设置与按钮控件、滑块、悬浮提示与共享动效。
- **应用层（`rclash_app`）**：位于 `tokens.rs`、`theme.rs`、`views/components.rs` 及各页面视图；提供网络工具专属 Tokens、9 套内置 + 自定义调色板、WCAG 对比度求解、地区标志与星门轨道动效。

新增或修改任何页面组件时，统一引用 `tokens`、`views::card`、`views::components` 与 `ThemeColors` 语义角色，禁止手写尺寸、圆角或硬编码色值；所有布局尺寸必须使用 `ui_rem(...)`（极细 `1px` 边框或 `2.5px` 指示条除外）。改动 `vendor/mark-ui/` 共享组件或 Token 时，须同步维护上游 `MarkUI` 仓库。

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

### 2.1 共享基础 Tokens（`vendor/mark-ui/src/tokens.rs`）

| Token | 值 | 用途 |
|---|---|---|
| `BASE_REM_SIZE` | `14px` | 根 `rem` 基准字号（`rem16` 特性为 `16px`） |
| `CONTROL_H` | `28px` | 按钮、分段控件、输入框、页头刷新钮统一高度 |
| `CONTROL_PX` | `12px` | 按钮与胶囊左右内边距 |
| `CHECK_SIZE` | `16px` | 复选框尺寸 |
| `HEADER_H` | `40px` | 壳层顶部标题栏高度 |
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
| `TABLE_ROW_H` | `32px` | Connections / Rules 虚拟化表格行高 |

### 2.2 应用扩展 Tokens（`crates/rclash_app/src/tokens.rs`）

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

### 4.1 `mark-ui` 共享控件（`vendor/mark-ui/src/controls.rs`）

| 组件 | 公开接口 | 说明 |
|---|---|---|
| 分区标题 / 帮助文字 / 分区 | `render_section_title` / `render_help_text` / `render_section` | 对齐基线，标题距卡片 `TITLE_GAP`（`6px`） |
| 设置行与设置卡片 | `render_setting_row` / `render_setting_group` / `render_setting_group_with_padding` | 一层纸面卡片，`hairline()` 分隔多行 |
| 基础按钮 | `render_primary_button` / `render_secondary_button` / `render_outline_button` / `render_destructive_button` / `render_text_button` | 固定高度 `CONTROL_H`（`28px`） |
| 主操作播放/暂停方钮 | `render_play_pause_button` | `64px` 方形、`15px` 静止圆角、`28px` 中心形变图标，接受 `roundness` 与 `pause` 进度 |
| 分段控件 | `render_control_track` / `render_segmented` / `render_segment` / `render_icon_segment` | 基于 `SlideThumb` 的等分滑动选择器 |
| 开关与等待态 | `render_ios_toggle` / `render_pending_toggle` | `36×20` 胶囊开关；`pending` 保持挂载并显示旋转加载态 |
| 单选 / 进度 / 空状态 / 卡片 / 标签 / 表单 | `render_radio_list` / `render_progress_bar` / `render_empty_state` / `card` / `pill` / `checkbox` / `shortcut` / `field` | 统一纸面风格与 `ui_rem()` 缩放 |

### 4.2 Rclash 应用层共享组件（`crates/rclash_app/src/views/components.rs`）

- **页头与操作钮**：`render_page_header`、`render_page_header_sized`（含可拖拽空白区）、`render_header_refresh_button`（`28px` 旋转刷新钮）、`render_test_icon_button`、`render_icon_button`、`render_icon_button_sized`。
- **带加载态按钮**：`render_loading_primary_button`、`render_loading_secondary_button`。
- **代理与节点辅助**：`render_delay_value`、`render_delay_label`、`render_selection_bar`（`2.5px` 圆角指示条）、`split_node_emoji_icon`、`render_node_label`、`proxy_group_grip`、`reorderable_proxy_group`。
- **品牌与设置扩展**：`render_brand_symbol`、`render_palette_card`、`palette_preview_theme`、`render_zoom_stepper`。

### 4.3 动效与无障碍规范（`mark_ui::motion` & `views/connection_orbit.rs`）

- **减弱动态效果**：所有动效均响应用户偏好与系统 `cx.reduce_motion()`；启用后立即切换至目标状态，等待圆弧与加载图标保持静止。
- **临界阻尼形变弹簧（`mark_ui::motion::Morph`）**：刚度 `144`、阻尼 `24`、质量 `1`，用于 `render_play_pause_button` 底板/图标以及 `ConnectionMark` 地区标志展开与收回；中途反向时保留当前速度，后台遮挡恢复时自动补全状态。
- **布局与容器过渡**：`FolderSpring`、`FolderReveal`、`SmoothHeight`（`smooth_height`）、`CollapsibleSection`（`collapsible`，收起时不留幽灵间距，展开后不裁切卡片阴影）、`SmoothWidth`（`smooth_width`，侧滑详情抽屉）、`AnimatedBg`（`animated_bg`，200ms 颜色平滑插值）、`spinning_icon`、`pulsing_bar`、`pulsing_dot`、`fade_in_value`。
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
- **窄窗导航**：窗口逻辑宽度（`viewport_w / zoom`）低于 `BOTTOM_NAV_BREAKPOINT`（`640px`）时，底部等宽排列「概览、代理、连接、设置」四项。「代理」页顶部可切换到「配置与端点」，「连接」页顶部可切换到「规则」或「日志」。组内切换使用分段控件，底部滑块停留在当前组。七个页面保留原有快捷键和命令面板入口，页面只占用导航上方可用高度。macOS 顶部保留红绿灯、拖拽区域及运行状态；恢复宽窗时沿用原有侧栏宽度及折叠偏好。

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
- **运行状态**：运行时长置于标题右侧，应用内存、内核内存与活跃连接分三列显示，主数字使用 `21px` 系统粗体与 `tnum` 等宽数字，单位使用 `12px` 系统字体。宽度不足时，服务与运行状态移至节点卡下方。

### 5.3 其余 6 页规范

- **Proxies（代理）**：宽屏（`>= 820px`）左侧可滚动栏（`240px`）容纳策略组纸卡（`SlideThumb` 滑动选中态，支持除 `GLOBAL` 外的组拖拽排序）与代理集合卡（带旋转刷新动效），右侧节点区独立滚动并采用 `4/3/2/1` 列响应式网格（`PROXY_CARD_H: 56px`；列表模式 `PROXY_ROW_H: 36px`），切换分组/视图/排序带平滑淡入过渡。非分栏布局中，策略组最多占工作区高度的四分之一，超出后独立滚动。页面逻辑宽度低于 `480px` 时节点网格固定单列。
- **Profiles（配置与端点）**：默认打开「配置与覆写」。概览在没有配置时、配置页在日常使用时，分别展示检测到的 Clash Verge（含 Rev）和 FlClash 一键导入按钮。配置页保留「选择目录…」入口，选定便携版数据目录即开始导入。导入期间显示加载状态，完成后显示数量、跳过项和警告。托管配置卡与端点卡统一采用纸面抬升卡与 `ui_rem()` 缩放，导入报告、401 解锁提示、Diff 预览与沙箱控制台采用 `CollapsibleSection` 平滑展开/收起；订阅刷新与名称、启用状态同排，窄栏仅显示刷新图标；订阅添加和更新串行执行，仅操作中的按钮旋转。
- **Connections / Rules / Logs**：工具栏与列表相隔 `12px`（`GAP_TOOLBAR`）；统一外层 `card(theme)`，默认行高为 `TABLE_ROW_H`（`32px`）。`Connections` 进程标签至多占目标列的 `40%`（悬停查看全文），详情抽屉采用 `SmoothWidth` 横向滑入；`Rules` 表格全宽铺满，规则集合收敛为顶部可折叠横向网格条（带旋转刷新动效）且空规则数显示 `—`。页面逻辑宽度低于 `480px` 时，规则列表隐藏表头，首行展示序号、类型与策略，次行展示匹配内容，悬停可查看全文。此时连接页筛选和搜索框分行显示。`Logs` 操作与计数置于页头，等级筛选与搜索框同组，列表内边距 `8px`、等级列固定 `64px`、正文左对齐且严格全宽截断。
- **Settings（设置）**：外观卡片按行排列主题模式（`264px` 三段选择器）、缩放（`render_zoom_stepper`）、减少动态效果和界面语言（`176px` 下拉菜单，以各语种原名显示并勾选当前语言）。调色板名称随界面语言更新，配置仍保存原 ID。调色板与延迟测试之间保留 `20px`（`SECTION_GAP`）间距。提供「局域网代理」开关与局域网 IP 复制按钮；调色板采用 `5/4/3/2` 列响应式网格，GeoDB 与关于诊断在宽屏采用 2 列布局，选中 `Custom` 时通过 `CollapsibleSection` 平滑展开自定义 HEX 表单；异步操作钮统一带旋转加载动效。
