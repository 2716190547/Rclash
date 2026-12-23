# 链式代理支持范围

[任务 H1–H4](v0.2.8-tasks.md) · [固定版本来源](../../scripts/release-core.py)

| 内核 | 节点字段与前置出口 | 证据与限制 |
| --- | --- | --- |
| Concord `0b9ec3d6200428f03647bda4de7a534878021aa7` | 静态 SOCKS5 节点引用 SOCKS5 或静态 select 组 | [解析与循环校验](https://github.com/concord-net/concord/blob/0b9ec3d6200428f03647bda4de7a534878021aa7/crates/config/src/profile.rs)、[节点拨号](https://github.com/concord-net/concord/blob/0b9ec3d6200428f03647bda4de7a534878021aa7/crates/proxy/src/node.rs)、[组引用样本](https://github.com/concord-net/concord/blob/0b9ec3d6200428f03647bda4de7a534878021aa7/crates/engine/src/engine/mesh_tests.rs)。仅源码依据，尚未观测流量 |
| Mihomo | 禁用 | 仓库未固定发行版本，历史截图中的 v1.19.34 不足以确认支持 |
| meow-rs | 禁用 | 下载跟随发行通道，暂无固定版本回放 |
| clash-rs | 禁用 | 无可核对的固定版本和协议样本 |

只向落地节点写入 `dialer-proxy`。Concord 可将组名解析为前置出口，直接写在组上的字段会被忽略。组内每个成员都必须通过检查。动态提供者、隐式成员、同名节点、原有字段冲突、回指和未知协议均拒绝。原始 YAML 保留不变。

## 验收记录要求

在本地隔离配置中分别记录中转和落地的连接目标。使用可控 HTTP 目标，核对中转连接落地、落地连接目标、目标返回成功。切换组成员后重复，核对中转记录随选择变化。断开中转后应失败，不能回落直连。保存每次内核版本、协议、应用提交和三端时间戳。端点、配置或组选择变化时丢弃旧结果。只有控制器返回的延迟不能证明经过的路径。
