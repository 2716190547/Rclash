# 节点选择回放

以 `d5fd62b` 的 `AppStore::select_proxy` 为基线。下表旧行为来自代码路径，未在正式代理上重放。每个场景从新启动的 A 开始，初始「常用代理」为香港 01，B 为东京 02。比较窗口选中项、脚本输出的 PUT 与 GET、临时目录中 preferences.toml 的 selected_proxies。退出即删除目录。

| 操作 | 旧版可见结果和偏好 | 内核结果 |
| --- | --- | --- |
| 东京 02 | 立即选中并保存东京 | 350 ms 后成功 |
| 法兰克福 06 | 已选中并保存法兰克福，随后报错 | 503，仍为香港 |
| 新加坡 03 后立即点东京 02 | 显示并保存东京，两次并发写 | 慢请求最后完成，变成新加坡 |
| 新加坡 03 后立即切 B | B 显示东京，偏好已写新加坡，旧回调仍可能刷新出口 | A 切新加坡，B 无写入 |

运行器 `crates/rclash_app/tests/ui_seams/selection_preview.py` 使用 fake_mihomo 的 HTTP 处理器，两个回环随机端口各自保存状态。流媒体组可以并行操作。另备本地 subscription.yaml、override.yaml 与每端点 GET /connections 的 1 万条合成连接。使用 Python 3.9+，参数为预览程序路径，末尾自动附加两个 CoreEndpoint 的 JSON 数组。所有地址均为回环或 .invalid。

## S2 目标行为

- 点击东京后保留香港的选中态，东京显示等待，成功后才写入东京。
- 点击法兰克福后报错，额外读取一次 /proxies，只合并该分组的实际选择，不写失败项。若读取也失败，保留上次确认的选择。
- 新加坡与东京按顺序写入。每组最多一个在途请求，更多点击只保留最新目标，不同组互不阻塞。中间成功也属于已生效选择，最终显示并保存东京。
- 切到 B 后不接收 A 的旧结果，不写偏好、不触发出口刷新。旧请求若已抵达 A 仍可能生效，返回 A 时重新读取。

## 在桌面重放

在仓库根目录构建。每条 Python 命令打开一个独立的预览，使用相同的初始数据和延迟。可分别在两个终端运行。macOS 运行器在临时目录中创建独立的应用包，关窗后清理，无需替换正式版。预览只连接脚本提供的控制器。GPUI 使用原有代理视图，Rune 同时展示两个分组。

```bash
cargo build --locked -p rclash_rune -p rclash_app --bins
cargo build --locked -p rclash_app --example selection_preview
python3 -B crates/rclash_app/tests/ui_seams/selection_preview.py target/debug/rclash_rune
python3 -B crates/rclash_app/tests/ui_seams/selection_preview.py target/debug/examples/selection_preview
```

## 2026-12-22 macOS arm64 回放记录

本机使用项目工具链、已有 Cargo 缓存和 Rune 提交 `4434ae9f6e82bdee833be66cec7bae3db52e33b3` 构建 dev 产物。B1 样本为 `fa71f3c`，共享状态提取为 `0369243`，确认逻辑为 `9270c83`，Rune 入口为 `c2e2303`，错误与快照处理为 `f9368a0`，双界面为 `61ff8d1`。

首轮在每个窗口内依次执行以下四步，步骤间等待结果。两个窗口启动时各读取一次 A 的 /proxies。表中请求数为每一步相对上一步新增的数量。

| 操作 | 每个窗口的请求 | GPUI 与 Rune 的结果 |
| --- | --- | --- |
| 点击东京 02 | A 1 PUT | 选中东京，偏好写入东京 |
| 点击法兰克福 06 | A 1 PUT、1 GET | 显示 503，仍选中东京，未写入失败节点 |
| 点击新加坡 03，2 秒内再点东京 02 | A 2 PUT | 请求依次发往新加坡和东京，最终选中并保存东京 |
| 再点新加坡 03，2 秒内切到端点 B | A 1 PUT、B 1 GET | B 显示东京与洛杉矶，A 的旧请求未覆盖 B，偏好仍为东京 |

两边各计 5 次 PUT、3 次 GET。关窗前对比两份临时 preferences.toml，文件逐字节一致。修正重绘图标、错误文案与失效快照处理后，重新构建两端并再次回放前三步。最终版的跨端点步骤未重复完成。模拟窗口不触发正式版的系统接管和出口探测。正式版进程持续运行，127.0.0.1:7897 通过 TCP 连接确认。

本次未运行自动化测试，未做空缓存构建、正式安装、升级回退或移动设备验证。订阅、覆写和大连接样本供后续任务使用。
