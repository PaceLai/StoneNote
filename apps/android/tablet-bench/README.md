# Android Tablet Bench 0.0.2

独立实验应用，包名 `com.pacelai.stonenote.bench`，最低 Android 17（API 37）。目标为横屏 OPPO Pad Mini 通过 USB 连接 Wacom CTK-6120。实验应用与正式应用 `:app` 独立安装，共用 `:android-runtime` 的 JNI、绘制线程与 Surface 生命周期管理。实验应用用 Kotlin 和原生 View 采样，在独立线程通过 JNI 调用 Rust Session 和 wgpu Vulkan。A/B 采样每轮仅测试一笔。

## 侧键监视

在「输入对照」旁打开「侧键监视」，用手指操作开始与停止，在白色区域用笔测试。此页支持跨笔画记录，独立导出 CSV。文件字段见[两端映射与复测步骤](../../../docs/pen-side-buttons.md)，不适用下方的 A/B 复算和回放脚本。

## A/B 操作

1. 连接数位板，把平板横放。打开「设备信息」，核对设备名称、VID、PID、来源和各轴范围。先在测试区试写，检查工具类型及压力变化。此时不保留记录。
2. 第一对保持「实时绘制」和「默认」刷新。选择 A「默认分发」，点击「准备测试」，在虚线区域用 Wacom 落笔。只有笔或橡皮能启动记录。程序以首次落笔为准，不限制品牌，操作时请收起平板自带笔。
3. 保持接触，连续画横向 8 字，直到显示「本组完成」。预热 3 秒，随后记录 20 秒。默认显示实时笔迹。「仅采样」模式仍会初始化 Vulkan，但不提交采样笔迹。停止前避免转屏、分屏和手掌接触。
4. 休息片刻，改选 B「请求即时」，重复上述步骤。B 在每轮首个笔 DOWN 调用一次 `View.requestUnbufferedDispatch(event)`。系统是否改变交付方式需要通过数据判断。
5. 点击「导出 CSV」，选一个新文件，等成功提示。每组只在内存保留最近一次，导出包含当前已有的两组或一组。进程退出会丢失未导出记录。多轮实验请每对导出一次，建议下一对交换顺序，保持显示设置和动作速度一致。

提前抬笔、按停止、系统取消、失焦、指针混入或设备变化会结束采集。保留已记录部分并提示重测。每轮预留 32,768 条，超出时停止并标记 OVERFLOW。两轮结果可在「设备信息」核对实际使用的设备、工具和屏幕刷新率。刷新率取落笔时的系统报告值，不能代表全程实际显示帧率。

## 读数与数据

- `event_ns` 为 MotionEvent 事件时间，`entry_ns` 为测试区 onTouchEvent 入口的 SystemClock.uptimeNanos()。两者使用同一开机时钟。时间单位为纳秒，设备实际分辨率需另查。原始时间戳建议用整数解析，避免电子表格自动舍入。
- 按 `mode, batch` 关联一次回调，`seq` 和 `batch` 从 1 开始。历史索引为 0 到 history_size−1，当前点索引为 history_size。每批按系统提供的顺序展开，不补点、不去重。action、flags、buttons 取自所属回调。悬停和手指仅用于界面探测。
- `phase` 按每点事件时间划分。正式区间为落笔后 [3 s, 23 s)，只统计 `record`。预热为 `warmup`，边界外为 `tail`，抬笔、取消为 `end`。达到时限后无需等待抬笔。到期后若没有新事件，定时器额外等待约 100 ms，给末批交付留出时间。
- 采样率按正式点数减一除以首末事件时间差计算。回调率只计正式区间的当前点，按回调数减一除以首末入口时间差计算。合批回调指其中 history_size 大于零的回调。历史点与当前点可以跨区间。
- 每行保留带符号的 `age_ns = entry_ns − event_ns`。界面延迟取正式区间每批当前点的最近秩 P50、P95、P99。最大间隔取相邻正式样本的事件时间差。两者均以 ms 显示。这些指标描述 Android 向应用交付事件的情况，不能推断硬件全链路是否丢点或笔尖到屏幕发光的延迟。
- `x_px,y_px` 为测试区局部像素坐标。小数坐标统计任一轴有小数的点数。同像素变化要求相邻点两轴向下取整均相同且至少一轴浮点值改变。系统坐标变换或重采样也可能产生小数。压力保留系统原值，倾斜和方向单位为弧度，设备缺轴时可能返回零，请结合 ranges 检查。
- `valid` 只检查流程完整性。要求自然结束，正式样本覆盖至少 19 秒、无时间回退、至少两个当前点且入口时间跨度为正，B 组还须已发出即时分发请求。仍需人工核对动作、设备、最大间隔和异常值。CSV 含设备名称和笔迹坐标，分享前请确认内容。
- 实时绘制还要求没有绘制错误、Rust 接收数与发送数相等、正式区间能计算提交帧率。`sent`、`consumed` 和 `skipped` 是整轮计数，包含预热。最后一项是取帧失败后的重试次数，不能用来推算屏幕丢帧数。
- 按正式区间当前点的 `taken_ns − queued_ns` 计算排队时间。每帧只在最后消费的点写入 `vsync_ns`、`draw_start_ns`、`submit_ns`，其他行写 0。点龄取提交减事件时间，绘制耗时取提交减绘制开始时间。超预算比例按落笔时系统报告的刷新率计算。`requested_hz` 为请求值，0 表示系统默认。提交指应用调用 present 返回，无法据此得出屏幕发光时间。

## 构建与检查

从 `apps/android` 执行以下命令。需要 SDK 37、NDK 30.0.16248370、cargo-ndk 和 Rust 的 aarch64-linux-android、x86_64-linux-android 目标。正式应用和实验应用可同时安装。

~~~powershell
.\gradlew.bat :tablet-bench:assembleDebug :tablet-bench:testDebugUnitTest
.\gradlew.bat :tablet-bench:assembleDebugAndroidTest
~~~

安装包位于 `tablet-bench/build/outputs/apk/debug/tablet-bench-debug.apk`。连接指定的测试设备后，可用 adb 安装主包与测试包，运行以下命令检查历史点、取消和手指过滤。

~~~powershell
adb -s emulator-5574 shell am instrument -w -e class com.pacelai.stonenote.bench.CaptureTest com.pacelai.stonenote.bench.test/androidx.test.runner.AndroidJUnitRunner
~~~

将示例序列号替换为目标模拟器。API 37 的主机 GPU 模式（`-gpu host`）已通过 PixelCopy 和生命周期测试。SwiftShader 仍有取帧超时记录。

## 离线复算与可选回放

以下命令从仓库根目录运行，使用 Python 3 标准库。复算器用于完整的 0.0.2 记录，会检查批次、时序、Rust 计数和末帧，设置不匹配时给出警告。

~~~powershell
python apps/android/tablet-bench/check_csv.py <CSV路径>
~~~

回放仅用于装好两个 APK 的本地模拟器。先将模拟器设为与原始画布接近的横屏尺寸。输入为有效的 A/B 双组 CSV（支持 0.0.1），输出文件须尚不存在。示例使用当前本地的旧实笔记录。

~~~powershell
python apps/android/tablet-bench/replay.py emulator-5574 tablet-bench/TabletBench-AB-20261228-175126.csv out/replay.csv
python apps/android/tablet-bench/check_csv.py out/replay.csv
~~~

回放按原回调偏移在主线程调度，发送原批次、坐标、时间和压力给绘制线程。输出设备名为 Replay，B 的即时分发标记沿用源分组。回放跳过了真实硬件和 MotionEvent，调度精度受毫秒定时和主线程负载影响，只验证绘制链路。普通 instrumentation 默认跳过这个可选测试。实测进度见[交接文档](../../../docs/android-tablet-bench-handoff.md)。
