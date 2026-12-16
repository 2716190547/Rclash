# 发布应用更新

从 v0.2.2 开始，正式版从 GitHub Releases 获取 `Rclash-update.json`。旧客户端需要先手动安装一次。更新使用独立的 Ed25519 密钥，macOS 仍使用 ad-hoc 签名，Windows 安装器仍未做 Authenticode 签名。

## 首次配置

如果已有用于 Rclash 更新的密钥，请沿用原密钥。首次生成可在仓库外的安全目录中用 OpenSSL 3 执行以下命令。

```bash
umask 077
openssl genpkey -algorithm ED25519 -out rclash-update.pem
openssl pkey -in rclash-update.pem -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n'
echo
```

在仓库的 **Settings → Secrets and variables → Actions** 中配置两项。妥善保管私钥的离线备份，避免将私钥写入仓库、构建日志或聊天。

| 类型 | 名称 | 内容 |
| --- | --- | --- |
| Repository variable | `RCLASH_UPDATE_PUBLIC_KEY` | 第二条命令输出的 64 位十六进制公钥 |
| Repository secret | `RCLASH_UPDATE_PRIVATE_KEY` | 完整的未加密 PKCS#8 PEM，含首尾行与换行 |

客户端编译时嵌入公钥。直接切换密钥会导致已安装版本拒绝新清单，需要先用旧密钥发布支持新公钥的过渡版本。限制发布标签和工作流的写权限。

## 发布流程

1. 同步工作区版本、锁文件和变更记录。手动运行 Desktop release 仅生成安装包。没有公钥的构建仅提供 GitHub 下载入口。
2. 推送对应版本的标签时，工作流将同一公钥传给三个平台，仅发布任务的签名步骤可读取私钥。缺少公钥、私钥不匹配或附件不完整都会阻止发布。
3. [签名脚本](../scripts/sign-update.py) 对包含版本号、六个附件名、字节数和 SHA-256 的 UTF-8 JSON 字符串签名。外层 JSON 包含原始字符串 `payload` 和十六进制 `signature`。发布附件还包括覆盖安装包及清单的 `SHA256SUMS`。
4. 客户端先验证签名，只接受比当前版本高的稳定版。下载路径由客户端拼接，安装前再次检查文件摘要。Windows 便携版与 Linux 打开对应版本的下载页。

## 切换与恢复

macOS 需要可写的 `Rclash.app` 所在目录。Windows 需要默认用户安装目录及卸载器。用户点击重启后，客户端将安装包展开到同卷临时目录。Windows 使用 NSIS 的 `/S /RCLASHSTAGE` 模式，暂不改动快捷方式和卸载信息。启用 TUN 时，在旧代理运行期间预先同步受信任内核。取消授权或准备失败会终止更新。

更新助手收到回滚配置和明确的安装信号后，等待原进程退出，再将原安装移入备份目录。切换会短暂重启托管内核。新应用确认配置匹配、托管内核运行、端口可连、系统代理与 TUN 状态恢复后，助手才清理备份。外部内核由用户自行管理。

正常启动失败时助手尝试恢复原安装和偏好设置并重新启动。若系统锁定文件导致无法复原目录，助手会尝试从同级 `.rclash-update-*/previous` 启动，并保留备份。遇到断电、磁盘损坏或回滚失败时，请保留该目录，先确认代理和应用的运行状态，再处理安装文件。
