# Android 编辑器开发与验证

正式包 `com.pacelai.stonenote` 与 [Tablet Bench](../apps/android/tablet-bench/README.md) 独立安装，共用 `:android-runtime`。构建要求、工具操作和恢复入口见 [README](../README.md#android-工程)。

## 画布与输入

- [MainActivity](../apps/android/app/src/main/java/com/pacelai/stonenote/MainActivity.kt) 通过 Compose 的 AndroidView 绑定 SurfaceView。CanvasModel 在 Activity 重建时保留绘制线程，退出时停止线程。
- [InkRenderer](../apps/android/android-runtime/src/main/java/com/pacelai/stonenote/runtime/InkRenderer.kt) 统一管理 HandlerThread、Choreographer、表面销毁同步与重试。首次 present 成功后才报告就绪。每个表面独立监听 eventfd，在解码完成后按需请求下一帧。静止时不持续绘制。见[媒体显示和模拟器验证](media-handoff.md#2c-已接入两端按需刷新)。
- [JNI](../crates/platform-android/src/bridge.rs) 在绘制线程管理 Session 和 Renderer。表面销毁时结束当前接触并释放 GPU 资源，重建后重新绘制原会话。
- [文档栏](../apps/android/app/src/main/java/com/pacelai/stonenote/EditorBars.kt)常驻文件、画布、手指书写和布局入口。切换到分页时在同一行显示页面控件，窄屏将翻页、新增页和缩放收入页码旁的菜单。清空需确认且可撤销。
- [双工具栏](../apps/android/app/src/main/java/com/pacelai/stonenote/ToolbarCommands.kt)共用命令与高亮。两种笔和两种橡皮的当前参数保存在会话中。点快捷色时，CanvasModel 根据共享会话返回的选区信息决定调用选区改色或应用书写预设。批量改色、改宽度与撤销仍由共享会话执行。
- 压感笔独立设置最小和最大笔宽，范围均为 0.1～32 dp。调节时以正在操作的一端为准，保持最小值不大于最大值。三档粗细保存最大笔宽，切换时按当前比例调整最小笔宽并取到 0.1 dp。压感过滤先于文档压感映射执行。JNI 的 `NativeInk.edit` 在 `width` 和 `time` 之间传入 `minWidth`，两端必须配套构建。
- [自由栏](../apps/android/app/src/main/java/com/pacelai/stonenote/EditorLayout.kt)在平板宽窗口默认上方居中，手机和窄窗口默认下方居中。手柄位置按剩余可用距离保存，拖动和四边贴靠都保持 SurfaceView 的位置和尺寸。选区栏按自由栏的实际位置避让，侧边贴靠时可横向滚动。只有拖动中的贴靠预览会标出目标边缘。
- [自定义编辑器](../apps/android/app/src/main/java/com/pacelai/stonenote/ToolbarEditor.kt)维护两栏的共同草稿。应用后由 [ToolbarState](../apps/android/app/src/main/java/com/pacelai/stonenote/ToolbarState.kt) 写入本机 `toolbars-v1` 偏好，同时保存显隐、锁定、折叠、方向、贴靠和相对位置。长按替换的快捷色和三档粗细单独保存，布局和预设均不进入文档历史。
- [PenRenderer](../apps/android/android-runtime/src/main/java/com/pacelai/stonenote/runtime/PenRenderer.kt) 负责笔尖按下时请求即时分发，复制系统样本和滑动阈值，在绘制线程串行提交输入和命令。长按菜单由 Android 界面识别并中断对应输入。[共享手势](../crates/session/src/touch.rs)处理手写笔优先、延迟落墨、单指平移、双指缩放和抬指后的导航，直接读取当前工具与输入模式。
- [采样缓冲区](../apps/android/android-runtime/src/main/java/com/pacelai/stonenote/runtime/PointerBuffer.kt)与 [Rust 解码](../crates/platform-android/src/pen.rs)共用每行 32 字节的协议。笔与单指批次保留纳秒时钟、浮点坐标、原始压力和历史点。末字节的第 0、5、6 位分别表示倾斜有效、主键和副键。按钮状态仅来自当前事件。
- `NativeInk.push` 的 `contacts = -1` 沿用笔与 Tablet Bench 的采样布局。手指批次在采样行后追加 `contacts` 对物理像素坐标，每对两个原生字节序的 Float，抬起的指针不计入。多指导航使用当前帧的位置，Rust 平台层统一换算显示密度。Kotlin 与动态库须配套构建。
- [共享输入](technical-design.md#共享输入规则)按落笔状态决定临时擦除或平移。笔端切换可能导致 Compose 发送不带原设备信息的取消事件，此时清理当前输入。侧键操作及硬件差异见[实测记录](pen-side-buttons.md)。

## 分页与文档

- [插入图片和 PDF](media-handoff.md#阶段-3-原生插入与对象交互)沿用系统选择器和私有暂存。无限画布与分页文档均回传实际布局编号。[选择工具](element-editing.md)激活时可单指点选、拖动选区或操作手柄，框外单指拖动平移画布，双指导航取消未提交的单指变换。手指书写开关保留原值。选区存在时绘制线程读取选框信息，仅在其变化时通知 Compose 更新悬浮栏。原件在文件线程持有，确认或取消后释放暂存任务。

- [顶部菜单](../apps/android/app/src/main/java/com/pacelai/stonenote/EditorBars.kt)的「画布」菜单可在无限画布和分页文档之间切换。两份文档分别保留内容、视口和编辑历史，共用书写工具。首次切换使用本地分页模板，未设置时得到一张纵向 A4 纸。清空本页与删除整页分别确认，至少保留一页。
- [纸张样式](paper-styles.md)使用 [PaperEditor](../apps/android/app/src/main/java/com/pacelai/stonenote/PaperEditor.kt) 保留预览草稿。[面板](../apps/android/app/src/main/java/com/pacelai/stonenote/PaperPanel.kt)按可用空间在右侧栏与底部面板间切换。预览标题栏按固定栏显隐保留原高度，避免切换模式时重建 Vulkan 表面。
- [页面管理](../apps/android/app/src/main/java/com/pacelai/stonenote/PageControls.kt)包括翻页、点页码跳转、适应页宽、整页、同尺寸新增、前后插页、移动到指定位置、删除、五种预设纸张和自定义宽高。页面设置遵循视口中心页。翻页、平移与缩放不进入撤销历史。纸张横竖互换只改变边界，笔迹不旋转。
- [Android 页面桥接](../crates/platform-android/src/pages.rs)复用共享会话的文档切换、排版、裁剪、跨页擦除及历史规则。Windows 与 Android 共用当前页判定和毫米尺寸校验。JNI 通过独立的 32 字节缓冲区传递布局编号、当前页、页数与毫米尺寸，不改动笔采样协议。页面命令带来源布局编号，防止过期操作误改其他页。
- [文件菜单](../apps/android/app/src/main/java/com/pacelai/stonenote/FileMenu.kt)调用系统选择器。无限画布和分页文档各自绑定本次会话的 URI。打开只替换同类型，未保存时可先保存、放弃修改或取消。恢复副本不绑定原件。重启后从顶部「恢复」入口按类型和时间选择，稍后处理不会删除记录。
- [文件控制器](../apps/android/app/src/main/java/com/pacelai/stonenote/DocumentController.kt)串行调度文件读写、约 3 秒一次的检查及暂停时的额外检查。[跨线程接口](../apps/android/android-runtime/src/main/java/com/pacelai/stonenote/runtime/NativeDocuments.kt)在绘制线程抓取快照、安装校验通过的画布及确认写入。后台编解码、流复制和日志写入复用 [Rust 文件任务](../crates/platform-android/src/files.rs)。输入协议、即时分发和基于 vsync 的按需渲染保持不变。
- [系统文档提供程序](../apps/android/app/src/main/java/com/pacelai/stonenote/DocumentStore.kt)可能只提供流。先暂存编码结果和旧内容，再写入并回读比对。写入失败尝试恢复旧内容，不能对所有提供程序承诺原子替换。恢复日志独立保存在应用私有的 `noBackupFilesDir/recovery`。最新编辑可能尚未落盘。V4 文件上限 1 GiB，内存与临时空间可能先耗尽。
- [格式定义](../crates/core/src/storage.rs)集中维护扩展名、MIME 类型和版本。新文件优先使用 `.stonenote`，保留 `.bin` 后缀识别，仅接受 V4 内容。已有文件原位保存时保留名称。第三方提供程序的回读、改名及覆盖行为需要实际验证。

## 构建与验证

在仓库根目录运行。首次下载依赖时去掉 `--offline`。

~~~powershell
cargo test --locked -p stonenote-session -p stonenote-platform-android
Set-Location apps/android
.\gradlew.bat --offline :app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest :tablet-bench:assembleDebug :tablet-bench:assembleDebugAndroidTest :tablet-bench:testDebugUnitTest
~~~

共享手势接入后，API 37 主机 GPU 模拟器通过正式应用 25 项常规用例，另用新生成的 V4 样本启用并通过 4 项媒体用例和 1 项跨端往返。覆盖手指取消后重新书写、历史点、单指平移、双指缩放、关闭手指书写后拖动 PDF 对象和撤销。Tablet Bench 通过 8 项常规用例，未运行本地实笔回放。运行器汇总会包含因缺少参数跳过的用例。模拟器合成事件不能验证真机防误触和手写延迟。实笔性能对照见 [Tablet Bench 记录](android-tablet-bench-handoff.md)。

### 双工具栏回归

使用 API 37 主机 GPU 模拟器，手机竖屏启用 `media` 和 `interop` 参数后，正式应用 33 项仪器测试全部通过。另通过 4 项本地单元测试，以及 Windows 侧对两份 Android 续写文档的读回检查。宽屏复测了工具栏，最终构建再次通过四边贴靠、合成笔跨栏与自定义颜色、两栏工具同步三项。宽屏使用同一模拟器调整窗口尺寸和密度，尚未验证实体平板、真实手写笔、掌触和系统分屏。

### 跨端文件回归

在仓库根目录执行。使用已安装本版调试 APK 和测试 APK 的专用模拟器，设置 `ANDROID_SERIAL` 指向该模拟器。下列固定文件名仅用于测试。Windows 端通过 Rust 共享会话和编解码器验证，不经过 WinUI 文件对话框。

~~~powershell
$env:STONENOTE_INTEROP_DIR = Join-Path (Get-Location) 'out/AndroidStage4'
cargo test --locked -p stonenote-session --test android_files export_windows_notes -- --ignored
adb shell run-as com.pacelai.stonenote mkdir -p files
foreach ($kind in 'false','true') {
    adb push "$env:STONENOTE_INTEROP_DIR/windows-$kind.stonenote" "/data/local/tmp/windows-$kind.stonenote"
    adb shell "run-as com.pacelai.stonenote cp /data/local/tmp/windows-$kind.stonenote files/windows-$kind.stonenote"
}
adb shell am instrument -w -e interop true -e class 'com.pacelai.stonenote.CanvasTest#windowsRoundTrip' com.pacelai.stonenote.test/androidx.test.runner.AndroidJUnitRunner
foreach ($kind in 'false','true') {
    adb shell "run-as com.pacelai.stonenote cat files/android-$kind.stonenote > /data/local/tmp/android-$kind.stonenote"
    adb pull "/data/local/tmp/android-$kind.stonenote" "$env:STONENOTE_INTEROP_DIR/android-$kind.stonenote"
}
cargo test --locked -p stonenote-session --test android_files read_android_edits_on_windows -- --ignored
~~~

[Windows 侧测试](../crates/session/tests/android_files.rs)生成含区域擦除切口、正片叠底和 10 MHz 时钟的两种网格纸文档，分页样本还含越界墨迹、横向康奈尔空页和网点新页默认值。[Android 侧测试](../apps/android/app/src/androidTest/java/com/pacelai/stonenote/CanvasTest.kt)在实际编辑器中续写并保存副本。Windows 读回检查新笔纳秒时钟、压力与点数，擦去新增笔迹后编码与原文件逐字节一致。

设置 `$env:STONENOTE_INTEROP_MEDIA = '1'` 并改用独立的 `STONENOTE_INTEROP_DIR`，再执行上面的导出、续写和读回流程即可验证 V4 混合组合。测试使用两个重复 PNG 引用、单页 PDF 对象和分页背景。PDF 是用于存储验证的占位字节。测试结束后用 `Remove-Item Env:STONENOTE_INTEROP_MEDIA` 恢复默认 V4 纯墨迹组合样本。此测试只在专用模拟器上运行。
