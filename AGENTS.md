# Rclash 项目约定

**适用范围：本项目所有代理（规划、审查、执行）。开始任务前先读本文件。**

## 严禁中断用户代理（血泪教训）

- **本机网络高度依赖 `Rclash` 常驻，任何任务中严禁长时间断开或遗留未启动的代理。**
- 严禁在交互式构建/重启流程中传入 `--no-launch`，也不要先退出 `Rclash` 再去编译、测试、下载或等待人工操作。
- 必须始终在**保持旧代理持续在线**的前提下完成编译、测试、依赖下载与受信任目录二进制同步（例如先在代理在线时同步新内核到 `/Library/Application Support/Rclash/service/bin/`），全部就绪后再通过 `./packaging/build-macos.sh --install --no-dmg` 或原子化重启完成秒级无缝切换。
- 任何需要 macOS 管理员授权弹窗的操作，不得在已停止代理的空窗期发起，避免等待确认期间全机断网。
- 每次修改、切换内核或测试结束后，**必须实测确认** `Rclash` 正在运行且代理端口连通。

## 本地修改后自动退出、安装并重启（macOS）

- 每次完成代码修改并验证通过后，自动优雅退出正在运行的 `Rclash` 应用（无需请用户手动退出），重新构建安装到 `/Applications/Rclash.app`，并在安装完成后**自动重启** `/Applications/Rclash.app`，做到无缝衔接。
- 标准执行命令：

```bash
./packaging/build-macos.sh --install --no-dmg
```

- `packaging/build-macos.sh --install --no-dmg` 已内置优雅退出（`osascript` 优先等待退出，超时再兜底）、替换安装到 `/Applications/Rclash.app` 与自动 `open -a /Applications/Rclash.app` 重启流程，直接运行即可；除非自动化 CI 明确要求，禁止传入 `--no-launch`。
- 构建、安装或重启失败时不得报告完成。

## UI 与组件规范

- 界面设计与尺寸、色彩 token 统一遵循 `docs/design/design-system.md` 与 `crates/rclash_app/src/tokens.rs`。
- 新增或修改 UI 组件时，优先复用 `crates/rclash_app/src/views/components.rs`、`motion.rs`、`slide_thumb.rs` 与 `tooltip.rs` 中的共享组件与动效，避免手写重复样式或硬编码尺寸。

## 纯 UI 修改跳过测试

- 若本次修改**仅涉及 UI 层**（视图布局、样式、文案、图标、动效、设计文档，未改动核心状态机、后端、服务进程或配置解析逻辑），**无需运行 `cargo test`**，直接通过 `cargo check --all-targets`（或 `cargo check`）与 `./packaging/build-macos.sh --install --no-dmg` 编译安装并验证即可。
