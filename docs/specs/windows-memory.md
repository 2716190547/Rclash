# Windows 客户端内存复测

概览的「应用内存」[优先读取当前进程的私有工作集](../../crates/rclash_backend/src/telemetry.rs)。Windows 10 / 11 22H2 安装 2023 年 9 月累积更新后支持 [`PROCESS_MEMORY_COUNTERS_EX2`](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2) 的 `PrivateWorkingSetSize`。系统不支持或未返回私有工作集时，回退到含共享驻留页的 `WorkingSetSize`。两种查询都失败时显示「—」。

概览可见时每秒采样一次，未连接内核时也会刷新。悬停数值查看指标、PID 和保留一位小数的 MB 数值。对照任务管理器「详细信息」中相同 PID 的「内存（专用工作集）」列，回退时对照「工作集（内存）」列。刷新时刻与舍入可能造成小幅差异。

「内核内存」来自内核上报的 `/memory` 或连接快照，可能对应远程端点。Concord、服务进程、Private Bytes 和独占显存分别记录，避免将分配容量、提交量和驻留量相加。

## 从 beta.7 到 Rune 6e57ad7

- [描述符堆](https://github.com/anomalyco/rune/pull/10274) 由固定 1,000,000 项改为按设备请求创建。Rune 宿主最多请求 32,768 项，后端上限为 65,536 项。按 RX 9060 XT 样本推算的 32 B/项，单个堆从 30.52 MiB 降至最多 1 MiB。实际工作集变化取决于驱动与驻留情况。
- [上传环](https://github.com/anomalyco/rune/pull/11449) 从 256 KiB 起步，单块最多 2 MiB，超过 1 MiB 的写入走临时分配。空闲回收池由最多四个 4 MiB 块改为最多两块。持续绘制约 30 秒触发软回收，最多保留一个 256 KiB 空闲块。停止绘制约 2 秒或窗口不可见时，完整回收清空空闲池。[回收流程](https://github.com/anomalyco/rune/pull/11301) 等待相应 GPU fence 完成才复用或释放上传资源，并释放三类 DEFAULT 堆中的空块。独显上的 DEFAULT 堆节省量不能直接折算成进程工作集。
- [窗口生命周期](../../crates/rclash_rune/src/native.rs) 在 Windows 上最小化 10 秒后请求释放 GPU，恢复时重建。有托盘时关闭窗口会释放表面，其他窗口仍共享设备时 Rune 可保留渲染器。驱动模块仍在进程内不代表设备仍被持有。关闭到托盘和静默启动约 1 秒后、最小化约 11 秒后，若窗口仍隐藏或最小化，后台线程通过 [HeapOptimizeResources](https://learn.microsoft.com/en-us/windows/win32/api/heapapi/nf-heapapi-heapsetinformation) 请求 Windows 回收可释放的堆缓存。关窗时不再强制换出工作集，系统内存告警时仍可整理工作集。实际回收量取决于堆实现和分配状态。

## 打开窗口时的分配

以下数值来自代码中的分配参数。实际工作集变化需要在同一台 Windows 设备上测量。

- [窗口](../../crates/rclash_rune/src/native.rs)在 Windows 上设置 `frame_latency(1)`，DX12 交换链从三张缓冲减到两张。默认 1100 × 800 逻辑像素、SDR 每像素 4 字节时，少一张缓冲对应约 3.36 MiB（100% 缩放）或 7.55 MiB（150% 缩放）的像素数据。用 PIX 核对交换链，同时观察长列表滚动和拖动窗口时的帧间隔。
- Windows 上优先用 `Consolas` 显示辅助数字和代码，缺少字体时保留 Rune 的 `ui-monospace`。用 VMMap 比较首次打开概览、显示带国旗的节点和打开 YAML 后的字体映射驻留页。[节点图标索引](../../crates/rclash_rune/build.rs)在构建时生成，首次显示图标时无需遍历所有 SVG。
- Rune 的空闲工作线程可在约 10 秒后全部退出。[Windows 清单](../../packaging/windows/rclash.manifest)在[支持的系统](https://learn.microsoft.com/en-us/windows/win32/sbscs/application-manifests#heaptype)上启用 Segment Heap。比较开窗峰值、15 秒和 150 秒时的私有工作集及提交量，区分启动分配和持续占用。
- [概览订阅](../../crates/rclash_backend/src/transport.rs)的两个 WebSocket 读取缓冲各从 128 KiB 减至 4 KiB，合计少预留 248 KiB，大帧仍可扩容。[代理快照](../../crates/rclash_core/src/models.rs)中的相同有序候选列表共用一份，托盘随快照更新引用。可用多个策略组复用同一订阅的配置对照首次开窗和托盘重开。

## Windows 本机诊断

- 配置目录的 `window-memory.txt` 保存当前进程最近 32 条窗口事件，按字节记录工作集、私有工作集、私有提交量和进程生存期峰值。0 表示对应字段不可用。每次状态改变重新计时，稳定 30 秒再记录一次。对照 `ui_start`、`silent`、`open`、`ready`、`tray_close`、`hidden` 和 `visible`。启动计时从进入客户端 UI 开始，已完成代理恢复。`ready` 是 Rune 发出的就绪信号，不能据此判断显示器实际呈现时刻。进程峰值不会在重开时清零。
- 每次重建原生窗口都可能触发 `on_ready`。订阅、客户端和内核的更新循环只在初始化时启动一次。GeoDB 文件状态在进入内核设置时读取，外部配置目录在首次使用导入入口时探测。启动本机代理所需的覆写校验继续在恢复代理的过程中完成。
- Windows 的 `panic-diagnostic.txt` 在 UI 线程发生 panic 时补充最后绘制的页面与最多 48 个主程序调用点偏移，排除其他模块、完整路径、元素键和 panic 内容。最后绘制的页面只能作为线索。偏移已减去加载基址并回退一个字节，指向调用指令内部。
- 用同一次 Windows 打包任务的 `binaries-Windows-client` 中的 `rclash_rune.exe` 和 `symbols-Windows-client` 中的 `rclash_rune.pdb`，将两个文件放在同一目录。符号单独保留 14 天，不会进入安装包。核对 EXE 与崩溃设备上的 `rclash_app.exe` 是否匹配，再把报告的 `exe_call_rvas=` 后面的地址传给 `llvm-symbolizer --relative-address --inlines --obj=rclash_rune.exe`。不同构建即使版本号一致也不能混用符号。缺少地址的旧报告无法事后补栈。
- 当前锁定的 Rune 在 Windows 编译 DX12 后端，Vulkan 仅供 Linux 和 Android 使用。Windows 不支持直接切换这两种后端做对照。Rune 的 `desktop-shell` 也依赖 `uber-shaders`，仅删除应用显式声明的同名 feature 仍会启用它。

## 同机对照

1. 用相同驱动、窗口像素尺寸、DPI、界面缩放、配置和负载分别运行两个 release 构建。记录启动后 150 秒的概览、连续切页后、停止交互 5 秒、最小化 35 秒、恢复、关闭到托盘及重开后的读数。概览有持续更新，另选无更新的静态页面测试空闲回收。重复三轮，检查是否逐轮增长、黑屏或卡顿。
2. 对照 RX 9060 XT 驱动 `32.0.32031.5009` 上的 beta.7 样本，先确认原 30.52 MiB 写合并区是否消失。用 WPR 从启动前采集 VirtualAlloc 和 GPU 活动，在 WPA 按 PID、时间和分配栈关联，再用 PIX 核对描述符堆、上传缓冲和交换链的创建与释放。跨进程不要按绝对地址匹配。
3. 其余 27.50 和 27.13 MiB 写合并区按 AllocationBase 汇总，后者含多个区域。两者均超过旧上传环单个设备的 **16 MiB 空闲池** 上限。另查在途和大块上传、rune-staging 的 MAP_WRITE 缓冲以及驱动分配。改变窗口像素面积再对照交换链资源。仅凭页属性与大小无法确定归属。
4. 对 13.9 和 7.7 MiB 普通私有区，用 VMMap 区分堆段和独立提交。若为堆段，在测试机单独采集应用的 Heap 跟踪，用匹配构建的符号按存活分配栈对比，区分字体、图集、驱动和应用缓存。采集开销会影响读数，基线另测。
