# 节点选择回放

以 `d5fd62b` 的 `AppStore::select_proxy` 为基线。下表旧行为来自代码路径，未在正式代理上重放。每个场景从新启动的 A 开始，初始「默认代理」为香港 01，B 为东京 02。比较窗口选中项、脚本输出的 PUT 与 GET、临时目录中 preferences.toml 的 selected_proxies。退出即删除目录。

| 操作 | 旧版可见结果和偏好 | 内核结果 |
| --- | --- | --- |
| 东京 02 | 立即选中并保存东京 | 350 ms 后成功 |
| 法兰克福 06 | 已选中并保存法兰克福，随后报错 | 503，仍为香港 |
| 新加坡 03 后立即点东京 02 | 显示并保存东京，两次并发写 | 慢请求最后完成，变成新加坡 |
| 新加坡 03 后立即切 B | B 显示东京，偏好已写新加坡，旧回调仍可能刷新出口 | A 切新加坡，B 无写入 |

运行器 `crates/rclash_app/tests/ui_seams/selection_preview.py` 使用 fake_mihomo 的 HTTP 处理器，两个回环随机端口各自保存状态。流媒体组可以并行操作。另备本地 subscription.yaml、override.yaml 与每端点 GET /connections 的 1 万条合成连接。使用 Python 3.9+，参数为预览程序的绝对路径，末尾自动附加两个 CoreEndpoint 的 JSON 数组。所有地址均为回环或 .invalid。
