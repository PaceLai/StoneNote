# Tablet Bench

Windows x64 独立数位板测试工具。用于检查设备采样、坐标精度和输入线程。导出的 CSV 记录设备事件，无法替代 StoneNote 可编辑文档。主程序使用 Pointer Raw 和独立输入线程，见[输入决策](../docs/technical-design.md#windows-笔输入决策)。

在 `tablet-bench` 目录使用 Rust MSVC 工具链和 Windows SDK。第一条命令运行常规测试，第二条构建并启动工具。编译后可直接打开 `target/release/tablet-bench.exe`。

```powershell
cargo test --release --locked
cargo run --release --locked
```

Pointer 和 Pointer Raw 需要驱动提供 Windows 笔输入，必要时在 Wacom 设置中启用 Windows Ink。连接支持 Wintab 的设备后，可用 `cargo test --release --locked wintab_driver -- --ignored --nocapture` 单独检查驱动。程序从系统目录动态加载 Wintab32.dll。

## 侧键监视

在顶部选择「侧键监视」，用鼠标开始和停止记录。可连续测试悬停、落笔、抬笔和失焦。导出的 CSV 保存在 `tablet-bench/experiments/side-buttons/`。参见[两端映射与复测步骤](../docs/pen-side-buttons.md)。

## 坐标映射实验

默认打开「坐标映射」。普通模式开始采集，画 5 秒大 8 字。抬笔悬停按 **4**，用平时的方式开启精确模式，再按 **2** 画 5 秒。悬停按 **4**，关闭精确模式，按 **1** 再画 5 秒。按 **Esc** 保存。数字键只做标记，驱动模式仍由你切换。

程序将结果保存到 exe 旁的 `mapping-results`，按每次采集新建目录。详见[坐标映射实验步骤和判断方法](experiment-mapping.md)。[普通与精确模式实测](experiment-mapping.md#wacom-普通与精确模式实测)记录了设备范围和结论边界。下方的 A–D 线程实验使用独立的分组与保存目录。

## Pointer Raw 实验

切换到「Pointer Raw 实验」。先保持「原生刷新」，选择 01 / 16，点击「准备测试」。在白色区域落笔后保持移动，连续画横向 8 字，直到程序自动返回结果页。等待落笔最长 60 秒。预热 3 秒，正式记录 20 秒。轮间休息 10 秒。请保持窗口位置、大小、DPI 和前台焦点不变。

| 组 | 消息接收线程 | 画布表现 |
| --- | --- | --- |
| A | UI | 实时笔迹及曲线 |
| B | UI | 静态，无墨迹和逐帧倒计时 |
| C | 独立 Win32 线程 | 实时笔迹及曲线 |
| D | 独立 Win32 线程 | 静态，无墨迹和逐帧倒计时 |

四组使用相同的原生输入窗口，仅覆盖白色画布。所有组在窗口所属线程读取历史点及 HID。B、D 在状态切换或必要的 UI 唤醒时才排空记录队列，因此其队列等待不能用来代表渲染性能。接收线程仍处理每条笔消息。实验采用预分配记录数组、动态增长的消息通道，没有固定容量截断。

有效测试自动进入下一项。正式区间只要出现悬停、设备或指针变化、缺失高精度时钟、时钟回退、批次结构不完整等情况，或接触间隔总时长不足 19 秒，就标记重测。中断、读取错误及无效记录也保存，只要收到过批次。主界面按本次打开程序期间同轮、同帧率设置的最新有效结果计算配对差值。正值表示 C 相对 A 改善。关闭后表格清空，文件保留。[刷新频率补充实验](experiment-pointer-raw.md#补充实验--ui-刷新频率)仅对 A、C 切换 60 / 120 FPS 定时重绘目标，按实测帧率分析。

### 自动导出

每次在当前工作目录的 experiments 文件夹中新建独立子目录。点击上次保存路径可打开。时间戳单位为 QPC tick，换算毫秒需乘 1000 再除以 qpc_hz。

- samples.csv 保留等待、预热、正式区间和停止边界的所有成功采样。sample_seq、batch_id 从 1 开始，接收窗口原点是实验画布左上角。按 batch_id 关联 batches.csv，筛选 phase=record 做正式分析。
- batches.csv 记录窗口和回调线程、批次范围、读取错误以及入口、完成读取、发布前、出队和消费时间。queue_p99_ms 为发布到出队耗时，publish_to_take_p99_ms 还包括 UI 处理时间。peak_pending_batches 由发布和出队时间估计。
- frames.csv 记录 UI 更新、取完样本、最新样本编号和时间及 egui Glow 尾部绘制回调。paint_qpc 是 CPU 侧绘制标记，非 GPU 完成、Present 或实际发光时间。缺失回调留空。
- summary.csv 汇总正式区间内的最新点入口延迟、样本间隔、帧输入年龄、帧率、时钟异常和线程验证结果等。最新点分位数采用全批接触的消息。cpu_one_core_pct 为从准备到结束的进程 CPU 占用，100% 代表一个逻辑核。帧率为正式区间内 UI 更新次数除以 20 秒，中止轮次不作对比。

[实验设计、交叉顺序和判断门槛](experiment-pointer-raw.md)

### 实验自测

以下测试需单独运行。`four_live_windows` 会打开窗口，验证四组的实际线程、命中与绘制回调。`replay_baseline` 依赖指定的 2,041 点本机 CSV，未随仓库提供。回放不生成正式实验成绩。

```powershell
cargo test --release --locked four_live_windows -- --ignored --nocapture
$env:BENCH_REPLAY = (Resolve-Path tablet-PointerRaw-1798336495518.csv).Path
cargo test --release --locked replay_baseline -- --ignored --nocapture
```

## 自由测试

1. 切换到「自由测试」后选择一个后端。Wintab 的第二个下拉框显示设备编号及驱动标称包速率。点击「开始」，在画布里连续画圈 10–15 秒，保持移动并让笔尖接触板面。用鼠标操作工具栏可减少额外笔事件。
2. 点击「停止」冻结本轮数据，再点「导出 CSV」。文件写入进程当前工作目录，底栏显示具体路径。每次创建新文件。「重置」会停止并清空本轮内存数据。
3. 用相同动作分别测三个接口。另开一轮缓慢从轻压过渡到重压，再缓慢减压。测试坐标时用笔缓慢画细小斜线。建议全程使用同一支笔、同一窗口位置和缩放。
4. 如果没有数据，检查 Windows Ink、驱动和设备选择。Raw 读取失败会在底栏显示错误，不会改用标准化压感。检查错误次数和包序号缺口后再解释测试结果。

## 数据和统计

- 一轮只有一个采集后端。Win32 窗口子类在消息入口取接收时间，读包后通过无界通道交给 egui。采集按消息触发，UI 按帧排空队列。二者共用窗口线程，渲染阻塞可能增加排队延迟。Pointer 按时间顺序展开历史点，当前点仅记录一次。同批共享接收时间。Wintab 使用 WT_PACKET 和 WTPacket。
- 保存所有成功读取的样本，包括悬停、画布外、重复值、零间隔和长停顿。画布仅显示区域内的接触笔迹。预览连线、坐标转换和曲线显示范围不改变样本。长时间测试会增加内存及绘制开销。
- 大号 Hz 是过去一秒收到的样本数，第一秒尚未满窗。全程 Hz 为 1000 除以平均事件间隔（毫秒）。P50、P95、P99 用最近秩法，间隔按纳秒分桶。时间回退单独计数，负间隔不参与统计，CSV 保留原样。
- event_ms 是接口返回的 32 位毫秒值。event_qpc 是 Pointer PerformanceCount（如有）。recv_qpc、qpc_hz 和 recv_tick_ms 是接收时的性能计数、频率和系统启动毫秒数。优先用同一 QPC 时基作差，缺失时用系统毫秒差并处理回绕。毫秒时钟粒度和驱动时基会影响结果，可能出现负估计。传递延迟包含消息排队，不代表笔尖到屏幕的端到端延迟。
- Wintab 的 x、y 来自按输入范围设置输出的上下文，pressure 是包内法向压力，serial 用于统计前向序号缺口。Pointer 的 x、y 为原始 HIMETRIC，pressure 是 Windows 0–1024 值。frame_id 不作为设备包序号。Pointer Raw 的 x、y、pressure 来自 HID 属性，pointer_pressure 另存标准接口字段，是否有效参见 pen_mask。缺失值为空。
- hid_properties 按驱动顺序保存全部返回属性，单项格式为 `用法页.用法ID=值,逻辑下限,逻辑上限,物理下限,物理上限,单位,单位指数|`，页和 ID 用十六进制。history_index 为 API 返回的历史索引，0 对应当前点。
- 压感和坐标步长取不同观测值差的最大公约数。不同值数仅表示本轮覆盖的取值数量。驱动可能放大数值，逻辑范围不能单独证明硬件位深。「同像素坐标变化」统计连续接触时落在同一预览像素、原始坐标却变化的次数，受显示映射影响。
