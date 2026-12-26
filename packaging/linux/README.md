# Arch Linux 与 Nix

仓库内两份 x86_64 配方使用同一份 [v0.2.8-beta.5](https://github.com/2716190547/Rclash/releases/tag/v0.2.8-beta.5) DEB 和同一个 SHA-256，保留 Concord、GeoDB 目录、脚本运行器、桌面入口和 systemd 单元。两者都可用 `rclash` 启动。请使用包管理器升级，不要在 Nix store 中手动替换内核。

从 v0.2.8-beta.6 起，在 GitHub Release 下载与版本匹配的附件，用该版本的 `SHA256SUMS` 核对摘要。以下文件名省略了 `Rclash-<tag>-` 前缀。

| 文件 | 用法 |
| --- | --- |
| `arch-x86_64.pkg.tar.zst` | 在 Arch 上运行 `sudo pacman -U ./Rclash-<tag>-arch-x86_64.pkg.tar.zst`，将 `<tag>` 替换为下载版本。 |
| `aur.tar.gz` | 解压后进入 `rclash-bin/`，以普通用户运行 `makepkg -si`。包含匹配的 `PKGBUILD` 和 `.SRCINFO`。 |
| `nixpkgs.tar.gz` | 解压到空目录，在含 `default.nix` 的目录运行 `nix-build && ./result/bin/rclash`。也可单独导入 `packaging/nix/package.nix`。 |

## Arch Linux

使用安装了 base-devel 的普通用户，在仓库根目录执行

```sh
cd packaging/aur/rclash-bin
makepkg -si
```

包名为 `rclash-bin`，提供 `rclash`，与同名源码包冲突。安装不会自动启用特权服务。仅需远程控制或普通代理时无需启用它。提供 AUR 配方不代表 AUR 已收录。按 [AUR 提交指南](https://wiki.archlinux.org/title/AUR_submission_guidelines) 提交时在该目录运行 `makepkg --printsrcinfo > .SRCINFO`，只提交 PKGBUILD 和 .SRCINFO。

## Nix 与 NixOS

配置了 `<nixpkgs>` 的环境可以在仓库根目录运行 `nix-build`，随后运行 `./result/bin/rclash`。已有 NixOS 配置可将源码放入配置目录，按实际路径导入包定义。

```nix
{ pkgs, ... }:
let
  rclash = pkgs.callPackage ./Rclash/packaging/nix/package.nix { };
in {
  environment.systemPackages = [ rclash ];
  # 如需让 systemd 发现服务单元，可取消下一行注释。
  # systemd.packages = [ rclash ];
}
```

Nix 包通过 [autoPatchelfHook](https://github.com/NixOS/nixpkgs/blob/master/doc/hooks/autopatchelf.section.md) 配置 ELF 解释器和动态库路径，服务使用 Nix store 中的可执行文件。服务单元的发现与授权、启用是独立操作。NixOS 的特权服务、TUN 与桌面集成仍需在目标机确认。

## 后续发布

1. Rune release 在 Linux 客户端和 Concord 就绪后只构建一次 DEB。[配方生成脚本](prepare-recipes.sh)核对包名、架构和版本，把同一文件的十六进制 SHA-256 和 SRI 摘要写入临时配方。仓库内的固定版本不随发布自动改写。
2. [Linux distribution packages](../../.github/workflows/linux-packages.yml) 并行运行两个任务。Arch 由普通用户使用本次 DEB 运行 `makepkg` 并生成 `.SRCINFO`。Nix 将该 DEB 按固定摘要导入 store，在 `nixos-unstable` 下构建并确认 `bin/rclash` 可执行。两个任务均无需访问未公开的草稿，也不重编译 Rust。
3. 两个任务成功后，三份附件随桌面包一起核对和发布。若失败，保留草稿并重跑失败的任务。手动单独运行此工作流会使用仓库中已公开的固定版本，产物见 `desktop-Arch` 和 `desktop-Nix`。
4. 需要更新仓库默认版本时，从已公开版本的两份配方归档同步 `PKGBUILD`、`.SRCINFO` 和 `package.nix`，核对该版 DEB 摘要，并更新文档。Arch 的 `pkgver` 去掉预发布版本中的连字符。升级版本重置 `pkgrel`，仅修改打包时递增 `pkgrel`。

工作流仅发布项目自己的附件。维护者可将公开版本的 `PKGBUILD` 和 `.SRCINFO` 提交到 AUR 对应仓库，或将 `package.nix` 放入 nixpkgs 的 `pkgs/by-name/rc/rclash-bin/`，补充维护者信息并单独提 PR。两处上游的收录状态分别确认。

## 桌面集成

Linux 源码构建需要 GIO 开发文件，Debian / Ubuntu 对应 `libglib2.0-dev`。GNOME 系统代理还需要 `gsettings-desktop-schemas`，KDE 需要同一桌面版本的 `kreadconfig` 和 `kwriteconfig`（后缀 6 或 5）。KDE 写入成功后通过会话 D-Bus 通知 KIO。备份记录接管前的模式、地址和绕过规则，PAC URL 保持原值。旧版备份没有记录的自动代理模式无法从备份推断。

没有可用托盘宿主时，关闭主窗口会请求最小化。托盘扩展启用后可以直接使用托盘，不用重启应用。

## glibc 内存对照实验

默认沿用系统分配器参数。请在独立的 Linux 测试会话中对同一份发行构建分别使用下列三种启动方式。每轮使用独立进程，避开正在提供网络代理的实例。已有实例会触发单实例唤醒，无法修改它的启动参数。若系统设置过 `GLIBC_TUNABLES` 中的 `glibc.malloc.arena_max`，先确认它没有覆盖实验参数。

```sh
env -u MALLOC_ARENA_MAX rclash_app
env MALLOC_ARENA_MAX=2 rclash_app
env MALLOC_ARENA_MAX=4 rclash_app
```

每轮在另一个终端运行 `packaging/linux/sample-memory.sh PID > run.csv`，将 PID 替换为应用进程号。脚本每 5 秒读取该进程的内存和线程数，按 Ctrl+C 结束采样。它不会启停应用或读取订阅内容。内核进程可以单独采样。

每组重复三轮，固定桌面会话、缩放、窗口大小、订阅与流量负载。记录打开概览 15 秒、150 秒、大配置与 Diff 预览、返回概览、最小化及收起到托盘 60 秒后的 PSS 和匿名页。对比各阶段中位数、峰值 RSS、重新开窗耗时与滚动流畅性。只有在驻留内存稳定下降且交互无明显退化时再选择默认参数。
