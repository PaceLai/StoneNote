package com.pacelai.stonenote.bench

import android.app.AlertDialog
import android.graphics.Color
import android.os.Bundle
import android.os.SystemClock
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.WindowInsets
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.addCallback
import androidx.activity.result.contract.ActivityResultContracts.CreateDocument
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import java.io.Writer

// One row per delivered event and pointer. Android exposes buttonState for
// the whole event, so never infer button transitions on historical points.
internal class ButtonLog : ViewModel() {
    val rows = ArrayList<String>()
    val recent = ArrayDeque<String>()
    var running = false
    var dropped = 0
    var saved = 0
    private var previous = ""

    fun clear() {
        rows.clear()
        recent.clear()
        saved = 0
        dropped = 0
        previous = ""
    }

    fun add(event: String, time: Long = SystemClock.uptimeMillis(), device: Int? = null,
            source: Int? = null, pointer: Int? = null, tool: Int? = null,
            buttons: Int? = null, actionButton: Int? = null, key: Int? = null,
            pressure: Float? = null, x: Float? = null, y: Float? = null,
            history: Int? = null, flags: Int? = null, meta: Int? = null) {
        if (!running) return
        if (rows.size >= 50000) {
            dropped++
            return
        }
        val values = listOf(SystemClock.elapsedRealtimeNanos(), time, event, device, source,
            pointer, tool, buttons, actionButton, key, pressure, x, y, history, flags, meta)
        rows.add(values.joinToString(",") { it?.toString().orEmpty() })
        val state = "$device/$pointer/$tool/$buttons"
        if (state != previous || !event.endsWith("_MOVE")) {
            val details = buildString {
                if (buttons != null) {
                    append("  工具 $tool  0x${buttons.toString(16)}")
                    if (buttons and MotionEvent.BUTTON_STYLUS_PRIMARY != 0) append(" 主键")
                    if (buttons and MotionEvent.BUTTON_STYLUS_SECONDARY != 0) append(" 副键")
                    if (buttons and MotionEvent.BUTTON_SECONDARY != 0) append(" 右键")
                    if (tool == MotionEvent.TOOL_TYPE_ERASER) append(" 橡皮")
                }
                if (key != null) append("  ${KeyEvent.keyCodeToString(key)}")
            }
            recent.addFirst("${rows.size}   ${event.removePrefix("ACTION_")}$details")
            if (recent.size > 16) recent.removeLast()
        }
        previous = state
    }

    fun motion(e: MotionEvent) {
        if (!running) return
        val indexes = when (e.actionMasked) {
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_POINTER_UP -> e.actionIndex..e.actionIndex
            else -> 0 until e.pointerCount
        }
        for (i in indexes) {
            if (e.getToolType(i) == MotionEvent.TOOL_TYPE_FINGER) continue
            add(MotionEvent.actionToString(e.actionMasked), e.eventTime, e.deviceId, e.source,
                e.getPointerId(i), e.getToolType(i), e.buttonState, e.actionButton,
                pressure = e.getPressure(i), x = e.getX(i), y = e.getY(i),
                history = e.historySize, flags = e.flags, meta = e.metaState)
        }
    }

    fun writeCsv(out: Writer) {
        out.write("recv_elapsed_ns,event_uptime_ms,event,device,source,pointer,tool,buttons,action_button,key,pressure,x,y,history_count,flags,meta\n")
        rows.forEach { out.write(it); out.write("\n") }
    }
}

class ButtonActivity : ComponentActivity() {
    internal val log by lazy { ViewModelProvider(this)[ButtonLog::class.java] }
    internal lateinit var toggle: Button
    private lateinit var clear: Button
    private lateinit var save: Button
    private lateinit var status: TextView
    private var saving = false
    private var queued = false
    private val export = registerForActivityResult(CreateDocument("text/csv")) { uri ->
        if (uri == null || log.rows.isEmpty()) return@registerForActivityResult
        saving = true
        refresh()
        val data = log
        Thread {
            val result = runCatching {
                val stream = contentResolver.openOutputStream(uri, "wt") ?: error("无法创建文件")
                stream.bufferedWriter().use(data::writeCsv)
            }
            runOnUiThread {
                saving = false
                if (result.isSuccess) data.saved = data.rows.size
                if (!isDestroyed) {
                    Toast.makeText(this, if (result.isSuccess) "已导出 ${data.saved} 条"
                        else "导出失败，记录仍保留", Toast.LENGTH_LONG).show()
                    refresh()
                }
            }
        }.start()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setOnApplyWindowInsetsListener { _, insets ->
                val b = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                setPadding(b.left + 24, b.top + 12, b.right + 24, b.bottom + 12)
                insets
            }
        }
        root.addView(TextView(this).apply {
            text = "侧键监视  ·  用手指操作按钮，在白色区域测试笔\n先悬停按键，再按住落笔，书写中松开。最新变化在上。"
            textSize = 16f
        })
        val controls = LinearLayout(this)
        fun control(label: String, action: () -> Unit) = Button(this).apply {
            text = label
            setOnClickListener { action() }
            controls.addView(this, LinearLayout.LayoutParams(0, -2, 1f))
        }
        toggle = control("开始") {
            if (log.running) {
                log.add("STOP")
                log.running = false
            } else {
                log.running = true
                log.add("START")
            }
            refresh()
        }
        clear = control("清空") { confirm { log.clear(); refresh() } }
        save = control("导出 CSV") { export.launch("buttons-${System.currentTimeMillis()}.csv") }
        root.addView(controls)
        status = TextView(this).apply {
            setBackgroundColor(Color.WHITE)
            setPadding(24, 24, 24, 24)
            textSize = 15f
            setTextColor(0xff282447.toInt())
            setOnTouchListener { _, _ -> true }
            setOnGenericMotionListener { _, _ -> true }
        }
        root.addView(status, LinearLayout.LayoutParams(-1, 0, 1f))
        setContentView(root)
        onBackPressedDispatcher.addCallback(this) { if (!saving) confirm { finish() } }
        refresh()
    }

    private fun confirm(action: () -> Unit) {
        if (log.rows.size == log.saved) return action()
        AlertDialog.Builder(this).setMessage("放弃未导出的侧键记录？")
            .setNegativeButton("返回", null).setPositiveButton("放弃") { _, _ -> action() }.show()
    }

    private fun refresh() {
        toggle.text = if (log.running) "停止" else if (log.rows.isEmpty()) "开始" else "继续"
        toggle.isEnabled = !saving
        save.isEnabled = !saving && !log.running && log.rows.isNotEmpty()
        clear.isEnabled = save.isEnabled
        val state = if (log.running) "记录中" else "已停止"
        val limit = if (log.dropped == 0) "" else "  已满，丢弃 ${log.dropped} 条"
        status.text = "$state  ·  ${log.rows.size} 条$limit\n\n" + log.recent.joinToString("\n")
    }

    private fun scheduleRefresh() {
        if (!queued && log.running) {
            queued = true
            status.postDelayed({ queued = false; refresh() }, 60)
        }
    }

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        log.motion(ev)
        scheduleRefresh()
        return super.dispatchTouchEvent(ev)
    }

    override fun dispatchGenericMotionEvent(ev: MotionEvent): Boolean {
        log.motion(ev)
        scheduleRefresh()
        return super.dispatchGenericMotionEvent(ev)
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        when (event.keyCode) {
            in KeyEvent.KEYCODE_STYLUS_BUTTON_PRIMARY..KeyEvent.KEYCODE_STYLUS_BUTTON_TAIL,
            in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12,
            KeyEvent.KEYCODE_CTRL_LEFT, KeyEvent.KEYCODE_CTRL_RIGHT,
            KeyEvent.KEYCODE_SHIFT_LEFT, KeyEvent.KEYCODE_SHIFT_RIGHT,
            KeyEvent.KEYCODE_ALT_LEFT, KeyEvent.KEYCODE_ALT_RIGHT -> {
                val action = when (event.action) {
                    KeyEvent.ACTION_DOWN -> "KEY_DOWN"
                    KeyEvent.ACTION_UP -> "KEY_UP"
                    else -> "KEY_MULTIPLE"
                }
                log.add(action, event.eventTime, event.deviceId,
                    event.source, key = event.keyCode, flags = event.flags, meta = event.metaState)
                scheduleRefresh()
            }
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        log.add(if (hasFocus) "FOCUS" else "BLUR")
        scheduleRefresh()
    }

    override fun onPause() {
        log.add("PAUSE")
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        log.add("RESUME")
        refresh()
    }
}
