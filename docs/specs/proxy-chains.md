# 链式代理支持范围

[任务 H1–H4](v0.2.8-tasks.md) · [固定版本来源](../../scripts/release-core.py)

| 内核 | 节点字段与前置出口 | 证据与限制 |
| --- | --- | --- |
| Concord `0b9ec3d6200428f03647bda4de7a534878021aa7` | 静态 SOCKS5 节点引用 SOCKS5 或静态 select 组 | [解析与循环校验](https://github.com/concord-net/concord/blob/0b9ec3d6200428f03647bda4de7a534878021aa7/crates/config/src/profile.rs)、[节点拨号](https://github.com/concord-net/concord/blob/0b9ec3d6200428f03647bda4de7a534878021aa7/crates/proxy/src/node.rs)、[组引用样本](https://github.com/concord-net/concord/blob/0b9ec3d6200428f03647bda4de7a534878021aa7/crates/engine/src/engine/mesh_tests.rs)。隔离回放观测到 SOCKS5 中转、落地与 HTTP 目标的连接顺序 |
| Mihomo | 禁用 | 仓库未固定发行版本，历史截图中的 v1.19.34 不足以确认支持 |
| meow-rs | 禁用 | 下载跟随发行通道，暂无固定版本回放 |
| clash-rs | 禁用 | 无可核对的固定版本和协议样本 |

只向落地节点写入 `dialer-proxy`。Concord 可将组名解析为前置出口，直接写在组上的字段会被忽略。组内每个成员都必须通过检查。动态提供者、隐式成员、同名节点、原有字段冲突、回指和未知协议均拒绝。原始 YAML 保留不变。

## 隔离回放

下方路径与结果对应上表旧提交。beta.7 固定到 `fcd534e14290`，请将命令中的内核路径替换为该版对应架构的实际路径，并单独记录回放结果。

从仓库根目录执行以下命令，参数指向固定提交构建的 Concord 可执行文件。脚本只绑定 `127.0.0.1`，使用临时配置目录，不读取或修改 Rclash 当前配置。

```bash
python3 crates/rclash_backend/tests/replay/proxy_chain.py .cache/concord-prebuilt/0b9ec3d62004/concord
```

脚本启动两个本地 SOCKS5 中转、一个本地 SOCKS5 落地和 HTTP 目标，逐次切换静态 `select` 组。每个成功样本要求连接记录严格为所选中转连接落地监听器、落地连接 HTTP 目标、目标收到请求。拒绝中转的样本要求测速失败且目标没有收到请求。输出包含核心版本、固定源码提交、协议、测速结果、参与端点和纳秒时间戳，可留存为回放证据。

本次回放的三种情形均通过。两个中转样本分别记录 Hop-A → Exit → Target 和 Hop-B → Exit → Target，返回 `200`。拒绝样本只记录 Hop-B 尝试连接 Exit，控制器返回 `503`，未记录 Target。该回放验证固定 Concord 的静态 SOCKS5 拨号行为。桌面与 Rune 的交互仍需用户验收，测速 UI 显示的控制器延迟本身标注为“路径未验证”。

## 验收记录要求

在本地隔离配置中分别记录中转和落地的连接目标。使用可控 HTTP 目标，核对中转连接落地、落地连接目标、目标返回成功。切换组成员后重复，核对中转记录随选择变化。断开中转后应失败，不能回落直连。保存每次内核版本、协议、应用提交和三端时间戳。端点、配置或组选择变化时丢弃旧结果。只有控制器返回的延迟不能证明经过的路径。

H4 UI 实现将测速值单独保存在端点会话状态中。探测前后组选择快照必须一致，探测期间选择、端点、配置、测速 URL 或超时发生变化时清除结果。Concord 延迟接口未返回逐跳证明，因此 UI 始终说明路径尚未验证。上面的回放提供独立路径证据。

Rune 的桌面预览入口以外部控制器模式启动，没有提供 `ManagedHost`。共享接口已定义 `apply_chain_config`，但仓库没有生产宿主实现；因此 Rune 当前不能编辑或应用托管 Profile 的链路配置。GPUI 托管入口使用现有配置准备与运行时重载流程。
