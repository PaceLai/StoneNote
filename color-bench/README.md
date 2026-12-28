# StoneNote · 彩色笔迹合成实验

**实验支持在同一笔内对覆盖率取最大值，笔与笔之间按文档顺序合成。** 重建历史时用共享 R8 纹理批量处理。固定视口下可以缓存已完成的笔迹，只对当前笔增量更新。每笔单独开两次渲染通道的方式只适合作为正确性对照。

下表和图片来自以 v0.0.9（`621d74c`）为基准的独立实验。实验复用 `stonenote-ink` 的线段计算与正式引擎的 WGSL 顶点变换、距离和抗锯齿公式。正式引擎已采用[批量蒙版和历史底图](../docs/windows-prototype-handoff.md#逐笔合成与缓存)，其[彩色渲染回归](../docs/windows-prototype-handoff.md#彩色渲染回归)和[大文档测量](../docs/windows-prototype-handoff.md#大文档压力测试)单独记录。

![三种合成方式的实际像素](results/overview.png)

## 像素验证

Windows、RTX 5080、驱动 621.47。DX12 和桌面 Vulkan 两次回读生成的 [DX12 原图](results/dx12/comparison.png)与 [Vulkan 原图](results/vulkan/comparison.png) 逐字节一致。使用白底、RGBA8Unorm 数值混合和 R8Unorm 覆盖率，没有做线性光或色彩管理实验。图中第一行用早期 Min 规则处理彩色输入，性能对照 Mono 使用旧版近黑着色器。两者都只用作实验基线。

| 检查 | 实测结果 |
|---|---|
| 红蓝交叉，反转绘制顺序 | 彩色 Min 两次均变黑。按笔合成分别为纯蓝、纯红 |
| 30% 不透明度的浅蓝笔 | 同一笔自交为 RGB (179, 225, 255)，两笔交叉为 (126, 204, 255) |
| 原地 1 次与 32 次采样 | 蒙版方案两块区域逐像素相同。逐段 Alpha 混合中心从 (179, 225, 255) 变成 (1, 156, 255) |
| 65% 不透明度的黄色笔覆盖纯黑 | 普通叠色变成 (166, 146, 0)，正片叠底保持 (0, 0, 0) |
| 与旧版黑笔对比 | 14 笔逐一隔离验证，单通道最大差 1/255。整张黑笔对照有 16 个像素差异超过 1 级，最大差 58 级，全部位于多笔重合处。旧版跨笔也取最大覆盖率，按笔合成会在两笔抗锯齿边缘叠色 |
| 批量及缓存结果 | 两种后端、四种负载分别在当前笔第 48 和 96 点回读，与逐笔蒙版基准相比，所有通道最大差均不超过 1/255 |

实现中先用 Max 合并笔内覆盖率，令 a = 覆盖率 × 不透明度，输出预乘颜色 aC。普通笔对不透明底图 D 合成为 aC + (1−a)D。荧光笔使用目标颜色作为源混合因子，得到 aCD + (1−a)D。透明背景、深色纸张和导出需要另外验证。

## 性能

下表为 1920 × 1080、1,000 条历史笔迹加一条增长中笔迹的离屏结果。时间单位为 ms，每格为 P50 / P95。CPU 计从创建编码器到队列提交返回，GPU 使用时间戳查询。两组计时有重叠，不应相加。

| 方法 | DX12 CPU | DX12 GPU | Vulkan CPU | Vulkan GPU |
|---|---:|---:|---:|---:|
| Mono · 单色 Min | 0.280 / 0.347 | 0.036 / 0.037 | 0.093 / 0.146 | 0.038 / 0.039 |
| Alpha · 逐段透明混合 | 0.285 / 0.458 | 0.041 / 0.042 | 0.094 / 0.129 | 0.042 / 0.043 |
| Serial · 逐笔蒙版 | 15.950 / 17.873 | 3.854 / 5.294 | 10.274 / 12.426 | 9.580 / 11.313 |
| Atlas · 批量蒙版重绘 | 0.308 / 0.466 | 0.078 / 0.079 | 0.156 / 0.213 | 0.067 / 0.067 |
| Live · 已缓存历史，仅追加当前笔 | 0.041 / 0.112 | 0.011 / 0.011 | 0.029 / 0.101 | 0.012 / 0.012 |

- **Atlas** 按文档顺序在屏幕大小的 R8 纹理里逐行放置带边缘余量的笔画包围盒。同一批各笔互不污染，合成时按原顺序绘制矩形。装不下就先合成当前批，再复用整张纹理。以上短笔负载需要 2 批，1080p 下仅 100 条宽幅曲线已需要 25 批。大范围涂写会降低批处理收益。
- **Live** 先用 Atlas 合成静态历史，再为当前笔保留覆盖率。每帧复制一份历史底图，只追加一段到当前笔蒙版，再把整条当前笔合成一次。该计时只覆盖缓存有效的连续书写，未计首次建缓存、抬笔归档、缩放、编辑或失效重建。
- **分配量** 用 wgpu 分配器在创建方案前后的已分配字节差测得，包括每笔参数及方案所需纹理，排除共享输出、几何和查询缓冲。DX12 的 1,000 笔场景下，1080p 的 Mono / Atlas / Live 分别为 0.75 / 2.88 / 11.31 MiB，4K 为 0.75 / 8.75 / 40.63 MiB。这里测的是资源分配增量，无法代表驱动实际驻留峰值。
- **计时边界** 输入为确定性合成曲线，每条历史笔画 32 点，当前笔从 40 点开始逐帧增加到 96 点。预热 8 帧后取 48 帧，每帧提交后等待回读，读回等待在 CPU 计时之外。工作负载预先上传几何和相机参数并预知当前笔范围，未计 CPU 排布、动态扩容、输入采集、呈现及系统合成。Mono 共用实验的紧凑几何缓冲和绘制循环，不能当作原应用帧耗时。一次本机测量仅用于比较方案。桌面 Vulkan 未覆盖 Android 真机的带宽、驱动和功耗。

## 正式引擎回归

从仓库根目录运行以下命令，不会改写实验结果。第一条运行常规渲染测试，第二条单独检查[保存重开后的叠色、纸边裁剪和增量书写](../crates/render/src/tests/pages.rs)。

~~~powershell
cargo test --locked --release -p stonenote-render
cargo test --locked --release -p stonenote-render native_file_preserves_layering_clips_and_incremental_writing
~~~

## 复现独立实验与原始数据

[实验着色器](src/gpu.rs) 会在内存中改写正式顶点着色器的文本副本，并直接调用正式覆盖率函数。旧版近黑 Min 输出保留在[实验片段着色器](src/coverage.wgsl)中。修改顶点入口、`Edge` 字段或覆盖率函数签名后，请同步验证实验。

从仓库根目录运行，要求对应后端支持 R8 混合及编码器时间戳。命令会覆盖已入库的图、CSV 和运行记录。对比其他版本时请另存结果。

~~~powershell
Set-Location color-bench
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo build --release --locked
foreach ($backend in 'dx12','vulkan') {
    New-Item -ItemType Directory -Force "results/$backend" | Out-Null
    & .\target\release\stonenote-color-bench.exe $backend | Tee-Object -FilePath "results/$backend/run.txt"
    if ($LASTEXITCODE) { throw "实验未通过" }
}
.\label.ps1
~~~

- DX12 [摘要](results/dx12/summary.csv) · [逐帧计时](results/dx12/frames.csv) · [像素和设备记录](results/dx12/run.txt)
- Vulkan [摘要](results/vulkan/summary.csv) · [逐帧计时](results/vulkan/frames.csv) · [像素和设备记录](results/vulkan/run.txt)

摘要中的 `max_delta`、`channels_gt_1` 只对 Atlas 和 Live 计算。Mono、Alpha 和参考组 Serial 的零值为占位。Live 的 `pages` 只统计当前帧。诊断图、GPU 性能测试与像素断言均在同一可执行文件内完成。
