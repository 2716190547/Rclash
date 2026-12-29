# Rclash 项目约定

**适用范围：本项目所有代理（规划、审查、执行）。开始任务前先读本文件。**

## 修改与提交

- 每次修改完成后，按主题整理本次任务的改动并提交到本地 Git 仓库。仅在用户明确要求时推送远端。
- 新增或修改 `crates/` 下的 Rust 代码时，遵循项目工具链的 `rustfmt` 格式。使用 `cargo fmt -p <包名>` 格式化涉及的包，避免连带修改 `vendor/mark-ui`。
- 完成修改后由用户自行检查。除非用户明确要求，不主动运行 `cargo check`、`cargo test` 或其他额外检查，不打开预览、截图或操作界面验收。

## 严禁中断用户代理（血泪教训）

- **本机网络高度依赖 `Rclash` 常驻，任何任务中严禁长时间断开或遗留未启动的代理。**
- 严禁在交互式构建/重启流程中传入 `--no-launch`，也不要先退出 `Rclash` 再去编译、测试、下载或等待人工操作。
- 必须始终在**保持旧代理持续在线**的前提下完成编译、测试、依赖下载与受信任目录二进制同步（例如先在代理在线时同步新内核到 `/Library/Application Support/Rclash/service/bin/`），全部就绪后再通过 `./packaging/build-macos.sh --install --no-dmg` 或原子化重启完成秒级无缝切换。
- 任何需要 macOS 管理员授权弹窗的操作，不得在已停止代理的空窗期发起，避免等待确认期间全机断网。
- 重启应用、切换内核或执行可能影响代理的操作后，**必须实测确认** `Rclash` 正在运行且代理端口连通。

## 按需构建与安装（macOS）

- 仅当改动需要在本机应用生效或用户明确要求时，才重新构建、安装并重启。仅修改文档、网站、CI、发布流程或其他平台代码时，默认跳过。
- 需要安装时，保持旧代理在线，直接运行以下命令，由脚本自动替换并重启应用。

```bash
./packaging/build-macos.sh --install --no-dmg
```

- 构建、安装、重启或代理恢复失败时及时处理并如实说明，不得报告完成。

## 正式版与 Beta 发布

- 每次正式版和 Beta 都要从同一提交一起发布 macOS、Windows、Linux、Android、iOS 和 Web。同步工作区版本、锁文件、Android `versionName` 和更新记录，每版递增 `versionCode`，iOS 复用该构建号。
- 按[发布流程](docs/release-updates.md)从已推送且干净的 `main` 运行 `./scripts/release-macos.sh --parallel`。本机打包 macOS 双架构、iOS 真机与模拟器和 Web，下载云端 Android 产物后在本机签名，一并上传到 GitHub 草稿。Windows 和 Linux 由 Rune release 同时构建，发布时复用同一提交的产物。常规 CI 的 macOS runner 排队不阻塞发布。
- 核对 8 份桌面包、3 份 Linux 分发附件、Android APK、iOS 真机 IPA、iOS 模拟器 ZIP、Web ZIP、`Rclash-update.json` 和 `SHA256SUMS`。共 17 份上传附件，加 GitHub 自动生成的 2 份源码归档共 19 项。缺包不得发布。签名清单包含 8 份桌面包、2 份移动真机包和 `mobile_build`。
- 跟进最终签名和发布任务。正式版另需确认 Gitee 同步全部 17 份附件、官网部署成功。Beta 标记为 Pre-release，跳过镜像和官网部署。

## UI 与组件规范

- 界面设计与尺寸、色彩 token 统一遵循 `docs/design/design-system.md` 与 `crates/rclash_app/src/tokens.rs`。
- 新增或修改 UI 组件时，优先复用 `vendor/mark-ui`（上游 `MarkUI` 仓库，经 `views::{motion, slide_thumb, tooltip}` 与 `views::components` 重导出）及 `crates/rclash_app/src/views/components.rs` 中的共享组件与动效，避免手写重复样式或硬编码尺寸；改动共享基座时同步维护 `MarkUI` 仓库。

