# Rclash

使用 Rust + GPUI 的桌面代理客户端，提供配置管理、节点切换、连接与流量查看。应用、后端、核心模型、脚本运行器与系统服务位于 crates/。

## 开发与打包

工具链由 rust-toolchain.toml 固定。运行 `cargo check --locked --workspace --all-targets` 与 `cargo test --locked --workspace`。界面遵循 [设计规范](docs/design/design-system.md)。

| 平台 | 打包命令 | 产物 |
| --- | --- | --- |
| macOS arm64 | `./packaging/build-macos.sh` | DMG |
| Linux x86_64 | `./packaging/build-linux.sh` | tar.gz，解压后运行 Rclash.AppDir/usr/bin/rclash_app |
| Windows x86_64 | `./packaging/build-windows.ps1` | ZIP，解压后运行 rclash_app.exe |

本机 macOS 更新使用 `./packaging/build-macos.sh --install --no-dmg`。所有平台仅打包 [Concord b7828ab](https://github.com/concord-net/concord/tree/b7828ab388e230a3cb85219d937a35a52be93cb7)。首次构建由 scripts/release-core.py 校验源码 SHA-256 并锁定依赖。新安装默认选择 Concord，已保存的引擎选择保持不变。需要 Mihomo、meow-rs 或 clash-rs 时，在设置中选中相应内核和非自定义渠道，点击「下载 / 更新内核」。自定义渠道可指定已有二进制文件。CI 包不附 GeoDB。Windows 尚未接入服务宿主。macOS 未公证，Windows 未签名。

## 版本与发布

以根 Cargo.toml 的 workspace.package.version 为准。修复递增 PATCH，新增功能递增 MINOR，稳定版不兼容变更递增 MAJOR。同步 Cargo.lock 与 CHANGELOG.md 后提交。手动运行 Desktop release 仅生成三平台测试包。确认后执行下列命令，标签与清单不符将中止，全部成功才生成 GitHub 预发布和 SHA256SUMS。已发布标签不重用。

```sh
tag="v$(scripts/version.sh)"
git tag -a "$tag" -m "Rclash $tag"
git push origin "$tag"
```

## Mark UI

[mark-ui](https://github.com/2716190547/mark-ui) 以独立版本维护。vendor/mark-ui 保存 v0.1.0 的 Cargo.toml、src 和许可证，保证私有 CI 的单仓构建。升级时从对应标签同步这些文件，调整 rclash_app 的精确版本并更新锁文件。应用的 ThemeColors 负责语义色映射，代理业务留在应用层。
