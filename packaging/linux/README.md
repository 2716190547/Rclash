# Arch Linux 与 Nix

两份 x86_64 配方使用同一份 [v0.2.8-beta.5](https://github.com/2716190547/Rclash/releases/tag/v0.2.8-beta.5) DEB 和同一个 SHA-256，保留 Concord、GeoDB 目录、脚本运行器、桌面入口和 systemd 单元。两者都可用 `rclash` 启动。请使用包管理器升级，不要在 Nix store 中手动替换内核。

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

## 维护

新版本公开后，使用发布附件 SHA256SUMS 中对应 DEB 的摘要更新 PKGBUILD 的 `_version`、`sha256sums` 和 Nix 的 `version`、`hash`。可用 `nix hash convert --hash-algo sha256 --to sri "$hex"` 转换同一个摘要。Arch 的 pkgver 去掉预发布版本中的连字符。升级版本重置 pkgrel，仅修改打包时递增 pkgrel。

在 GitHub Actions 手动运行 Linux distribution packages 可生成 Arch 包及 .SRCINFO，并使用 nixos-unstable 构建 Nix 包。此流程不向 AUR 或 nixpkgs 提交变更。
