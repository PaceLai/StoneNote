# StoneNote 图片与 PDF 开发交接

> 本文是媒体阶段的历史记录。当前文档与恢复格式已统一升级为 V4，见[纸张样式](paper-styles.md)。继续开发请先读[页面元素编辑交接](element-editing.md)，旧样本需用当前代码重新生成。

**[阶段 5](#阶段-5-媒体资源生命周期管理)已完成，在此停下，后续范围等用户决定。** 阶段 1 已完成共享文档、历史、保存和恢复。阶段 2A 至 2C 已完成图片与 PDF 解码、中文字体回退、后台图块缓存、局部重绘和 Windows、Android 按需刷新。两端已接入[原生插入和对象交互](#阶段-3-原生插入与对象交互)。只用可信测试样本。已知尺寸的媒体会显示预览或占位，尺寸无法探测时仍可能留白。清空操作也会删除尚未显示的自由对象。

## 新会话接手顺序

1. 先运行 `git status --short --branch --untracked-files=all` 和 `git log -1 --oneline`。本次基线为 `main` 的 `a49fda9`。**阶段 1 到 5 的改动尚未提交。** 单独检出该提交或只查看 `git diff` 都会漏掉文件。应保留本地工作区，尤其是 `crates/core/src/media.rs`、`crates/core/src/storage/container.rs`、`crates/session/src/media.rs`、`crates/session/src/media/`、`crates/session/tests/objects.rs`、`apps/windows/Media.cs`、`apps/windows/RecoveryFiles.cs`、Android 的 `MediaDialog.kt`、两份 `tests/media.rs`、`crates/media/`、`crates/render/src/` 中新增的媒体源码和测试、`third-party/hayro/`、`media-bench/` 和本文。实验输入、采样、截图、字体、配对信息和构建产物不提交 Git。
2. 阅读[技术设计的开发理念](technical-design.md#1-开发理念)、下方[已确认的文档行为](#已确认的文档行为)和[阶段 2 工作顺序与验收](#阶段-2-工作顺序与验收)。再按任务查看[实验记录](../media-bench/README.md)及对应代码。先跑本文的共享层测试，保留当前结果作为对照。
3. 用户要求约三个开发阶段，阶段 0 是前期实验。**每完成一个阶段就停下，简短报告改动、验证结果和未验证项，等用户决定是否继续。** 影响文件兼容性、隐私、交互语义或书写性能且拿不准的取舍，先讨论。已确认的固定分层等规则直接沿用。

## 已确定的技术方向

- Windows、Android 和未来的 macOS 共用 Rust 文档语义、坐标变换与 wgpu 画布。原生界面负责文件选择、权限、剪贴板、菜单和设备手势。Windows 已用 DX12，Android 已用 Vulkan，macOS 计划使用 Metal，客户端尚未实现。
- PDF 首选 **Hayro**，保留原始 PDF，按需要在后台生成像素。原 PDF 和 StoneNote 手写批注各自保留。**Fontique** 负责发现本机字体，Rust 统一匹配规则。实验锁定 Hayro 0.10.0、hayro-font 0.6.0、Fontique 0.14.0 和 wgpu 31.0.1，见[依赖配置](../media-bench/Cargo.toml)。系统字体发现仍使用各平台能力。
- 图片和 PDF 共享资源管理、视口调度、纹理缓存和合成。解码器与对象的编辑行为可以分别实现。优先保证连续书写，输入、当前笔增量绘制和光标反馈不等待文件读写、字体搜索、解码或高清图块。
- PDF 有可用嵌入字体时优先使用。缺失字体按需查询本机，保留真实 TTC 字面索引。首版建议先不捆绑完整中日韩字体包，不将本机商业字体写进笔记。不同设备选到的替代字体可能不同。

## 已确认的文档行为

- PDF 可按选定的源页顺序插入为分页背景，也可将单页作为自由对象放在任意纸页或无限画布上。批量插页一次校验、一次布局、一步撤销。内核源页和插入目标均从零开始。
- 固定顺序为纸张、PDF 背景、按序自由对象、历史墨迹、当前笔、交互反馈。自由对象可以互换层级，始终在笔迹下方。图片移动时批注保留原位。以后再讨论批注关联。
- 橡皮只处理墨迹。清空同时移除墨迹、图片和自由 PDF 对象，保留页面背景，一步撤销。改纸张尺寸只改变裁剪范围，删页同时删除背景、对象和笔迹。
- **任何源页仍被引用时，笔记都保留完整 PDF，包括未选中、已从笔记删去的页面。** 阶段 3 在导入界面明确提示“笔记会保存整份原始 PDF。分享笔记时，对方也能获取未显示的页面。”搜索、链接、原有注释与导出范围仍未决定。

**层级决策的来由。** 曾讨论过让图片盖住旧笔迹，并考虑统一对象数组、独立顺序表、记录每张图片前的笔迹数量。最终用户选择固定分层。这样整笔删除、区域切割、撤销和恢复无需维护跨类型顺序，也不会出现图片遮住旧墨迹后橡皮是否穿透的歧义。保留现有 `InkContent` 顺序和当前笔增量路径。未来若做“批注随图移动”，单独设计关联关系。本阶段没有自动附着、组合或统一层级表。

## 阶段 1 代码入口与约束

| 接入点 | 已有行为及调用约束 |
| --- | --- |
| [页面内容](../crates/core/src/document.rs)与[媒体类型](../crates/core/src/media.rs) | `PageContent` 含 `ink` 和 `media`。通过 `canvas.media(page)` 读 `background()` 和由后向前的 `objects()`。无限画布用索引 0，虽然 `layout().page_count()` 为 0，仍有一个内容容器。分页背景不能作为普通对象选中或移动。 |
| 资源与对象 | `Resource::new(Kind, Vec<u8>)` 计算 SHA-256，放到工作线程调用。`ResourceId` 标识原件，`ObjectId` 标识一次放置，撤销保留对象标识，重开可重新分配。`resource.source(page)` 引用零基源页，图片只接受 0。资源由 `Arc` 共享，阶段 5 起按文档复用历史仍持有的原件，无全局常驻资源表。 |
| 变换与裁剪 | `Placement::map` 计算 `origin + x × x_axis + y × y_axis`，`unmap` 做逆变换。`crop` 为变换前源空间的最小、最大角点。分页结果是页内坐标，无限画布结果是世界坐标。对象裁剪与纸边裁剪都要执行。 |
| [会话入口](../crates/session/src/media.rs) | 在发起导入时保存 `Session::media_target(page)`。工作线程返回后用原 `Target` 调 `insert_object` 或 `insert_pdf(target, after, …)`。`after` 决定插在目标页之前或之后。`PdfSheet` 要由调用方提供源页号、纸张尺寸和变换。批量成功后定位到第一张插入页。 |
| 过期与忙碌 | 生成 `Target` 时检查页索引，提交时核对当前布局标识。切到另一画布、替换文档或重排页面后不能向错误目标提交。普通续写不改变布局标识。接触或预览期间也拒绝提交。返回 `None` 或 `false` 未区分原因，抬笔后仅可对仍有效的原目标重试，不能自动改投当前页。 |
| 拖动与历史 | `begin_preview → update_preview → commit_preview` 只提交一次，`cancel_preview` 或未变动保留重做。`Session::preview()` 是临时显示数据，当前文档手动快照在预览期间会拒绝，恢复捕获只看到已提交状态。删除和调层用 `remove_object`、`reorder_object`。[页面批量操作](../crates/core/src/pages.rs)和[编辑历史](../crates/core/src/history.rs)复用文档撤销栈。 |

### 文件与恢复

- [V2 容器](../crates/core/src/storage/container.rs)按首次引用顺序保存资源索引、页内对象、完整 V1 墨迹流和原始附件。`DOCUMENT_FORMAT.version` 为最高可读版本 2。删除最后一个媒体引用后，下次保存仍可写 V1，历史里持有的原件不进入正式文件。旧客户端会拒绝打开 V2。格式细节见[技术设计](technical-design.md#原生文档与保存)。
- `prepare_import` 估算包含切口和新增页面的完整文件大小，超过 1 GiB 或同一摘要的资源类型冲突时拒绝导入。文件大小限制不能替代解码内存预算。`Snapshot::save` 分块写出原件，`Snapshot::encode` 会生成整份字节数组。快照持有原件引用，后台保存成功只确认采集时的保存点。
- [恢复日志](../crates/core/src/storage/recovery.rs)首次引入媒体时原子更换基础快照，附件先写入 `<日志名>.assets/`，再写引用。连续写字只追加墨迹，结构变更写媒体索引。达到 256 批或约 8 MiB 增量后，下次变化重建基础快照，替换成功后才回收旧附件。截断尾部或后续帧附件损坏时保留此前完整记录，基础快照缺件则拒绝恢复。
- [Windows](../apps/windows/Recovery.cs)恢复时原地接管日志并持有原实例锁，同一实例的两份画布可共用锁。避免单独移动 `.snr` 导致附件失联。[Android](../apps/android/app/src/main/java/com/pacelai/stonenote/DocumentStore.kt)仍先将 URI 读入私有暂存，读取结束即可删除，覆盖保存另需回滚副本和回读校验。两端清理恢复记录时都需处理附件。

### 阶段 1 验证与边界

阶段 1 只验证文档结构和资源完整性。`Resource::new` 不解析文件，`Kind::Pdf { pages }` 的页数由调用方声明。原件连续驻留内存，V1 墨迹完整编码，历史仍无限额。真实大文件、低内存设备、Windows 原生恢复弹窗和突然断电待实测。

~~~powershell
cargo test --locked -p stonenote-core -p stonenote-session
cargo test --locked --release -p stonenote-core --test media large_resource -- --ignored --nocapture
~~~

- 本机 Windows Release 一次合成测试，300 页共享 64 MiB 原件。文件 67,144,427 字节，快照 0.021 ms，后台保存并等待完成 43.65 ms，打开 33.66 ms。进程峰值工作集约 134 MiB，测试目录采样峰值约 128 MiB，包含正式文件和独立恢复副本。单次新增笔迹增量 223 字节，移页增量 35,600 字节。测试不解码、不绘制，也不包含 Android 覆盖备份。
- [内核测试](../crates/core/tests/media.rs)覆盖多处引用、V2 往返、切口、失效引用、附件损坏、写入失败、截断、压缩及撤销后再次持久化。[会话测试](../crates/session/tests/media.rs)覆盖双文档、预览和过期导入。十万笔内核和 DX12 离屏回归通过。
- Windows 发布及 Android 双 ABI 调试构建通过。API 37 x86_64 只读模拟器常规测试 18 项通过，分别用 V1 与 V2 执行[跨端往返](android-app-handoff.md#跨端文件回归)。Windows 用 Rust 共享会话核对，Android 实际编辑器续写，移除新增笔后与原文件逐字节一致。PNG 来自仓库，PDF 为不解码的占位字节。没有验证真机或媒体像素。

### 本机复现提示

本轮 `scripts/build.ps1 -Test` 跑通 116 项 Rust 常规测试和 1 项本地笔迹回放，另行运行了十万笔内核、DX12 离屏及上面的媒体压力测试。Android 构建时发现默认 `ANDROID_HOME` 指向单独的 platform-tools 目录，一个 Android Studio 的 JBR 缺少 `lib/jvm.cfg`。下列设置只作用于当前 PowerShell 进程。换机器或工具链更新后先核对实际路径。

~~~powershell
$env:JAVA_HOME = "$HOME\.gradle\jdks\eclipse_adoptium-25-amd64-windows.2"
$env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk"
$env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
$env:Path = "$env:ANDROID_HOME\platform-tools;$env:Path"
Push-Location apps/android
try {
    .\gradlew.bat --offline :app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest
} finally { Pop-Location }
~~~

跨端验证使用临时只读模拟器，结束后已关闭。复测时先核对 `adb devices`，仅向专用模拟器发送测试文件。按 Android 交接文档分别跑默认 V1 和设置 `STONENOTE_INTEROP_MEDIA=1` 的 V2 两轮，输出目录分开。

## 阶段 2 工作顺序与验收

### 2A 已完成解码和离屏合成

- [共享解码](../crates/media/src/lib.rs)接受文档中的 `Source`。核对文件类型、PDF 实际页数、尺寸和预算。输出左上原点、Y 向下的预乘 RGBA8。图片使用 image 0.25.10 的 PNG 和 JPEG 解码器，按 EXIF 校正一次，源坐标为校正后的像素。[PDF](../crates/media/src/pdf.rs) 采用白底，Hayro 已处理 CropBox、旋转和 Y 翻转。源宽高为旋转后的尺寸乘以 `UserUnit × 96 / 72`，与输出分辨率无关。默认放置无需再换算。
- [渲染器](../crates/render/src/media.rs)通过 `Scene::replace_media` 一次接收一组完整像素，按摘要、声明类型及页数、源页匹配。按纸面、背景、自由对象、墨迹、交互反馈合成。先在源空间裁剪，再做仿射变换，最后按纸边裁剪。图像在插值前预乘透明度，采样限于与裁剪范围相交的像素。已有墨迹及当前笔保持原合成顺序。
- [解码测试](../crates/media/tests/decode.rs)生成透明 PNG、带 EXIF 的 JPEG 和有独立颜色锚点的双页 PDF。另测本机 CTeX 手册第 6 页、模拟扫描页与缺字样本。2A 当时前八行各四个中文探测格均有像素，第九行 Arial 全空。非空检查不能确认字形正确。此问题在 2A.5 已修复。[离屏测试](../crates/render/src/tests/media.rs)覆盖无限画布、空白页、混合纸张、对象重叠、旋转裁剪、普通笔与正片叠底、自交、擦除、调层、清空、撤销和 V2 重开。逐笔对照允许每通道差 1。
- 本机 Release 工作区 122 项常规测试、独立实验 6 项、无媒体十万笔内核与 DX12 回归、Android arm64-v8a 和 x86_64 原生库构建通过。本步没有测试 APK、模拟器或真机，尚无媒体书写性能结论。

~~~powershell
cargo test --locked --release --workspace
cargo test --locked --release -p stonenote-media --test decode local_pdf_samples -- --ignored --nocapture
cargo test --locked --release -p stonenote-core --test stress -- --ignored --nocapture
cargo test --locked --release -p stonenote-render --lib hundred_thousand -- --ignored --nocapture
~~~

本地样本在忽略目录 `out/media-bench/tmp/pdfs/{ctex,scan}.pdf` 和 `out/media-bench/fonts2/zh.pdf`。阶段 1 跨端样本中的 PDF 仍是占位字节。新测试仅使用可信输入。整页基准默认限制原件 128 MiB、单幅像素 64 MiB、单边 8192 px，替换的一组纹理合计最多 64 MiB。这些是临时预算，不限制 Hayro 内部全部分配，也不改变文件格式上限。

### 2A.5 已修复 Arial 中文回退

- 根工作区使用[本地 Hayro 补丁](../third-party/hayro/README.md)。简繁中文 CID 的 Arial 别名在缺少可用嵌入字体时进入本机字体匹配。其余标准字体、日文、韩文和 Identity 字符集保留原逻辑。[混排测试](../crates/media/tests/support/fonts.rs)覆盖简繁体、子集前缀、粗体和同页英文 Arial、Helvetica。正式字体匹配仍在共享媒体层。
- 本机九行样本每行 16 个字格均有内容，目检第九行中文、π 和数学符号恢复。前八行、CTeX 手册第 6 页和模拟扫描页的像素校验值与修复前一致。需要保留预览时，给上面的本地样本测试设置 `STONENOTE_FONT_PREVIEW`，指向忽略目录中的新 PNG 文件。真实字体取决于设备，未覆盖所有生僻字。
- 工作区 Release 常规测试 125 项、独立原版实验 6 项及 Android 双架构原生库构建通过。繁体只验证请求传递，未实测 Android 字形。

### 2B 已完成共享后台任务、缓存和局部刷新

- [后台任务](../crates/media/src/tiles.rs)每个启用的场景有一个工作线程，至多一个任务在途，包含已完成待接收的结果。只从当前需求中选择下一项。相同源页连续请求复用解析器、字体设置、Hayro 缓存和最近一张图或一条横带，空闲两秒释放。取消使迟到结果失效，已经开始的解码可继续执行到返回。CPU 图块按最近使用时间淘汰，上限 32 MiB 和 256 块。
- [视口调度](../crates/render/src/media/stream.rs)按纸边和对象裁剪反算可见源区域。图片使用原始分辨率，PDF 按对象轴长、视口缩放和 DPI 向上取二次幂档，大页先补长边 508 px 的预览，再补可见高清块。缩放时可沿用已上传的旧图。键包括摘要、类型及声明页数、源页、栅格宽高、块位置，渲染和字体设置按工作线程隔离。每帧最多上传 1 MiB 媒体像素，内部 508² 加每边至多 2 px 供插值。GPU 像素上限 64 MiB、最多 256 块，当前需求最多 256 项。超预算时保留可容纳的子集，可能留白或只有预览，暂不预取。
- [局部重绘](../crates/render/src/lib.rs)合并图块新增和淘汰影响的屏幕矩形，按原顺序在这些区域恢复纸张、对象和相交的已完成墨迹。保留当前笔覆盖率时，按需另用一张视口大小的 R8 遮罩重放历史。和到图同帧抬笔的笔迹只完成一次。最终仍整帧呈现。没有改动文档编辑版本、输入规则、文件格式或原生宿主。
- [扫描页复测](../crates/media/tests/tiles.rs)用 2A 的整页像素作对照。本机模拟扫描页直接平移栅格原点分块，2173×3072 和 2897×4096 分别有 10,363 和 20,206 个像素最大通道差值超过 1，接缝附近分别为 68 和 418 个。固定横向原点、保留整行宽度后，两组均逐像素一致。1449×2048 采用整页后切块，也逐像素一致。阶段 0 的缩放取整和图块步长不同，不能直接比较差异数。
- PDF 输出缓冲在 16 MiB、单边 8192 px 内时走整页切块，其余宽度不超过 8192 px 的页面按需绘制高至多 512 px 的横带。更宽时直接绘制可见块，**超宽扫描页仍有采样误差风险**。图片仍受 2A 解码限制。以上均为实验预算，不包含 Hayro 内部资源、解码临时分配、GPU 对齐和在途提交。2C 补测了两个宿主进程的峰值，低内存设备待测。
- [DX12 离屏回归](../crates/render/src/tests/media.rs)覆盖快速缩放、迟到结果、撤销、重开、切换画布、尺寸变化、坏源、透明图重复放置、页边裁剪、当前笔与同帧抬笔、擦除恢复和缓存淘汰。10240×5120 合成 PDF 平移测试覆盖超宽直接分块。与整页逐笔合成的比较允许每通道差 1。工作区 Release 常规测试 133 项、独立实验 6 项、上述本地扫描及字体样本、无媒体十万笔内核与 DX12 回归、Android 双架构原生库构建通过。2B 当时未测 APK、模拟器、真机及含媒体书写帧耗时。

复测时沿用 2A 的命令，另加以下两项。Android 仍用上面的进程环境设置，在 `apps/android` 执行 `.\gradlew.bat --offline :android-runtime:nativeInk`。

~~~powershell
cargo test --locked --release -p stonenote-media --test tiles local_scan -- --ignored --nocapture
cargo test --locked --release -p stonenote-render --lib color::media
~~~

### 2C 已接入两端按需刷新

- [Windows 帧循环](../crates/ffi/src/lib.rs)用独立原子标记合并完成信号，弱引用只唤醒仍在使用的会话。与输入共用 [WinUI DispatcherQueue](../apps/windows/MainWindow.xaml.cs)。绘制前取走标记，呈现期间到达的信号留到下一帧。有可上传缓存时立即排下一次调度，取帧失败才走原有重试。F12 显示呈现次数、本帧上传量、纹理字节、等待及失败状态。
- [Android JNI](../crates/platform-android/src/bridge.rs)为每个表面创建非阻塞 eventfd。解码线程和 [InkRenderer](../apps/android/android-runtime/src/main/java/com/pacelai/stonenote/runtime/InkRenderer.kt)各持一份描述符。绘制线程在消息队列收到可读事件时清计数、请求一次 vsync。销毁时注销监听并关闭读端，旧回调不访问新表面或 Java 对象。`open` 成功时返回由 Kotlin 接管的描述符，负数失败。`draw` 保留负数失败和零重试，正数表示已呈现，位 1 表示还有缓存待上传，位 2 表示等待后台，位 3 表示失败或受限，高于位 3 的部分为上传字节数。
- 共享层仍只负责内容、解码和显示。两端仅在成功提交呈现后确认 `presented()`，相同尺寸下重新配置失效表面时清理场景，保留编辑会话。两端恢复、导入和选择语义没有变化。

**本机一次测量。** 下表为冷媒体缓存。预览指首幅低分辨率图，高清指当前视口所需的全部图块完成。两端宿主从打开测试笔记前开始计时，到相应帧提交返回。离屏从首次有媒体的渲染开始，等待 GPU 完成。两种口径都不含屏幕发光延迟。

| 验证环境 | 预览 / 高清 | 连续合成笔输入的帧耗时 | 预算与峰值 |
| --- | --- | --- | --- |
| Windows 临时隐藏 WinUI 宿主，DX12，1116×618，175% | 16.28 / 66.04 ms | 此项未模拟笔输入 | 单帧媒体上传最多 1 MiB，进程峰值工作集 293.6 MiB |
| DX12 离屏 1920×1080，CTeX 手册第 6 页 | 27.22 / 134.04 ms | P50 0.315，P95 0.545，最大 1.959 ms | 超过 8.33 ms 为 0/240，单帧上传最多 1 MiB |
| 同上，模拟扫描页 | 60.47 / 209.23 ms | P50 0.310，P95 0.577，最大 1.586 ms | 超过 8.33 ms 为 0/240，单帧上传最多 1 MiB |
| API 37 只读模拟器，Vulkan 主机 GPU，2400×820，60 Hz | 52.14 / 481.35 ms | P50 4.05，P95 9.75，最大 12.38 ms，23 帧含上传 | 超过 16.67 ms 为 0/181，上传最多 1 MiB，VmHWM 299.7 MiB |

- [离屏测量](../crates/render/src/tests/media.rs)预热设备，1000 笔透明普通笔与正片叠底交替，120 Hz 合成输入，每帧追加 3 点，验证始终只新增 3 段。以左上 508² 含文字区域首次达到目标分辨率作为可读时间的近似值，手册 42.69 ms，扫描页 117.50 ms。参考图该区域分别有 4296 和 4704 个红通道低于 180 的像素。未做主观可读性评测。
- 两端共用含青色 PDF、透明 PNG 和一笔红色墨迹的 V2 测试笔记。临时隐藏 WinUI 测试使用本版 DLL，绕过选文件窗口，在窗口缩放和两次切换画布后检查 600 ms 无新增呈现、无标星、无撤销或重做项、另存字节一致。临时宿主位于忽略目录，不属于正式构建。没有模拟 DX12 硬件丢失。
- [模拟器测试](../apps/android/app/src/androidTest/java/com/pacelai/stonenote/CanvasTest.kt)用 PixelCopy 核对 PDF、透明叠色和历史笔迹。重建 Activity 和 Vulkan 表面后再检查像素、400 ms 空闲停帧、历史和保存字节。再次重建后发送 180 次合成移动并撤销，验证回到未修改状态。计时为绘制线程调用 JNI 到提交返回，内存为整个测试进程峰值，包含测试位图等开销。
- Release 工作区 134 项常规测试、1 项本地笔迹回放、Windows 发布、Android arm64-v8a 与 x86_64 原生库、正式应用与 Tablet Bench 调试构建、正式应用单元测试通过。模拟器常规 instrumentation 报告 19 项，另行启用媒体测试和 V2 跨端往返各通过一次。跨端往返仍含占位 PDF，只验证存储。本轮按用户要求仅测试 Windows 和模拟器，**未测真机**。模拟器已关闭。

复测用以下命令。Android 先按前文构建，在专用模拟器安装调试 APK 和测试 APK。使用当前模拟器的实际序列号，避免向已连接真机发命令。

~~~powershell
cargo test --locked --release -p stonenote-render --lib media_while_writing -- --ignored --nocapture
$env:STONENOTE_INTEROP_DIR = Join-Path (Get-Location) 'out/MediaStage2C'
cargo test --locked --release -p stonenote-render --lib export_media_note -- --ignored
$emu = 'emulator-5586'
adb -s $emu push "$env:STONENOTE_INTEROP_DIR/media.stonenote" /data/local/tmp/media.stonenote
adb -s $emu shell run-as com.pacelai.stonenote mkdir -p files
adb -s $emu shell run-as com.pacelai.stonenote cp /data/local/tmp/media.stonenote files/media.stonenote
adb -s $emu shell am instrument -w -e media true -e class 'com.pacelai.stonenote.CanvasTest#mediaWakeRecreateAndWrite' com.pacelai.stonenote.test/androidx.test.runner.AndroidJUnitRunner
adb -s $emu logcat -d -s MediaTest:I
~~~

### 阶段 3 原生插入与对象交互

- [WinUI](../apps/windows/Media.cs) 和 [Compose](../apps/android/app/src/main/java/com/pacelai/stonenote/MediaDialog.kt) 从「文件 → 插入图片或 PDF…」进入。选择文件前保留实际布局编号和中心页。分页文档可修改目标页号，自由对象放入该页或无限画布，背景插入目标页之前或之后。PDF 导入界面首屏提示保存整份原件的分享风险。Android 使用临时读取权限，复制到私有缓存，解析完成后清理缓存文件。Activity 重建时 ViewModel 保留待确认任务。
- [后台探测](../crates/media/src/import.rs)按内容识别 PNG、JPEG、PDF，校验图片解码和方向，读取 PDF 真实页数与尺寸，在工作线程计算摘要。单原件暂限 128 MiB，图片最长边 8192 像素、像素数据 64 MiB。PDF 只探测页面元数据，不能保证所有内容都能绘制。导入错误由原生弹窗提示，显示受限或失败时 Windows 文件按钮显示感叹号和悬停说明，Android 显示短消息。预算与提示仍可按真机验证调整。
- [共享插入](../crates/session/src/media/insert.rs)用布局编号复核原目标，拒绝过期、忙碌和无效页码。用户页码从 1 起，支持中英文逗号和升序闭区间，允许重复，例如 `2,1-2`。单次展开暂限 10000 页，避免短字符串产生超大列表。自由对象只接收单页，初始保持原比例，最长按可见区域各边的 75% 缩小，完全离屏的目标纸页会切换到整页。背景按源页尺寸原比例插入，一步撤销。
- [共享选择](../crates/session/src/media/selection.rs)与笔、橡皮预设分开。自由对象插入后自动选中，也可按箭头工具或 Windows 的 V。用笔尖、鼠标或 Android 单指从顶层自由对象向下命中，按裁剪后的矩形判断，透明像素也属于对象。拖动移动，拖角等比缩放，按钮支持顺时针旋转 90°、上下调一层、删除。只在所属页内变换，不自动换页。背景不参与选择，批注保持原位。Windows 用 B 或 Esc 返回书写，Android 可再点箭头返回原工具。双指导航、取消和失焦放弃拖动，单击与取消保留重做。
- [渲染器](../crates/render/src/media.rs)只回传已绘制对象的源尺寸。预览变换同时用于选块和合成，合并新旧位置的受损区域，只重放相交笔迹。[选框](../crates/render/src/selection.rs)在当前笔之后按纸边裁剪。没有修改 V1、V2、恢复格式和笔采样协议。Windows 的 `PageInfo` 新增布局编号，Android 页信息的无限画布也回传真实编号，原生库要与对应客户端一起更新。

**本机验证。** 工作区 Release 常规测试 140 项、笔迹回放 1 项、格式检查和 Clippy 通过。[会话测试](../crates/session/tests/objects.rs)覆盖批量页序、过期目标、裁剪和层级、手指拖动、转双指取消、缩放和历史。DX12 离屏测试检查移动、移出视口再还原、选框和相交墨迹。另跑阶段 2C 的合成书写测试，手册与扫描样本 P95 分别为 0.412 和 0.621 ms，各 240 帧都在 8.33 ms 内。此数据不代表拖动帧耗时或真实输入延迟。

Windows 发布目录为 `out/MediaStage3/windows`。临时隐藏 WinUI 宿主绕过系统选文件，调用本版导入对话框并触发确认，检查 PNG、单页 PDF、自动选中、旋转、删除、背景批量插入和撤销。Android 双 ABI 调试构建、单元测试、Tablet Bench 构建通过。API 37 只读模拟器启用媒体和 V2 跨端样本后 21 项 instrumentation 通过，Windows 共享会话已读回核对。包含 PDF 隐私文字可见、非法页码更正、对象菜单、重建 Activity、PixelCopy 检查单指拖动与撤销。系统文件选择器、真实手写笔、低内存和 Android 真机尚未实测。只使用可信样本。

复测使用上面的 2C 导出命令，现同时生成 `sample.pdf` 和 `sample.png`。阶段 4 还生成 `overlap.stonenote`。将 `sample.pdf`、`overlap.stonenote` 与 `media.stonenote` 一同复制到专用模拟器应用的 `files/` 下。运行 `adb -s $emu shell am instrument -w -e media true com.pacelai.stonenote.test/androidx.test.runner.AndroidJUnitRunner`。验证跨端文件时先按 [Android 交接](android-app-handoff.md#跨端文件回归)生成并推送 V2 样本，再加 `-e interop true`，结束后拉回并核对。

### 阶段 4 媒体显示可靠性与增量渲染

完成[代码质量审查](media-review.md)中的第 1 至 3 项。用户选择加载中和失败时显示占位，允许操作自由对象，优先保证所有可见对象有完整预览。保留透明像素可选、背景不可选、固定图层和抬笔提交一次的规则。第 4 至 6 项见阶段 5。

- [资源](../crates/core/src/media.rs)只在内存中共享新导入时校验过的源尺寸。重开 V2 时由[后台线程](../crates/media/src/tiles.rs)读取图片头和 EXIF，无需先展开全部像素。每个批次最多 32 个源，至多一个 PDF。单个图片失败不会阻塞同批其他图片。未取得可靠尺寸前不猜测范围，无法显示也无法点选。没有修改文件、恢复格式或平台接口。
- [视口调度](../crates/render/src/media/stream.rs)按实际源尺寸排除屏外对象后再占用纹理预算。先探测起始角在屏内的源，优先绘制已知可见对象的完整预览，再处理其他尺寸请求和高清块。预览最长边通常为 508 像素，可见源超过 64 个时降为 256 像素。保留每帧上传 1 MiB、CPU 图块 32 MiB、GPU 像素 64 MiB 和 256 块上限。当预览本身也超过预算，剩余对象显示占位。图片像素解码失败按源记录，PDF 按块记录。后台缩略图仍需要一次原尺寸图片解码，图块预算不包含该临时内存。
- [渲染器](../crates/render/src/media.rs)对图片按原始网格划分区域，每个区域只采样高清块或预乘透明度的预览之一。PDF 仍可叠加不透明图块。蓝灰省略号表示加载中，浅橙感叹号表示暂时无法显示。占位与对象共享变换、裁剪、绘制顺序和命中范围，位于墨迹下方。已显示预览但缺少部分高清块时保留预览和原生受限提示。
- [历史](../crates/core/src/history.rs)仍按原规则递增编辑版本，额外记录最近一次结构编辑是否只涉及单个自由对象。画面参数和布局不变、只前进一个结构版本时，[渲染器](../crates/render/src/lib.rs)修复该对象新旧位置和相交墨迹。适用于插入、移动、调层、旋转、删除及对应撤销和重做。首次插入时补建已有笔迹的可见范围索引。跳过多个版本、同时改变视口、清空或编辑既有墨迹时仍完整重建。分区重绘仍需扫描可见笔迹索引，覆盖大量墨迹的对象可能耗时。

**本机复测。** [DX12 回归](../crates/render/src/tests/media.rs)新增 300 张屏外图片、两张 3200² 透明叠色、损坏像素与裁剪占位、首次插入和历史回放。用审查时相同的本地程序测试 256 张屏外图片时，屏内对象能显示，11 次渲染后空闲。两张不透明大图重叠时，原先露出下层的采样点已显示并选中上层蓝图。

RTX 5080，512 × 320 离屏，8 × 8 图片移动 5 单位，与所有可见单点笔迹均不相交，预热后 21 次提交。3 万笔时提交帧 P50 从审查阶段的 25.62–26.79 ms 降至一次复测的 0.251 ms，P95 为 0.366 ms。另跑阶段 2C 的 1920 × 1080 合成连续书写，手册和扫描页各 240 帧，P95 为 0.415 和 0.424 ms。以上包含等待 GPU 完成，未测屏幕发光、实际输入延迟或密集相交笔迹的拖动性能。

Windows 发布目录为 `out/MediaStage4/windows`。工作区 Release 常规测试 144 项、笔迹回放 1 项、格式与 Clippy 通过。Android 双 ABI、应用与 Tablet Bench 调试构建、单元测试通过。API 37 只读模拟器复测沿用阶段 3 的命令和新增样本。批量插页撤销测试曾在页码回调到达、历史回调尚未到达时提前断言，改为等待两项状态后全套 22 项通过，V2 跨端读回通过，模拟器已关闭。[PixelCopy 测试](../apps/android/app/src/androidTest/java/com/pacelai/stonenote/CanvasTest.kt)核对了透明混合、错误占位、空闲停帧与修改状态。真机、低内存、系统文件选择器和实笔未测。

### 阶段 5 媒体资源生命周期管理

- [恢复日志](../crates/core/src/storage/recovery.rs)跟踪基础快照及其增量引用的摘要，失败时回滚本批新建且确认未被旧记录引用的附件。接管旧日志时若没有引用清单，或完整帧写完后同步失败，保留可能有用的附件。下一次成功替换基础快照或明确删除日志时再清理。启动仅在确认日志不存在时回收，跳过链接、子目录和未知名称。[Windows](../apps/windows/RecoveryFiles.cs)在后台取得对应实例锁后复查，[Android](../apps/android/app/src/main/java/com/pacelai/stonenote/DocumentStore.kt)在进程内串行文件线程排除活跃日志。两端显式删除共用 Rust 入口。
- 每份文档维护[原件弱引用表](../crates/core/src/media.rs)，按摘要和类型复用历史及快照持有的原件。V2 重开与日志恢复都会建立索引。再次导入可补入已探测尺寸。保持撤销深度和文件格式，文件大小预算只计算当前引用。不同原件的历史总量仍无限额，重复导入在工作线程中仍需短暂读取一份新字节。
- [会话](../crates/session/src/documents.rs)安装时交还被替换的画布及其日志游标。两端通过 `StagedDocument` 把原件、历史和恢复索引带回后台释放，保留另一种画布的历史与游标。Windows 打开和恢复都要在工作线程调用 `sn_release_file`。

**复测。** [共享测试](../crates/core/tests/media.rs)覆盖 100 轮导入删除、重做分支丢弃、重开与恢复后复用 PDF、首次发布失败、Windows 锁定旧日志阻止升级、增量失败及孤立附件回收。审查程序的 6 × 8 MiB 合成原件在删除后仅存活 8 MiB，销毁画布后归零。十万笔后台画布换入耗时单次从 4.03 ms 变为 0.0004 ms，两条路径都返回十万笔。计时仅覆盖会话交换，未统计文件解码、重绘和后台析构。

本机 Windows Release 常规测试 152 项、笔迹回放、64 MiB 大原件测试、格式与 Clippy 通过。发布目录为 `out/MediaStage5/windows`。临时 C# 程序在隔离目录调用本版 DLL，验证独占锁争用、释放后清理、保留其他文件及日志、显式删除和后台释放。Android 双 ABI 调试构建和单元测试通过，API 37 只读模拟器启用媒体与 V2 跨端回归共 23 项通过，Windows 读回通过。未模拟突然断电、完整 WinUI 弹窗流程或真机实笔。

### 维护显示链路时容易遗漏的地方

- 在场景所属线程调用 [Scene::enable_media(wake)](../crates/render/src/media/stream.rs)。工作线程的回调只发唤醒信号，避免强持有已销毁的宿主。由场景线程在 `render` 内非阻塞接收和上传。每次绘制后检查 `media_status()`，`needs_frame` 表示还有缓存可上传，应再排一帧。仅 `waiting` 时等唤醒，无需轮询。还可读本帧 `uploaded`、`gpu_bytes`、`cached_bytes`、`failed` 和 `limited`。唤醒可能早于当前帧结束，宿主应避免丢信号，单独请求显示刷新，不改 `edit_revision`。
- 布局标识或表面尺寸变化时取消在途任务，撤销、移出视口或切档后重新核对需求。场景复用且表面同尺寸更换时调用 `Scene::clear()`，取消旧任务并清 GPU，保留可按内容复用的 CPU 图块。设备重建时在新场景启用，字体策略变更时重新启用以清空两级缓存。2A 的 `replace_media` 仅供整页参考，会关闭后台模式。
- [Windows 帧循环](../crates/ffi/src/lib.rs)经 [DX12](../crates/platform-win/src/dx12.rs) 提交，[Android 绘制线程](../apps/android/android-runtime/src/main/java/com/pacelai/stonenote/runtime/InkRenderer.kt)经 [JNI 与 Vulkan](../crates/platform-android/src/bridge.rs) 提交。后台任务完成时要唤醒对应宿主，让会话线程接收结果并请求重绘。只有成功呈现后调用 `presented()`。页面导入用的 `Target` 无法单独判断纹理请求是否过期，仍需核对源页、分辨率和当前显示表面。
- [Android 构建脚本](../apps/android/android-runtime/build.gradle.kts) 已将 `media` 纳入 `nativeInk` 输入。独立 `media-bench` 的依赖锁文件也已更新。

### 技术方案与选型依据

**模块边界。** `stonenote-media` 负责解码、本机字体匹配、后台任务和 CPU 图块缓存。让 `core` 保持独立于 Hayro 与 GPU，[session](../crates/session/src/lib.rs) 继续单线程管理编辑命令和临时状态，[双文档管理](../crates/session/src/documents.rs)保留每份画布的恢复游标。`ink` 只处理笔迹。[render](../crates/render/src/lib.rs) 管理 GPU 纹理、文档合成与同帧选框。工作线程只交回不可变结果，宿主唤醒会话线程按需重绘，静止后停止提交。

**坐标与调度。** 沿用 [Layout::visible](../crates/core/src/layout.rs) 与页边裁剪。世界和页内坐标用 f64，减去摄像机后再转 f32。PDF 默认每英寸 72 点，画布每英寸 96 单位，处理 CropBox、旋转、Y 轴及非默认 UserUnit，防止重复变换。实验长边 2048 px 仅用于比较。正式分辨率由对象变换、缩放与 DPI 决定。

**缓存策略。** [栅格化实验](../media-bench/src/raster.rs)用 `render_into` 直接画区域，每次调用仍解释页面。低倍率且在预算内优先整页或合并相邻缺块，高倍率仅画可见区域。平移缩放先显示旧纹理，优先补可见缺块，再补高清和预取。缓存键包含资源版本、源页、分辨率档、块位置与渲染设置，字体策略变化需失效。用文档和表面代次拒绝过期结果，重建表面时保留会话。Hayro 的 `RenderCache` 按 PDF 隔离，含 `Rc<RefCell<_>>`，在所属工作线程复用。分别限制解码、队列、每帧上传和 GPU 常驻字节。512²、1024²、2 px 边距和每帧 1 MiB 都是实验参数。

**彩色合成。** 现有[渲染计划](../crates/render/src/plan.rs)和[合成器](../crates/render/src/composite.rs)把纸面与历史墨迹合在不透明底图。高清块到达只改变显示，不能产生编辑或反复重建全部旧笔迹。[实验着色器](../media-bench/src/combine.wgsl)仅适用于白底黑笔。普通笔与正片叠底荧光笔需按原顺序和实际背景计算。2B 采用局部重绘，沿用原有逐笔混合方式，用[逐笔参考测试](../crates/render/src/tests/color.rs)核对量化误差、交叉叠色、自交、擦除、撤销与带透明度的图片，再根据显存和帧耗时选型。

## 阶段 0 证据与未解决项

详见[实验记录与复现方法](../media-bench/README.md)。下表为本机 Windows Release 观测值，CPU 为 Core Ultra 7 270K Plus，GPU 为 RTX 5080。Android ARM64 和 x86_64 仅通过编译检查，真实设备书写和 macOS 未验证。

| 实验 | 结论及边界 |
|---|---|
| 中文手册 202 页 | 两种分块相对 Hayro 整页的最大通道差值为 1。第 6 页整页、512 分块、1024 合并 P50 分别为 5.08、10.37、6.55 ms。只有抽查页做了独立视觉核对 |
| 模拟扫描页 | 相同顺序 P50 为 56.62、611.07、207.49 ms。512 分块有 289 个像素差值大于 1，最大 214，仅 1 个在接缝带。原因未定位，优先排查重复图像处理与采样坐标 |
| [导航](../media-bench/src/navigation.rs)及 [DX12 离屏](../media-bench/src/gpu.rs) | 手册第 6 页同步补块最慢 24.74 ms。黑笔合成输入每组 240 帧，补图组手册、扫描页 P95 分别为 0.748、0.876 ms，均无超 8.33 ms 工作帧。后台重复生成同样内容，未测真实显示延迟、高清首次到达、连续捏合或彩色笔 |
| [字体匹配](../media-bench/src/fonts.rs) | 本机 320 个字体家族，索引初始化中位数 1.52 ms。九行样本前八行可读，包含粗体、别名与 TTC 索引 1。首次自动绘制约 59 ms，进程工作集相对初始增加约 93 MiB，包含画布和渲染开销。仅按字体请求回退，无法保证每个生僻字有字形 |
| Arial 边界 | 官方 hayro-font 0.6.0 对声明 Arial 的中文 CID 请求先归类为 Helvetica，中文和 π 空白、部分符号错绘且零警告。临时副本仅让缺失字体的 GB1/CNS1 请求保留字符集信息，第九行恢复，前八行像素不变。独立实验仍使用官方版本，主工程在 2A.5 收窄补丁至中文 CID 的 Arial 别名 |

正式 PDF 接入前，复测扫描件、字体边界、彩色合成、快速缩放、低内存和 Android 真机后台保存并发。正式处理外来文件还需限制资源消耗，实验目前仅用于可信样本。

## 阶段 0 实验复现

在仓库根目录用 PowerShell 执行。首次构建需要取得依赖，复现完整样本见 [Media Bench](../media-bench/README.md)。本机已有的输入与截图位于被忽略的 `out/media-bench/`，其中 `cid-check/` 仅是临时对照副本。以仓库 `media-bench/Cargo.toml` 构建结果为准。

~~~powershell
git status --short --branch --untracked-files=all
cargo test --manifest-path media-bench/Cargo.toml --release --locked
cargo run --manifest-path media-bench/Cargo.toml --release --locked -- fonts
cargo run --manifest-path media-bench/Cargo.toml --release --locked -- nav text
cargo run --manifest-path media-bench/Cargo.toml --release --locked -- gpu text 1 240
cargo check --manifest-path media-bench/Cargo.toml --locked --target aarch64-linux-android --target x86_64-linux-android
~~~
