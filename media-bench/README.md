# StoneNote Media Bench

阶段 0 的独立实验。锁定 Hayro 0.10.0 和 Fontique 0.14.0，引用现有 `stonenote-core` 与 `stonenote-render`。不修改编辑器、原生文档或恢复日志。

本工作区保留官方 hayro-font 0.6.0 作为对照。下文 Arial 缺字结果描述阶段 0。主工程已在 2A.5 使用[中文 CID 回退补丁](../third-party/hayro/README.md)，验证修复请从仓库根目录运行 `stonenote-media` 的解码测试。

## 复现

在仓库根目录用 PowerShell 运行。首次构建需取得 Cargo 依赖。

~~~powershell
Set-Location media-bench
cargo test --release --locked
cargo build --release --locked
$bench = '.\target\release\stonenote-media-bench.exe'
& $bench cpu text
& $bench cpu vector
& $bench cpu rotated
& $bench nav text
& $bench gpu text 1 240
cargo check --locked --target aarch64-linux-android --target x86_64-linux-android
~~~

自备可信 PDF 时，文件路径替代内建样本名。下例使用 [CTeX 宏集手册](https://mirrors.ctan.org/language/chinese/ctex/ctex.pdf)。镜像可能更新。本次文件共 202 页，1,450,650 字节，SHA-256 为 `A9B1D895197AEB90760909EBC72065E768A8068DADCD30CB82431A4ED2CE4737`。

~~~powershell
New-Item -ItemType Directory -Force samples | Out-Null
$pdf = 'samples/ctex.pdf'
if (!(Test-Path -LiteralPath $pdf)) {
    curl.exe -fLsS https://mirrors.ctan.org/language/chinese/ctex/ctex.pdf -o $pdf
}
Get-FileHash $pdf
& $bench cpu $pdf 6 20 results/p6
& $bench sweep $pdf
& $bench nav $pdf 6
& $bench gpu $pdf 6 240
~~~

- `cpu SOURCE [PAGE] [ROUNDS] [DIR]` 默认第 1 页、20 轮。长边归一到 2048 px，保留原始宽高比、旋转与裁剪。先分别预热整页、512²、1024²，再逐轮轮换起始方案。每块四边多画 2 px 再裁回目标，边块按实际尺寸生成。1024² 表示一次画出相邻 2×2 块的共同区域。计时含栅格化与拼入输出画布，排除解析、对比与 PNG 编码。可省略输出目录，已有同名 PNG 时停止写入。
- `sweep SOURCE` 每页重建 Hayro 缓存，页内复用。以每像素最大的通道绝对差计算，`over_one` 是差值大于 1 的像素数，`seam_over_one` 只统计其中距内部块边界两侧各 2 px 内的像素。三种方案同时缺字也可能相同，另用 Poppler 核对，例如 `pdftoppm -f 6 -l 6 -singlefile -scale-to 2048 -png $pdf results/poppler`。
- `nav SOURCE [PAGE]` 在同一页按 1×、2×、4×、2×、1× 执行 85 次查询。1024² 视口居中后每步下移 128 px 再返回，遇页边停住。CPU 最近最少使用缓存保留 12 个带边距的 512² 块。统计低一档父块可用次数，未绘制占位图。同步补齐耗时只用于估计工作量。
- `gpu SOURCE [PAGE] [FRAMES]` 默认每组 240 帧。渲染页面中心 1024² 区域的四块，A 组保持不变，B 组单后台线程反复重画相同内容，队列容量为 2，每帧非阻塞取至多一块上传。使用实际 Scene，白底黑笔画面作为透射系数乘以 PDF 底图。此合成只适用于本次黑笔实验。以 120 Hz 目标节奏交替注入 2、3 个合成点，每 300 点收笔。两组分别预热 24 帧。计时从输入到 GPU 完成并返回，包含上传和同步等待，排除帧间睡眠、最后的像素回读、窗口提交和屏幕显示。检查总点数、逐帧增量段数及 A/B 最终图像。记录超过 8.33 ms 的工作帧和比计划开始时间晚一整帧的次数。

按最近秩报告 P50 和 P95。样本与结果放在已忽略的 `samples/`、`results/` 或仓库 `out/`。只使用可信测试文件，工具整份读取 PDF，同进程解析，未做内存隔离。

## 中文回退与扫描件

### 自动匹配本机字体

在 `media-bench` 目录中完成上面的 Release 构建后运行。输出目录请选择新路径。

~~~powershell
& $bench fonts results/fonts
pdftoppm -singlefile -scale-to 2048 -png results/fonts/zh.pdf results/fonts/poppler
& $bench --system-fonts cpu zh 1 3
& $bench --system-fonts cpu samples/ctex.pdf 6 3
~~~

`fonts` 生成一张九行的非嵌入字体 PDF。每行用同一段简体中文、英文、数字和数学符号，左侧是请求名。该命令独立比较自动、复用匹配缓存、Hayro 默认三次渲染，忽略手动字体环境变量。可省略目录只打印指标。指定目录后保存 `zh.pdf`、`auto.png` 和 `default.png`。复用时重建 Hayro 渲染缓存，并检查整页像素一致。固定字格便于报告空白，非空也可能是方框或错字，需对照原文目检。

其他模式在命令前加入 `--system-fonts` 启用自动匹配，不能同时设置 `STONENOTE_BENCH_ZH_FONT`。未指定时沿用原来的手动或默认行为。仅处理 Hayro 返回的 AdobeGB1、AdobeCNS1 缺失字体请求。字体家族按 PDF 提供的名称、常见别名和地区风格候选匹配，再由系统回退。按字重与斜体选择，保留 TTC 的真实字面索引。用“中文学”或“中文學”筛除明显不适用的候选，回调无法知道实际文本，不能保证生僻字和数学符号全覆盖。只读本机字体，不随 PDF 保存或分发。

字体索引按需初始化。共享匹配表包含未命中结果，达到 64 条时下一次未命中清空表，Fontique 的源缓存按最近访问轮次清理。该上限限制条目数，不能作为内存上限。Hayro 自己仍可持有字体。应用接入时应在后台执行解析与匹配，监测真实文档的内存并另设字节预算。

### 字体专项结果

Windows Release，10 次新进程运行 `fonts` 且不输出文件，取各项中位数。未清理操作系统文件缓存。

| 观察项 | 结果 |
|---|---:|
| 建索引并枚举 320 个字体家族 | 1.52 ms |
| 建索引时工作集 / 私有提交增量 | 1524 / 222 KiB |
| 2048 × 1440 首次自动绘制 / 复用匹配结果 | 59.33 / 38.39 ms |
| 首次绘制后工作集 / 私有提交相对初始增量 | 94800 / 25400 KiB |
| 8000 次已缓存查询的平均耗时 | 约 70 ns/次 |

工作集读数含文件映射、字体、Hayro 和画布等整个进程的开销，不是字体缓存独占量。首次绘制不含索引初始化，包含诊断输出。缓存微测在已持锁状态下复制请求并查表，排除 PDF 解释、申请锁和绘制。两次页面耗时还受系统缓存影响。

本机前八行中文、拉丁文和所测数学符号可读。Heiti 匹配 SimHei，KaiTi_GB2312 命中同名家族，微软雅黑常规和粗体分别为 400、700，SimSun 和 NSimSun 的集合索引分别为 0、1。不存在的 AbsentSong 回退到宋体，Verdana 因缺中文字形被拒绝，改用微软雅黑。另测下方缺字样本，自动匹配和手动指定黑体的 PNG 一致。CTeX 第 6 页已嵌入字体，开启自动匹配后未初始化字体库，输出保持一致。

**已知限制**为第九行故意声明 Arial 的中文 CID 字体。官方 hayro-font 0.6.0 在 `src/cid.rs` 中先将 Arial 识别成标准 Helvetica，回调缺少原始字符集信息。该行中文和 π 为空，部分数学符号错绘，警告数为零。Poppler 的中文也显示为方框。临时对照仅在未嵌入的 GB1/CNS1 分支跳过标准字体归类，原始请求到达匹配器后选用微软雅黑，第九行恢复，前八行像素一致。仅验证了这一张合成样本，未将上游改动纳入工程，也未全局替换 Helvetica。繁体候选、Android 设备和 macOS 尚未实测。

### 手动回退和扫描件样本

可选。以下脚本用 PyMuPDF 生成两个输入，Rust 工具本身无需 Python。扫描样本模拟单张 JPEG 铺满页面，未嵌入字体样本使用 UniGB-UTF16-H。

~~~powershell
@'
import pymupdf as f
book = f.open("samples/ctex.pdf")
src = book[5]
image = src.get_pixmap(dpi=300).tobytes("jpeg", jpg_quality=85)
scan = f.open()
page = scan.new_page(width=src.rect.width, height=src.rect.height)
page.insert_image(src.rect, stream=image)
scan.save("samples/scan.pdf")
missing = f.open()
p = missing.new_page(width=512, height=512)
p.insert_text((50,80), "\u4e2d\u6587\u8bd5\u5377 \u6570\u5b66\u516c\u5f0f abc123", fontname="china-s", fontsize=18)
missing.save("samples/missing.pdf")
'@ | python -
& $bench cpu samples/scan.pdf 1 5
& $bench gpu samples/scan.pdf 1 240
& $bench cpu samples/missing.pdf 1 3 results/default
$env:STONENOTE_BENCH_ZH_FONT = 'C:\Windows\Fonts\simhei.ttf'
try { & $bench cpu samples/missing.pdf 1 3 results/substitute }
finally { Remove-Item Env:STONENOTE_BENCH_ZH_FONT }
~~~

只为 AdobeGB1 和 AdobeCNS1 的缺失字体请求提供指定文件的第一个字体，其余交回默认解析器。本机 Poppler 代用宋体，Hayro 默认只显示英文和数字，警告数为 0。指定本机黑体后能读到“中文试卷 数学公式”。将来需按字集、字重、设备可用字体和授权设计回退。实验没有复制或分发字体。

## Windows 首轮数据

Intel Core Ultra 7 270K Plus，RTX 5080，DX12，Release。各项为本机观测值。

| 输入 | 整页 P50 | 512 分块 P50 | 1024 合并 P50 | 轮数 |
|---|---:|---:|---:|---:|
| 英文 64 行 | 15.53 ms | 76.53 ms | 27.22 ms | 20 |
| 矢量矩形 10000 个 | 10.26 ms | 36.84 ms | 15.30 ms | 20 |
| 手册第 6 页 | 5.08 ms | 10.37 ms | 6.55 ms | 20 |
| 300 dpi 扫描模拟页 | 56.62 ms | 611.07 ms | 207.49 ms | 5 |

- 手册第 6 页为 1449 × 2048，整页首次绘制 16.77 ms。两种拼接均与整页逐像素一致，用 Poppler 抽查了中文、表格、标题和数学符号。全册 202 页中，512 分块有 23 页出现差异，1024 合并有 18 页，最大通道差值均为 1，无解释器警告。全册统计只覆盖 Hayro 内部对照。
- 扫描模拟页原始 JPEG 为 2481 × 3508。512 分块有 289 个像素差值大于 1，最大 214，其中仅 1 个位于接缝带。1024 合并与整页一致。原因尚未定位，不能简单归因于接缝。后续优先测试在内存预算内一次渲染低倍率整页，再切成 GPU 缓存块。高倍率只画可见区域。
- 第 6 页导航 600 次命中、54 次缺失，其中 18 次有父块。像素缓存上限 12,780,288 字节，不含内部字形、解码、临时分配和 GPU。同步补齐 P95 4.13 ms，最大 24.74 ms。缺块工作应留在后台。

| 240 帧离屏对照 | 静态 P50 / P95 | 补图 P50 / P95 | 补图上传 | A/B 超预算帧 |
|---|---:|---:|---:|---:|
| 第 6 页 | 0.310 / 0.752 ms | 0.513 / 0.748 ms | 240 MiB | 0 / 0 |
| 扫描模拟页 | 0.320 / 0.786 ms | 0.400 / 0.876 ms | 40 MiB | 0 / 0 |

两次 A/B 最终图像均相同，迟到一整帧次数为 0。扫描页生产速度明显低于每帧一块。该实验不测高清图块首次到达时间，不能推断缩放会在一帧内变清晰。Windows 仅离屏合成黑笔，Android 两个 ABI 仅做编译检查。真实输入、自由缩放下的纹理采样接缝、荧光笔叠色、低内存回收与 macOS Metal 尚待验证。
