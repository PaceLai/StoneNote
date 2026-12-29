package com.pacelai.stonenote.bench

import android.app.AlertDialog
import android.hardware.input.InputManager
import android.os.Bundle
import android.view.InputDevice
import android.view.MotionEvent
import android.view.Surface
import android.hardware.display.DisplayManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import androidx.activity.result.contract.ActivityResultContracts.CreateDocument
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter

class Runs : ViewModel() {
    var mode = Mode.A
    val results = linkedMapOf<Mode, Result>()
    val unsaved = mutableSetOf<Mode>()
}

class BenchActivity : ComponentActivity(), InputManager.InputDeviceListener, DisplayManager.DisplayListener {
    internal lateinit var dashboard: Dashboard
    internal val runs by lazy { ViewModelProvider(this)[Runs::class.java] }
    private val manager by lazy { getSystemService(InputManager::class.java)!! }
    private val capture get() = dashboard.pad.capture
    internal lateinit var ink: InkWorker
    private val displays by lazy { getSystemService(DisplayManager::class.java)!! }
    private var saving = false
    private val export = registerForActivityResult(CreateDocument("text/csv")) { uri ->
        if (uri == null) return@registerForActivityResult
        val records = runs.results.values.toList()
        if (records.isEmpty()) return@registerForActivityResult message("记录已失效，请重新采样")
        saving = true
        update()
        Thread {
            val result = runCatching {
                val stream = contentResolver.openOutputStream(uri, "wt") ?: error("无法创建文件")
                stream.bufferedWriter().use { exportCsv(records, it) }
            }
            runOnUiThread {
                saving = false
                if (isDestroyed) return@runOnUiThread
                if (result.isSuccess) {
                    runs.unsaved.clear()
                    message("已导出 ${records.sumOf { it.trial.count }} 条记录")
                } else message("导出失败，记录仍保留。\n${result.exceptionOrNull()?.message}")
                update()
            }
        }.start()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        dashboard = Dashboard(this)
        dashboard.pad.capture = Capture(dashboard.pad, ::update, { result ->
            runs.results[result.trial.mode] = result
            runs.unsaved.add(result.trial.mode)
            val d = result.trial.setup.device
            dashboard.probe.text = "${d.name}  ·  ${result.trial.count} 条原始记录"
        }, ::probe)
        ink = InkWorker(dashboard.surface) {
            dashboard.rendererReady = ink.ready
            dashboard.rendererError = ink.error
            if (!ink.ready && capture.armed && capture.worker != null) capture.stop(Stop.INTERRUPTED)
            update()
        }
        capture.worker = ink
        dashboard.live.setOnClickListener {
            dashboard.useInk = !dashboard.useInk
            capture.worker = if (dashboard.useInk) ink else null
            update()
        }
        dashboard.refresh.setOnClickListener {
            val highest = display?.supportedModes?.maxOfOrNull { it.refreshRate } ?: 60f
            val rates = listOf(0f, 60f, highest).distinct()
            val names = rates.map { if (it == 0f) "系统默认" else "请求 ${it.number(0)} Hz" }
            AlertDialog.Builder(this).setTitle("刷新率请求")
                .setItems(names.toTypedArray()) { _, i ->
                    capture.requestedHz = rates[i]
                    window.attributes = window.attributes.apply { preferredRefreshRate = rates[i] }
                    applyRate()
                    update()
                }.show()
        }
        setContentView(dashboard)
        onBackPressedDispatcher.addCallback(this) {
            when {
                capture.armed -> capture.stop(Stop.MANUAL)
                capture.finishing -> message("正在汇总")
                saving -> message("请等待导出完成")
                runs.unsaved.isNotEmpty() -> AlertDialog.Builder(this@BenchActivity)
                    .setTitle("还有记录未导出")
                    .setMessage("退出后将丢失未导出的采样。")
                    .setNegativeButton("返回", null)
                    .setPositiveButton("放弃并退出") { _, _ -> finish() }
                    .show()
                else -> finish()
            }
        }
        dashboard.a.setOnClickListener { choose(Mode.A) }
        dashboard.b.setOnClickListener { choose(Mode.B) }
        dashboard.buttons.setOnClickListener {
            startActivity(android.content.Intent(this, ButtonActivity::class.java))
        }
        dashboard.device.setOnClickListener { showDevices() }
        dashboard.start.setOnClickListener {
            when {
                capture.armed -> capture.stop(Stop.MANUAL)
                runs.mode in runs.unsaved -> AlertDialog.Builder(this)
                    .setTitle("重新测试 ${runs.mode} 组？")
                    .setMessage("上次记录尚未导出。新一轮落笔后，结果将替换这一组记录。")
                    .setNegativeButton("取消", null)
                    .setPositiveButton("重新测试") { _, _ -> capture.arm(runs.mode) }
                    .show()
                else -> capture.arm(runs.mode)
            }
        }
        dashboard.export.setOnClickListener {
            val stamp = LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyyMMdd-HHmmss"))
            export.launch("TabletBench-${runs.results.keys.sorted().joinToString("")}-$stamp.csv")
        }
        update()
    }

    private fun choose(mode: Mode) {
        runs.mode = mode
        update()
    }

    private fun message(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()

    private fun probe(e: MotionEvent, i: Int) {
        val tool = when (e.getToolType(i)) {
            MotionEvent.TOOL_TYPE_ERASER -> "橡皮"
            MotionEvent.TOOL_TYPE_STYLUS -> "手写笔"
            MotionEvent.TOOL_TYPE_FINGER -> "手指"
            MotionEvent.TOOL_TYPE_MOUSE -> "鼠标"
            else -> "其他"
        }
        dashboard.probe.text = "${e.device?.name ?: "设备 #${e.deviceId}"}  ·  $tool\n" +
            "X ${e.getX(i).number(2)}    Y ${e.getY(i).number(2)}    压力 ${e.getPressure(i).number(4)}"
    }

    private fun devices() = manager.inputDeviceIds.asList().mapNotNull { manager.getInputDevice(it) }
        .filter { !it.isVirtual && (it.isExternal || it.sources and InputDevice.SOURCE_CLASS_POINTER != 0) }
        .sortedByDescending { it.isExternal }

    private fun detect() {
        if (capture.running) return
        val pen = devices().firstOrNull { it.supportsSource(InputDevice.SOURCE_STYLUS) }
        dashboard.probe.text = pen?.let { "${it.name}  ·  ${if (it.isExternal) "外接" else "内置"}笔设备" }
            ?: "将笔移入测试区，查看设备和压力"
    }

    private fun showDevices() {
        val info = devices().joinToString("\n\n") {
            val d = it.describe()
            "${d.name}  #${d.id}  ${if (d.external) "外接" else "内置"}\n" +
                "VID ${d.vendor}   PID ${d.product}   Sources 0x${d.sources.toString(16)}\n" +
                d.ranges.replace(" | ", "\n")
        }
        val records = runs.results.map { (mode, result) ->
            val t = result.trial
            "$mode · ${t.setup.device.name}  #${t.setup.device.id}    ${t.setup.refreshHz.number()} Hz\n" +
                "工具 ${if (t.setup.tool == MotionEvent.TOOL_TYPE_STYLUS) "手写笔" else "橡皮"}   请求即时分发 ${if (t.requested) "是" else "否"}\n" +
                "结束原因 ${result.stop}   重复时间戳 ${result.equalTimes}   时间回退 ${result.backwards}\n" +
                "压感 ${result.pressureMin.number(4)}–${result.pressureMax.number(4)}   合批 ${result.batched} 次\n" +
                "小数坐标 ${result.fractional}   同像素变化 ${result.samePixelChanges}\n" +
                if (t.live) "Rust 接收 ${t.consumed} / ${t.sent}   跳过 ${t.skipped} 帧 ${t.failure.orEmpty()}" else "仅采样"
        }
        AlertDialog.Builder(this).setTitle("设备与记录")
            .setMessage((listOf(ink.error ?: ink.adapter) + records + info.ifEmpty { "没有检测到指针设备" }).joinToString("\n\n"))
            .setPositiveButton("关闭", null).show()
    }

    private fun applyRate() {
        val surface = dashboard.surface.holder.surface
        if (surface.isValid) surface.setFrameRate(capture.requestedHz, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
    }

    private fun refreshLabel() {
        val request = if (capture.requestedHz == 0f) "默认" else "请求 ${capture.requestedHz.number(0)}"
        dashboard.refresh.text = "$request  ·  ${display?.refreshRate.number(0)} Hz"
    }

    private fun update() {
        if (isDestroyed) return
        refreshLabel()
        dashboard.update(runs.mode, runs.results, saving)
    }

    override fun onResume() {
        super.onResume()
        displays.registerDisplayListener(this, null)
        manager.registerInputDeviceListener(this, null)
        detect()
        update()
    }

    override fun onPause() {
        capture.stop(Stop.INTERRUPTED)
        displays.unregisterDisplayListener(this)
        manager.unregisterInputDeviceListener(this)
        super.onPause()
    }

    override fun onDisplayAdded(displayId: Int) = Unit
    override fun onDisplayRemoved(displayId: Int) = Unit
    override fun onDisplayChanged(displayId: Int) {
        if (displayId == display?.displayId && !capture.running) refreshLabel()
    }

    override fun onDestroy() {
        ink.shutdown()
        super.onDestroy()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus && ::dashboard.isInitialized) capture.stop(Stop.INTERRUPTED)
    }

    override fun onInputDeviceAdded(deviceId: Int) = detect()
    override fun onInputDeviceRemoved(deviceId: Int) = onInputDeviceChanged(deviceId)
    override fun onInputDeviceChanged(deviceId: Int) {
        if (deviceId == capture.deviceId) capture.stop(Stop.DEVICE_CHANGE)
        detect()
    }
}
