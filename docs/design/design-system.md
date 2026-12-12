# Rclash 设计规范

适用于 `crates/rclash_app` 全界面与品牌视觉表达。本规范基于 **暖纸霁蓝（Warm Paper × Calm Cerulean）** 品牌体系与 **纸面抬升（Paper Elevation）** 原则构建，针对代理客户端**高密度实时监控、高频节点切换、多维表格检索**的特性完成升级。新增或修改任何页面组件时，统一引用 `tokens`、`views::card`、`views::components` 与 `ThemeColors` 语义角色，禁止手写尺寸、圆角、硬编码色值，所有布局尺寸必须使用 `ui_rem(...)`（极细 `1px` 边框或 `3px` 指示条除外）。

---

## 1. 核心原则

1. **纸面抬升（Paper Elevation）**：放弃浑浊的黄调透明叠色，改用「温润暖纸画布 + 微沉暖纸侧栏 + 宣纸白抬升卡片 + `1px` 极细暖石边 + 极轻环境阴影 `card_shadow()`」拉出克制明快的纸面层次。分段滑块使用 `thumb_shadow()` 与 `thumb_border()`，侧栏悬停态使用低存在感 `sidebar_hover_bg()`，避免与当前选中项产生双高亮歧义。严禁「卡片内套灰盒 → 灰盒内套白圆 → 白圆再套状态点」的多层套娃结构。
2. **语义聚焦而非装饰描边**：Proxy Node 选中态使用内缩 `2.5px` 圆角胶囊指示条（`render_selection_bar`）+ 柔和 `control_selection_bg` 铺底（由主题 `accent` 低比例混入 `surface`）；节点名称中的 `♻️` / `🔄` / `🔀` 前缀在渲染层统一替换为单色线性 SVG 图标（`render_node_label`）。配色样卡预留 `2px` 外框占位（未选中 `hairline`，选中 `accent`），切换时不产生布局抖动。
3. **对齐一条线与全量缩放**：分区标题、卡片文字、内容区左边缘严格对齐一条垂直基线；卡片内边距统一为 `CARD_PX`（`16px`），所有字号、宽高与间距均通过 `ui_rem()` 响应用户缩放设置。
4. **原生字重阶梯与等宽数字抗抖动**：UI 字体统一采用原生 `.SystemUIFont`（macOS 下映射至 `.AppleSystemUIFont` 完整字重阶梯），所有实时刷新数字（上下行速率、延迟毫秒数、累计流量字节、IP/端口、时间戳）必须使用 `DEFAULT_MONO_FONT`（macOS `.AppleSystemUIFontMonospaced` / Windows `Consolas` / Linux `DejaVu Sans Mono`）等宽字体，确保 1Hz–2Hz 刷新时列宽与字符零跳动。
5. **清晰克制的状态对比**：所有网络状态标签（延迟、路由动作、内核健康度）均通过 `readable()` WCAG 对比度求解器保证在 `surface` / `card_bg` / `pill_bg` 上至少达到 `4.5:1`；主按钮文字通过 `on_accent_text()` 自动适配亮/暗主色。
6. **克制点状符号**：彩色状态圆点仅用于真正承载实时连接健康度的锚点（侧栏底部锚点），单屏不超过 1–2 处；禁止使用圆点做流量图例或重复装饰已着色的延迟数值；减少 `·` 中点串接，优先使用结构化间距或 `1px × 10px` `hairline()` 竖向分隔线；禁止在未连接或空值状态下渲染悬挂 `—` 占位符或拼接 `— · v...`。

---

## 2. 尺寸与排版 Tokens（`crates/rclash_app/src/tokens.rs`）

### 2.1 基础节奏 Tokens

| Token | 值 | 用途 |
|---|---|---|
| `CONTROL_H` | `28px` | 按钮、分段控件、输入框、页头操作钮统一高度 |
| `CONTROL_PX` | `12px` | 按钮与胶囊左右内边距 |
| `RADIUS` | `6px` | 按钮、分段轨道、输入框、导航项、紧凑节点格圆角 |
| `RADIUS_INNER` | `4px` | 分段滑块、小徽标圆角（轨道 `6px` − 内缩 `2px`） |
| `RADIUS_CARD` | `10px` | 纸面抬升卡片、设置分组卡、代理节点卡片、调色板样卡 |
| `TRACK_INSET` | `2px` | 分段轨道与滑块间距 |
| `CARD_PX` | `16px` | 纸面卡片内边距（横向与纵向共用） |
| `ROW_PY` | `12px` | 设置行上下内边距 |
| `TITLE_GAP` | `6px` | 分区标题到卡片间距 |
| `SECTION_GAP` | `20px` | 设置页与独立表单页分区垂直间距 |
| `GAP_CARD` | `14px` | 仪表盘主卡片之间垂直与水平间距 |
| `CONTENT_PAD` | `24px` | 页面内容区四边内边距 |

### 2.2 网络工具扩展 Tokens

| Token | 值 | 用途 |
|---|---|---|
| `SIDEBAR_W` | `200px` | 左侧导航栏默认展开宽度 |
| `SIDEBAR_MIN_EXPANDED_W` | `156px` | 左侧导航栏拖拽最小展开宽度 |
| `SIDEBAR_MAX_W` | `300px` | 左侧导航栏拖拽最大展开宽度 |
| `SIDEBAR_COLLAPSED_W` | `56px` | 左侧导航栏折叠宽度（Linux / Windows） |
| `SIDEBAR_COLLAPSED_W_MACOS` | `80px` | 左侧导航栏折叠宽度（macOS，兼容红绿灯安全区） |
| `SIDEBAR_COLLAPSE_THRESHOLD` | `76px` | 非 macOS 拖拽自动收起阈值 |
| `NAV_GAP` | `4px` | 导航项与滑动选中底共用间距 |
| `NAV_ITEM_H` | `36px` | 侧栏导航项高度 |
| `NAV_COLLAPSED_W` | `46px` | 折叠侧栏导航项最大宽度 |
| `NAV_COLLAPSED_RADIUS` | `11px` | 折叠侧栏选中、悬停与焦点圆角 |
| `SIDEBAR_BRAND_ICON` | `22px` | 侧栏顶部品牌标志尺寸 |
| `SIDEBAR_BRAND_TEXT` | `15.5px` | 侧栏顶部品牌字样字号 |
| `SIDEBAR_NAV_ICON` | `17.5px` | 侧栏导航项图标尺寸 |
| `SIDEBAR_TOGGLE_ICON` | `16.5px` | 侧栏折叠切换按钮图标尺寸 |
| `MACOS_TRAFFIC_LIGHT_GAP` | `5px` | macOS 原生窗口按钮间距 |
| `MACOS_TRAFFIC_LIGHT_SAFE_W` | `80px` | macOS 窄窗/折叠侧栏顶部安全区 |
| `HERO_CTA_H` | `38px` | 仪表盘顶部主连接/启停胶囊按钮高度 |
| `HERO_CTA_MIN_W` | `132px` | 仪表盘顶部主连接/启停胶囊按钮最小宽度 |
| `HERO_CTA_PX` | `18px` | 仪表盘顶部主连接/启停胶囊按钮左右内边距 |
| `WIN_CAPTION_BTN_W` | `46px` | Windows/CSD 自绘标题栏控制按钮单宽 |
| `PROXIES_GROUP_COL_W` | `224px` | Proxies 双栏布局左侧策略组与代理集合纸卡列表宽度 |
| `PROXIES_SPLIT_BREAKPOINT` | `820px` | 窗口内容区低于该宽度时 Proxies 自动退化为单栏 |
| `QUICK_NODE_H` / `QUICK_NODE_ROWS` | `44px` / 3 | 概览节点行高与可见行数上限 |
| `QUICK_GRID_H` | `148px` | 三行加两处 `GAP_COMPACT`，由 token 计算 |
| `QUICK_NODE_DELAY_W` | `64px` | 可测速节点的延迟点击区 |
| `TRAFFIC_CHART_H` / `TRAFFIC_AXIS_W` | `110px` / `80px` | 含刻度的图高与右侧刻度预留宽度 |
| `TRAFFIC_SUMMARY_W` | `166px` | 宽窗右侧摘要宽度 |
| `PROXY_CARD_H` | `56px` | 网格模式 Proxy Node 紧凑卡片固定高度 |
| `PROXY_ROW_H` | `36px` | 列表模式 Proxy Node 紧凑行高度 |
| `TABLE_ROW_H` | `32px` | Connections / Rules 虚拟化表格行高 |
| `GAP_COMPACT` | `8px` | 高密度网格（代理卡片、快速节点格）间距 |

### 2.3 字阶规范

| Token | 字号与字重 | 用途 |
|---|---|---|
| `TEXT_TITLE` | `22px` 半粗 | 单行页面主标题 |
| `TEXT_SECTION` | `15px` 半粗 | 概览服务测试分区标题 |
| `TEXT_NAV` | `14px` 常规/半粗 | 侧栏导航项 |
| `TEXT_METRIC_HERO` | `24px` 半粗 | 概览出口 IP（等宽）、未连接标题 |
| `TEXT_TRAFFIC_RATE` | `26px` 半粗 `mono` | 概览上下行速率 |
| `TEXT_SUBTITLE` | `14px` 半粗 | 概览启停主操作 |
| `TEXT_LABEL` | `13px` 常规/中等 | 设置行标题、Proxy Group 名称、Proxy Node 名称 |
| `TEXT_BODY` | `12px` 常规 | 说明文字、按钮文字、分区标题（灰色中等字重）、表格正文 |
| `TEXT_SMALL` | `11px` 常规 | 协议徽标、延迟胶囊、角标附注、摘要条与日志元信息 |

---

## 3. 色彩体系与品牌视觉

### 3.1 默认主题：暖纸霁蓝（Warm Paper × Calm Cerulean）

- **默认跟随系统明暗**：支持 `System` / `Light` / `Dark` 三态切换。
- **默认浅色（Warm Paper Light）**：
  - 侧栏底色：`#EFECE5`
  - 主画布底色（`bg`）：`#F4F2ED`（Warm Linen）
  - 抬升纸卡底色（`surface`）：`#FAF9F6`（宣纸白）
  - 卡片细边框（`border`）：`#DFDCD3`（暖石边）
  - 主墨 / 次墨：`#232321` / `#5A5853`
  - 主强调色（`accent`）：`#3D6599`（暖纸霁蓝 Calm Cerulean，纸底对比度 `5.5:1`）
- **默认深色（Warm Paper Dark / Warm Charcoal）**：
  - 侧栏底色：`#161615`
  - 主画布底色（`bg`）：`#1B1B1A`（Warm Charcoal）
  - 抬升纸卡底色（`surface`）：`#232321`
  - 卡片细边框（`border`）：`#31302D`
  - 主墨 / 次墨：`#F0EDE6` / `#B8B5AC`
  - 主强调色（`accent`）：`#729BD1`（暗夜清蓝 Soft Cerulean，炭底对比度 `6.1:1`）
- **完整调色板矩阵（9 套内置 + 自定义）**：`Warm Paper`（默认暖纸霁蓝）、`Moss Sage`（原暖纸松绿 `#36634E`）、`Claude Warm`、`macOS Vibrant`、`Tokyo Night`、`Nord`、`GitHub Light`、`Solarized Light`、`One Dark Pro`，以及 `Custom` 自定义 HEX 覆盖（仅在选中 `Custom` 时展开编辑面板）。

### 3.2 表面与控件角色（`ThemeColors`）

| 角色 | 默认浅色取值 | 默认深色取值 | 用途 |
|---|---|---|---|
| `sidebar_bg()` | `#EFECE5` | `#161615` | 左侧导航栏背景（微沉 1 阶） |
| `canvas_bg()` | `self.bg` (`#F4F2ED`) | `self.bg` (`#1B1B1A`) | 主内容区画布底色 |
| `card_bg()` | `self.surface` (`#FAF9F6`) | `self.surface` (`#232321`) | 抬升卡片、设置组、表格容器底色 |
| `card_border()` | `self.border` (`#DFDCD3`) | `self.border` (`#31302D`) | 卡片 `1px` 极细边框 |
| `hairline()` | `border` (`0.75` alpha) | `border` (`0.85` alpha) | 卡片内部分隔线、表头底线 |
| `control_bg()` | `text_primary` (`0.055` alpha) | `text_primary` (`0.075` alpha) | 次要按钮、分段轨道、胶囊底槽 |
| `control_hover_bg()` | `text_primary` (`0.095` alpha) | `text_primary` (`0.13` alpha) | 控件悬停态、开关关闭态轨道 |
| `control_selection_bg()` | `accent` 混入 `surface` (`13%`) | `accent` 混入 `surface` (`20%`) | 导航选中、选中节点底铺、活动过滤标签 |
| `on_accent_text()` | `#FAF9F6` | `#1B1B1A` | 主色按钮内高对比文字 |

### 3.3 品牌标志与网络语义色阶

- **悬臂星门双色纯路径标志**：由 `assets/brand/rclash-symbol-ink.svg`（壁垒块 + 圆节点，着 `text_primary`）与 `assets/brand/rclash-symbol-bridge.svg`（中央悬臂飞桥，着 `accent`）叠加渲染（`render_brand_symbol`），随主题与缩放实时自适应。
- **macOS Dock / 应用图标（`packaging/macos/AppIcon.icon/`）**：采用与软件内完全一致的 **暖纸霁蓝** 体系——浅色模式为宣纸暖白渐变底（`#FAF9F6 → #EFECE5`）搭配暖墨（`#232321`）+ 霁蓝（`#3D6599`）玻璃层；深色模式为暖炭渐变底（`#262523 → #161615`）搭配暖象牙白（`#F0EDE6`）+ 暗夜清蓝（`#729BD1`）玻璃层。
- **实时流量双线**：下载为主线使用经卡面可读性校正的 `theme.chart_download`（`1.85px` 线宽 + 纵向 `20%→0%` 线性渐变填充 + 末端实时光点），上传为辅助线使用低饱和暖陶土橙（默认 `#C27646` / 深色 `#D99366`，`1.25px` 细线无面积填充；`Claude Warm` 保留雾青区分），采用 Fritsch-Carlson 单调三次插值贴紧基线，搭配虚线水平网格与右侧 Y 轴刻度。
- **延迟 / 路由 / 健康度**：延续 `readable(..., [surface, card_bg, pill_bg], 4.5)` 校验，保证 Fast `< 150ms`（翠绿）、Medium `150–400ms`（琥珀）、Slow `> 400ms`（砖红）与 `DIRECT`/`PROXY`/`REJECT` 在所有 18 种内置主题态下均满足 WCAG AA ≥ `4.5:1`。

---

## 4. 导航外壳与页面规范

### 4.1 壳层（`shell.rs`）
- **左侧边栏**：支持点击按钮折叠（`sidebar_width ↔ 56px / 80px macOS`）与右缘拖拽调节宽度（`156px–300px`，双击重置为 `200px`），拖拽至小于红绿灯安全区（macOS `80px` / 其他平台 `76px`）时自动收起；展开态顶部展示双色悬臂星门 Logo + `Rclash` 字样（支持窗口拖拽）与折叠按钮，折叠态导航项和选中底色居中，默认尺寸为 `46px × 36px`，圆角为 `11px`，顶部直接展示品牌 Logo，悬停时平滑切换为展开侧栏图标。
- 导航项和 `SlideThumb` 共用行高与间距，收展时顶部保留同高操作区。键盘焦点用实线边框标出，鼠标悬停使用低对比底色。
- **底部运行态锚点**：精简为 2 行——第 1 行：`6px` 健康圆点（重连中带呼吸脉冲）+ 端点短名 + 右侧等宽路由模式（`RULE`/`GLOBAL`/`DIRECT`）；第 2 行：固定宽度实时网速 `↑ ... ↓ ...`。

### 4.2 Home（概览 — 极致克制一屏仪表盘）
- 保留卡片外框。普通节点和服务测试项沿用卡面，悬停显示浅底，选中节点保留指示条。状态和延迟文字按实际合成背景检查至少 4.5∶1 的对比度。
- **Page Header**：左侧页面标题，右侧保留等高（`38px`）刷新图标钮（刷新期间旋转反馈，遵守减弱动态效果）+ 醒目启停/断连主操作钮（`HERO_CTA_H: 38px`、`HERO_CTA_MIN_W: 132px`，停止时为 `accent` 主色填充，启动/连接中带旋转加载图标与内容淡入，运行中通过 `AnimatedBg` 平滑过渡为中性纸面抬升钮 `HeroActionTone::Neutral`）。
- **动效原语（`motion.rs`）**：卡片高度随内容或断点变化时通过 `SmoothHeight` 平滑过渡；条件展开卡片（TUN 引导、常用策略组、服务测试、错误/冲突横幅、自定义配色、Diff/控制台）通过 `CollapsibleSection` 平滑展开/收起；连接详情抽屉通过 `SmoothWidth` 横向滑入/滑出；iOS 开关轨道与主启停按钮通过 `AnimatedBg` 平滑过渡色值。
- **连接状态**　按缩放前的逻辑内宽布局。达到 640 时左侧显示状态与出口信息，右侧放出站模式和系统代理、虚拟网卡开关。更窄时控件下移并允许换行。外部端点按能力显示管理提示和切换入口。启动、错误和 TUN 引导沿用各自提示。
- **出口信息**　运行状态旁显示时长，下一行显示探测得到的出口 IP。缺失时显示本地化的无数据提示。点击刷新，悬停查看完整地址。地区、运营商和类型用正文小字，长运营商名称可悬停查看。策略组选择与嵌套组链路仅在节点区显示。
- **快捷节点**　内宽在 380、600、860 处依次由一列增至四列。名称用 `TEXT_LABEL`，长名称省略并保留全文提示。延迟右对齐，单击可测速。空组显示无数据提示，超过三行可内滚。保留切组、组拖拽、整组测速与全部代理入口。独立代理页继续使用原网格与列表行高。
- **实时流量**　内宽达到 400 时上下行等分两列，达到 660 时右侧放活跃连接、内存和 60 秒时间范围。更窄时摘要另起一行。速率单位用 `TEXT_BODY`，峰值和累计用 `TEXT_SMALL`。双曲线与悬停采样共用绘图区，右侧单独留出刻度列。
- **服务测试**　连接时平滑展开，保留整组及单项重测。五项服务在内宽达到 780 时同排，460 至 780 之间排为 3+2，300 至 460 之间排两列，更窄排一列。测试中显示脉冲条，结束后显示延迟或失败文字。

### 4.3 其余 6 页规范
- **Proxies（代理）**：宽屏左侧可滚动栏容纳策略组纸卡（`SlideThumb` 滑动选中态）与代理集合（Providers）卡（带旋转刷新动效），右侧节点区独立滚动并采用 `4/3/2/1` 列响应式网格（`PROXY_CARD_H: 56px`），切换分组/视图/排序带平滑淡入过渡。
- **Profiles（配置与端点）**：托管配置卡与端点卡统一采用纸面抬升卡与 `ui_rem()` 缩放，导入报告、401 解锁提示、Diff 预览与沙箱控制台采用 `CollapsibleSection` 平滑展开/收起，订阅添加/刷新带旋转加载反馈。
- **Connections / Rules / Logs**：统一外层 `card(theme)` 与 `ui_rem()` 行高；`Connections` 详情抽屉采用 `SmoothWidth` 横向滑入；`Rules` 表格全宽铺满，规则集合（Rule Providers）收敛为顶部可折叠横向网格条（带旋转刷新动效）且空规则数显示 `—`；`Logs` 列表行严格全宽截断。
- **Settings（设置）**：承接「局域网代理（Allow LAN）」开关与局域网 IP 复制按钮；调色板采用 `5/4/3` 列响应式网格，GeoDB 与关于诊断在宽屏采用 2 列布局，选中 `Custom` 时通过 `CollapsibleSection` 平滑展开自定义 HEX 表单；异步操作钮统一带旋转加载动效。
