# Arch Linux / AUR 打包

两个包，二选一：

| 包名 | 来源 | 构建时间 | 建议 |
| --- | --- | --- | --- |
| `rclash-bin` | GitHub Releases 的 `linux-x86_64.tar.gz` | 秒级 | **推荐**，与官方发行包逐字节一致 |
| `rclash-git` | 源码（`git+https://github.com/2716190547/Rclash.git`） | 15–25 分钟 | 想跟进未发布改动时用 |

两者互相 `conflicts`，都 `provides=('rclash')`。没有 `replaces`：此前不存在同名包，不需要迁移。

## 安装布局

与上游 DEB（`packaging/build-linux.sh`）保持一致：

```
/usr/lib/rclash/rclash_app                     # 真正的可执行文件
/usr/lib/rclash/rclash_script_runner
/usr/lib/rclash/rclash_service                 # TUN / 崩溃恢复用的特权 helper
/usr/lib/rclash/sidecar/concord                # 内置内核
/usr/lib/rclash/LICENSE-MIT
/usr/lib/rclash/LICENSE-APACHE
/usr/lib/rclash/Anton-OFL.txt
/usr/lib/rclash/Concord-LICENSE
/usr/lib/rclash/Concord-THIRD_PARTY_NOTICES.md
/usr/lib/rclash/geodb -> ../../share/rclash/geodb
/usr/lib/systemd/system/rclash-service.service # 特权 helper 的 systemd unit（vendor unit）
/usr/bin/rclash_app -> ../lib/rclash/rclash_app
/usr/share/applications/rclash.desktop
/usr/share/icons/hicolor/{512x512,scalable}/...
/usr/share/rclash/geodb/                       # 空目录，GeoDB 的落点
/usr/share/licenses/<pkg>/                     # 上面那套许可证的副本
```

helper 与 sidecar 不放 `$PATH`：`crates/rclash_backend/src/core_supervisor.rs` 是从
`rclash_app` 所在目录向上逐级找 `sidecar/<bin>` 的，helper 也按可执行文件相对路径启动，
所以必须和 `rclash_app` 同级。

上游 tarball 里可执行文件在 `usr/bin/`，包统一搬到 `/usr/lib/rclash/`（与 deb 相同），
因此 geodb 软链按 deb 放在 `/usr/lib/rclash/geodb`。`discover_bundled_geodb_dir()`
沿可执行文件的祖先目录找 `geodb`，`Path::is_dir()` 会跟随软链，所以
`/usr/share/rclash/geodb/` 里的文件能被发现。该目录当前是空的：GeoDB 在首次启动或
用户手动更新时才下载到用户目录。

## v0.2.8-beta.2 的 Linux 布局变化

- systemd unit 从 `usr/lib/rclash/rclash-service.service` 移到
  `usr/lib/systemd/system/rclash-service.service`，`ExecStart` 已经是
  `/usr/lib/rclash/rclash_service --socket /var/run/rclash-service.sock`。
  v0.2.7 的 unit 是 release runner 生成的，`ExecStart` 指向
  `/home/runner/work/Rclash/...`，旧 PKGBUILD 必须 sed 重写；现在 `rclash-bin`
  原样安装并 `grep -q` 校验。
- 新增 `usr/bin/geodb -> ../share/rclash/geodb`、`usr/bin/LICENSE-{MIT,APACHE}`。
- `rclash.desktop` 的 `StartupWMClass` 从 `rclash_app` 改成 `rclash`。`rclash-git`
  直接用仓库里的 `packaging/linux/rclash.desktop`，不要再用旧副本。
- `rclash-git` 仍要 sed：源码构建的 `rclash_service --print-install-unit` 用
  `current_exe()` 渲染 unit，`ExecStart` 是 `target/release/...`；变的只是产物路径
  （`/usr/lib/systemd/system/`），重写逻辑不变。

## `pkgver` 与上游 tag 的换算（重要）

pacman 不允许 `pkgver` 里出现 `-`，而上游 tag 带 `-`，所以 PKGBUILD 里拆成两个变量：

| 项目 | 本版本取值 |
| --- | --- |
| 上游 tag | `v0.2.8-beta.2` |
| `_tag`（`source=()` 用） | `v0.2.8-beta.2` |
| `pkgver` | `0.2.8beta2` |
| 包文件名 | `rclash-bin-0.2.8beta2-1-x86_64.pkg.tar.zst` |

**两处必须一起改**：`pkgver=` 与 `_tag=`。`source=()` 的 URL（release tarball、
LICENSE raw 链接）全部引用 `${_tag}`，漏改会下载或校验失败。

beta 后缀**必须紧贴版本号**，不要写成 `0.2.8_beta.2` 或 `0.2.8.beta.2`：

```
vercmp 0.2.8beta2     0.2.8  → -1   # 正确：将来 0.2.8 正式版能正常升级
vercmp 0.2.8_beta.2   0.2.8  →  1   # 错误：beta 反而被判得比正式版新，必须补 epoch
vercmp 0.2.8.beta.2   0.2.8  →  1   # 同上
```

## 正式版发布后怎么切

1. `pkgver=0.2.8`，`_tag='v0.2.8'`（不需要 `epoch`，因为上式已经保证 beta < 正式版）
2. 用 Releases 的 `SHA256SUMS` 更新 tar.gz 的 `sha256sums`；两个 LICENSE raw 链接
   若未变则校验值不变，但仍要重跑一次确认
3. `makepkg --printsrcinfo > .SRCINFO`
4. `makepkg -f` 出包确认，再提交 AUR

## 本地安装

```bash
cd packaging/arch/rclash-bin
makepkg -si

# 或先只出包、看清内容：
makepkg -f
bsdtar -tvf rclash-bin-*.pkg.tar.zst
```

## 发布到 AUR

首次：

```bash
# 1. 确认 AUR 上没有同名包
git clone ssh://aur@aur.archlinux.org/rclash-bin.git
cp packaging/arch/rclash-bin/{PKGBUILD,.SRCINFO,rclash-bin.install} rclash-bin/
cd rclash-bin && git add PKGBUILD .SRCINFO rclash-bin.install
git commit -m "Initial import: rclash-bin 0.2.8_beta.2-1" && git push
```

`rclash-git` 同理（`rclash-git.install`）。

## 每次发版要改什么

`rclash-bin`：

1. `pkgver` 与 `_tag` 一起改（见上面的换算）
2. 用 Releases 里的 `SHA256SUMS` 更新 tar.gz 的 `sha256sums`
3. `makepkg --printsrcinfo > .SRCINFO`
4. `makepkg -f` 确认还能出包，再提交

命令参考：

```bash
curl -fsSL https://github.com/2716190547/Rclash/releases/download/v0.2.8-beta.2/SHA256SUMS
```

`rclash-git` 无需改版本号：`pkgver()` 用 `git describe` 自动生成
（例：`0.2.8.beta.1.2.gd5fd62b`）。只有 `_concord_rev` / `_concord_sha256`
需要在上游升级内核时同步——从 `scripts/release-core.py` 里抄 `REV` 与 `SHA256`。
上游改动 Linux 安装布局时，两个 PKGBUILD 的 `package()` 要一起过一遍。

## 已知行为与限制

- **`options=('!lto')` 不能去掉**。makepkg 的全局 `-flto` 会和 `ring` 的预编译静态库
  冲突，最终链接报 `undefined symbol: ring_core_0_17_14__OPENSSL_cpuid_setup`。
  上游 release profile 本身就是 thin LTO，去掉 makepkg 的 LTO 不影响优化。
- **`rclash-bin` 用 `options=('!strip' '!debug')`**：tar.gz 里的二进制已经 strip，
  重新 strip 没意义，也不应该对 release 产物生成 debug 包。
- **`rclash-git` 的 `build()` 完全离线**：`prepare()` 里用 `cargo vendor` 把主程序和
  Concord 两套依赖各引一份（约 2.1 GB 源码树），并把 Concord 源码 tarball 与它内嵌的
  CA bundle（`cacert-2026-09-25.pem`）都放进 `source=()` 校验。这两个 `sha256`
  就是 `scripts/release-core.py` 里写死的那一对。vendor 阶段需要网络（包括 Cargo.lock
  里的 git 依赖），后续编译不需要。
- **`rclash-git` 需要 `go >= 1.27.3`**：Concord 的 `crates/tsnet` 用 Go 编译 Tailscale
  的 c-shared 库，`CONCORD_TSNET_REQUIRED=1` 时缺少 Go 会直接失败。`go.mod` pin 的
  是 1.27.3；PATH 上的 Go 更新时 PKGBUILD 会在 `prepare()` 里改写 pin 并 warning。
- **`rclash-git` 要求 `rust >= 1.100`**：`rust-toolchain.toml` 固定 1.100.0，`gpui-pre`
  用到当时还不稳定的 std API（如 `drop_guard`），低于该版本会直接编译失败。
  当前 Arch 仓库是 `rust 1:1.100.1-1`，满足要求；若你的发行版更旧，用 rustup 装
  `1.100.0`（`rustup toolchain install 1.100.0 --profile minimal --component rustfmt`）
  并确保 `cargo` 解析到它即可，PKGBUILD 本身调用的是 PATH 上的 `cargo`。
- **systemd unit 是 vendor unit**：位于 `/usr/lib/systemd/system/`，不要直接改；要改
  行为用 drop-in（`/etc/systemd/system/rclash-service.service.d/override.conf`）。
  `systemctl enable --now rclash-service` 需要 root；只有 TUN 模式才必须启用，
  普通代理模式不需要。（Rclash 自己也可能往 `/etc/systemd/system/` 装一份同名 unit，
  那是应用内安装流程，与包无关。）
- **`namcap` 的告警是预期的**（若已安装），两条值得解释：
  - `Directory (usr/share/rclash/geodb) is empty`：上游 DEB 也带这个空目录，运行时
    才往里下载 GeoDB；保留是为了与官方发行包布局一致。
  - `Dependency included, but may not be needed ('gtk3' | 'wayland' | 'vulkan-icd-loader' ...)`：
    这些库是 `dlopen` 或 Vulkan loader 运行时加载的，`namcap` 静态扫描看不到引用。
    **不要**按提示删掉，否则第一次启动会白屏或直接退出。
- 首次启动会往用户缓存目录下载内核 / GeoDB，包本身不含数据文件。

## 本机验证记录（Arch x86_64, 2026-12-24）

- `rclash-bin`：`makepkg -f --nodeps` 成功 → `rclash-bin-0.2.8beta2-1-x86_64.pkg.tar.zst`
  （36.9 MB）；包内 unit 在 `usr/lib/systemd/system/`、`ExecStart` 指向
  `/usr/lib/rclash/rclash_service`；`usr/bin/rclash_app` 与 `usr/lib/rclash/geodb`
  软链正确；解包后 `rclash_service --print-install-unit` 正常，
  `ldd usr/lib/rclash/rclash_app | grep "not found"` 为 0 条。
- `rclash-git`：`makepkg -f --nodeps --noextract` 成功 → `rclash-git-0.2.8.beta.1.2.gd5fd62b-1-x86_64.pkg.tar.zst`
（34.9 MB）；包内 unit 在 `usr/lib/systemd/system/`、`ExecStart` 指向
`/usr/lib/rclash/rclash_service`，`usr/lib/rclash/geodb` 软链正确。
**注意**：本地验证用的是当时的浅克隆（`git describe` = `0.2.8.beta.1.2.gd5fd62b`），
所以包里 `rclash.desktop` 还是旧值 `StartupWMClass=rclash_app`；真正的 AUR 构建会从
`git+https://…/Rclash.git` 拉最新 main，届时用的是仓库里已更新的 `rclash.desktop`
（`StartupWMClass=rclash`）。
- LICENSE 与 tar.gz 的 `sha256sums` 已与 Releases 的 `SHA256SUMS`、仓库根目录文件
  交叉核对。
- 本机未安装 `namcap`，本轮没有跑。
