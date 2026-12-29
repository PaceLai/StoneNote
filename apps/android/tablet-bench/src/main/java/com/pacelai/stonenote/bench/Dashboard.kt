package com.pacelai.stonenote.bench

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.SurfaceView
import android.widget.FrameLayout
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.LinearLayout.LayoutParams
import android.widget.ScrollView
import android.widget.TextView
import java.util.Locale
import kotlin.math.roundToInt

fun Number?.number(places: Int = 1) =
    if (this == null) "—" else String.format(Locale.US, "%.${places}f", toDouble())

class Dashboard(context: Context) : LinearLayout(context) {
    private fun dp(v: Int) = (v * resources.displayMetrics.density).roundToInt()
    private fun panel(color: Int, radius: Int = 18) = GradientDrawable().apply {
        cornerRadius = dp(radius).toFloat()
        setColor(color)
    }
    private fun line(vertical: Boolean = false) = LinearLayout(context).apply {
        orientation = if (vertical) VERTICAL else HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
    }
    private fun label(value: String, size: Int = 14, color: Int = INK, bold: Boolean = false) =
        TextView(context).apply {
            text = value
            textSize = size.toFloat()
            setTextColor(color)
            gravity = Gravity.CENTER_VERTICAL
            if (bold) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            isSingleLine = true
            ellipsize = TextUtils.TruncateAt.END
        }
    private fun TextView.paintButton(bg: Int, fg: Int) {
        background = RippleDrawable(ColorStateList.valueOf(0x245546d5), panel(bg, 12), null)
        setTextColor(fg)
        gravity = Gravity.CENTER
        isClickable = true
        isFocusable = true
    }
    private fun LinearLayout.gap(n: Int) = addView(View(context), dp(n), dp(n))
    private fun LinearLayout.fill(child: View, weight: Float = 1f) {
        addView(child, if (orientation == HORIZONTAL) LayoutParams(0, MATCH_PARENT, weight)
            else LayoutParams(MATCH_PARENT, 0, weight))
    }

    val pad = Pad(context)
    val surface = SurfaceView(context)
    val live = label("实时绘制", 14, PRIMARY, true)
    var rendererReady = false
    var rendererError: String? = null
    var useInk = true
    val buttons = label("侧键监视", 14, PRIMARY, true)
    val device = label("设备信息", 14, PRIMARY, true)
    val export = label("导出 CSV", 14, PRIMARY, true)
    val start = label("准备测试", 16, WHITE, true)
    val a = label("A   默认分发", 15, PRIMARY, true)
    val b = label("B   请求即时", 15, PRIMARY, true)
    val probe = label("将笔移入测试区，查看设备和压力", 13, MUTED)
    val refresh = label("", 14, MUTED, true)
    private val group = line()
    private val left = line(true)
    private val right = ScrollView(context)
    private val gap = View(context)
    private val actions = line()
    private val header = line()
    private val brand = label("Tablet Bench", 21, INK, true)
    private val stats = line(true)
    private val cells = mutableListOf<Pair<TextView, TextView>>()
    private val note = label("", 13, MUTED)
    private val headers = listOf(label("A", 15, PRIMARY, true), label("B", 15, GREEN, true))

    init {
        orientation = VERTICAL
        setOnApplyWindowInsetsListener { _, insets ->
            val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            setPadding(bars.left + dp(16), bars.top, bars.right + dp(16), bars.bottom + dp(16))
            insets
        }
        header.addView(ImageView(context).apply { setImageResource(R.drawable.bench_icon) }, dp(34), dp(34))
        header.gap(10)
        header.fill(brand)
        live.paintButton(PURPLE_BG, PRIMARY)
        header.addView(live, dp(98), dp(48))
        header.gap(8)
        refresh.paintButton(WHITE, INK)
        header.addView(refresh, dp(152), dp(48))
        header.gap(12)
        device.paintButton(WHITE, INK)
        header.addView(device, dp(92), dp(48))
        header.gap(8)
        export.paintButton(PURPLE_BG, PRIMARY)
        header.addView(export, dp(104), dp(48))
        addView(header, MATCH_PARENT, dp(70))

        val stage = FrameLayout(context)
        stage.background = panel(WHITE)
        stage.clipToOutline = true
        stage.addView(surface, MATCH_PARENT, MATCH_PARENT)
        stage.addView(pad, MATCH_PARENT, MATCH_PARENT)
        left.fill(stage)
        left.gap(12)
        actions.background = panel(WHITE)
        actions.setPadding(dp(10), dp(10), dp(10), dp(10))
        actions.fill(a)
        actions.gap(4)
        actions.fill(b)
        actions.gap(12)
        actions.fill(start, 1.05f)
        left.addView(actions, MATCH_PARENT, dp(72))

        right.background = panel(WHITE)
        right.isFillViewport = true
        stats.setPadding(dp(20), dp(18), dp(20), dp(16))
        right.addView(stats, MATCH_PARENT, WRAP_CONTENT)
        val title = line()
        title.fill(label("输入对照", 19, INK, true))
        buttons.paintButton(PURPLE_BG, PRIMARY)
        title.addView(buttons, dp(92), dp(44))
        stats.addView(title, MATCH_PARENT, dp(44))
        stats.gap(8)
        probe.isSingleLine = false
        probe.maxLines = 2
        stats.addView(probe, MATCH_PARENT, dp(44))
        stats.gap(10)
        val head = line()
        head.background = panel(0xfff5f6fb.toInt(), 10)
        head.fill(label("  正式区间", 13, MUTED), 1.32f)
        headers.forEach {
            it.gravity = Gravity.CENTER
            head.fill(it)
        }
        stats.addView(head, MATCH_PARENT, dp(42))
        val labels = listOf("采样率  Hz", "回调率  Hz", "接触样本", "历史样本",
            "入口 P50", "入口 P95", "入口 P99", "最大间隔",
            "提交帧率", "排队 P95", "点龄 P95", "绘制 P95", "超预算 %")
        for ((index, text) in labels.withIndex()) {
            if (index == 4 || index == 8) {
                stats.gap(5)
                stats.addView(View(context).apply { setBackgroundColor(LINE) }, MATCH_PARENT, 1)
                stats.gap(5)
            }
            val row = line()
            row.minimumHeight = dp(24)
            row.fill(label(text, 14, MUTED), 1.32f)
            val values = List(2) { col ->
                label("—", if (index == 0) 18 else 14, if (index != 0) INK else
                    if (col == 0) PRIMARY else GREEN, true).apply {
                    gravity = Gravity.CENTER
                    row.fill(this)
                }
            }
            cells += values[0] to values[1]
            stats.addView(row, LayoutParams(MATCH_PARENT, WRAP_CONTENT, 1f))
        }
        stats.gap(12)
        note.isSingleLine = false
        stats.addView(note)
        group.addView(left)
        group.addView(gap)
        group.addView(right)
        fill(group)
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = MeasureSpec.getSize(widthMeasureSpec) - paddingLeft - paddingRight
        val h = MeasureSpec.getSize(heightMeasureSpec) - paddingTop - paddingBottom
        val stacked = w < dp(710)
        group.orientation = if (stacked) VERTICAL else HORIZONTAL
        left.layoutParams = if (stacked) LayoutParams(MATCH_PARENT, 0, 1.1f) else LayoutParams(0, MATCH_PARENT, 1f)
        right.layoutParams = if (stacked) LayoutParams(MATCH_PARENT, 0, 1f)
            else LayoutParams((w * .32f).toInt().coerceIn(dp(316), dp(432)), MATCH_PARENT)
        gap.layoutParams = LayoutParams(dp(14), dp(14))
        refresh.visibility = if (w < dp(580)) GONE else VISIBLE
        brand.visibility = if (w < dp(510)) GONE else VISIBLE
        header.gravity = Gravity.CENTER_VERTICAL or Gravity.END
        header.layoutParams.height = dp(if (h < dp(450)) 56 else 70)
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
    }

    fun update(mode: Mode, results: Map<Mode, Result>, saving: Boolean) {
        val armed = pad.capture.armed
        val running = pad.capture.running
        val locked = armed || saving || pad.capture.finishing
        live.text = if (useInk) "实时绘制" else "仅采样"
        live.paintButton(if (useInk) PURPLE_BG else WHITE, PRIMARY)
        live.isEnabled = !locked
        refresh.isEnabled = !locked
        pad.background = if (useInk && rendererReady) null else panel(WHITE)
        for ((index, btn) in listOf(a, b).withIndex()) {
            val selected = index == mode.ordinal
            btn.paintButton(if (selected) PURPLE_BG else WHITE, if (selected) PRIMARY else MUTED)
            btn.isSelected = selected
            btn.isEnabled = !locked
        }
        start.paintButton(if (armed) 0xffaf3549.toInt() else PRIMARY, WHITE)
        start.text = if (running) "停止记录" else if (armed) "取消等待" else "准备测试"
        start.isEnabled = !saving && !pad.capture.finishing && (!useInk || rendererReady || armed)
        start.alpha = if (start.isEnabled) 1f else .5f
        buttons.isEnabled = !locked
        device.isEnabled = !locked
        export.isEnabled = results.isNotEmpty() && !locked
        export.alpha = if (export.isEnabled) 1f else .55f
        export.text = if (saving) "导出中…" else "导出 CSV"
        val last = results[mode]
        pad.statusColor = if (running || last?.valid == true && !armed) GREEN else PRIMARY
        pad.status = "$mode  /  " + when {
            running -> "正在采集"
            armed -> "等待落笔"
            last == null -> "待测试"
            last.valid -> "记录完成"
            else -> "需要重测"
        }
        pad.title = when {
            useInk && rendererError != null -> "Vulkan 不可用，可切换到仅采样"
            useInk && !rendererReady -> "正在初始化 Vulkan"
            pad.capture.finishing -> "正在汇总"
            running -> "保持移动，直到记录自动结束"
            armed -> "请用手写笔在此落笔"
            last == null -> "沿虚线连续画横向 8 字"
            last.valid -> "本组完成，可以抬笔了"
            else -> when (last.stop) {
                Stop.LIFT -> "提前抬笔，请保持连续书写"
                Stop.OVERFLOW -> "采样区已满，记录已停止"
                Stop.COMPLETE -> "有效采样不足，请重测"
                Stop.DEVICE_CHANGE -> "输入设备发生变化"
                else -> "记录中断，请重新测试"
            }
        }
        pad.hint = when {
            useInk && rendererError != null -> "点「设备信息」查看原因"
            armed && useInk -> "预热 3 秒，记录 20 秒。请勿抬笔"
            armed -> "预热 3 秒，记录 20 秒。测试期间不显示墨迹"
            last == null -> "点击「准备测试」后落笔，连续书写 23 秒"
            else -> "正式区间 ${last.seconds.number(2)} 秒   ·   共 ${last.trial.count} 条原始记录"
        }
        pad.invalidate()
        for ((index, key) in Mode.entries.withIndex()) {
            val r = results[key] ?: continue
            headers[index].text = if (r.valid) "$key  ✓" else "$key  重测"
            val values = listOf(r.sampleHz.number(), r.callbackHz.number(), r.samples,
                r.samples - r.callbacks, r.p50.number(2), r.p95.number(2),
                r.p99.number(2), if (r.samples > 1) r.maxGapMs.number(2) else "—",
                r.render?.fps.number(), r.render?.queue.number(2), r.render?.age.number(2),
                r.render?.draw.number(2), r.render?.overPercent.number())
            cells.forEachIndexed { i, p -> (if (index == 0) p.first else p.second).text = values[i].toString() }
        }
        val different = results[Mode.A]?.trial?.setup?.copy(pointer = 0) !=
            results[Mode.B]?.trial?.setup?.copy(pointer = 0)
        val mixed = results.values.map { it.trial.live to it.trial.requestedHz }.distinct().size > 1
        note.text = if (results.size == 2 && (different || mixed)) "两组设备、绘制或刷新设置不同，请检查后再比较。"
            else "耗时单位为 ms。点龄为提交时最新采样的年龄。"
    }
}
