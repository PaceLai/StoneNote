package com.pacelai.stonenote.bench

import java.io.Writer
import kotlin.math.ceil
import kotlin.math.floor

const val SECOND = 1_000_000_000L
const val WARMUP = 3 * SECOND
const val RECORD = 20 * SECOND

enum class Mode { A, B }
enum class Stop { COMPLETE, LIFT, CANCEL, MANUAL, INTERRUPTED, DEVICE_CHANGE, OVERFLOW }

data class Source(
    val id: Int, val name: String, val vendor: Int, val product: Int, val external: Boolean,
    val sources: Int, val ranges: String,
)

data class Setup(
    val device: Source, val model: String, val sdk: Int, val refreshHz: Float,
    val widthPx: Int, val heightPx: Int, val density: Float, val rotation: Int,
    val tool: Int, val pointer: Int, val source: Int,
)

// Allocated before arming. One slot per delivered point, no per-event lists.
class Sample {
    var batch = 0
    var historyIndex = 0
    var historySize = 0
    var action = 0
    var buttons = 0
    var flags = 0
    var time = 0L
    var entry = 0L
    var x = 0f
    var y = 0f
    var pressure = 0f
    var tilt = 0f
    var orientation = 0f
    var queued = 0L
    var taken = 0L
    var vsync = 0L
    var drawStart = 0L
    var submit = 0L
    val current get() = historyIndex == historySize
    val age get() = entry - time
}

class Trial(val mode: Mode, capacity: Int = 32768) {
    private val rows = Array(capacity) { Sample() }
    var count = 0
        private set
    var batches = 0
        private set
    lateinit var setup: Setup
    var down = 0L
    var requested = false
    var live = false
    var requestedHz = 0f
    var adapter = ""
    var failure: String? = null
    var consumed = 0
    var sent = 0
    var skipped = 0

    fun beginBatch() { batches++ }

    fun reserve(): Sample? {
        if (count == rows.size) return null
        return rows[count++].also { it.batch = batches }
    }

    operator fun get(i: Int) = rows[i]

    // Use event time, not callback time. A single history batch can straddle
    // either boundary. Only DOWN and MOVE are contact, never UP or CANCEL.
    fun phase(s: Sample) = when {
        s.action != 0 && s.action != 2 -> "end"
        s.time < down + WARMUP -> "warmup"
        s.time < down + WARMUP + RECORD -> "record"
        else -> "tail"
    }

    fun summarize(stop: Stop): Result {
        var samples = 0
        var callbacks = 0
        var batched = 0
        var fractional = 0
        var samePixelChanges = 0
        var repeated = 0
        var backwards = 0
        var first = 0L
        var firstEntry = 0L
        var lastEntry = 0L
        var last: Sample? = null
        var min = Float.POSITIVE_INFINITY
        var max = Float.NEGATIVE_INFINITY
        var maxGap = 0L
        val ages = LongArray(count)
        for (i in 0 until count) {
            val s = rows[i]
            if (phase(s) != "record") continue
            if (samples++ == 0) first = s.time
            if (s.current) {
                if (callbacks == 0) firstEntry = s.entry
                lastEntry = s.entry
                ages[callbacks++] = s.age
                if (s.historySize > 0) batched++
            }
            if (s.x != floor(s.x) || s.y != floor(s.y)) fractional++
            last?.let { prev ->
                val dt = s.time - prev.time
                if (dt < 0) backwards++
                if (dt == 0L) repeated++
                maxGap = maxOf(maxGap, dt)
                if ((prev.x != s.x || prev.y != s.y) &&
                    floor(prev.x) == floor(s.x) && floor(prev.y) == floor(s.y)
                ) samePixelChanges++
            }
            last = s
            min = minOf(s.pressure, min)
            max = maxOf(s.pressure, max)
        }
        val duration = if (last == null) 0L else last.time - first
        ages.sort(0, callbacks)
        fun percentile(p: Double) = if (callbacks == 0) null
            else ages[ceil(p * callbacks).toInt() - 1] / 1e6
        fun rate(n: Int, dt: Long) = if (n > 1 && dt > 0) (n - 1) * 1e9 / dt else null
        val render = if (live) renderStats() else null
        val valid = stop == Stop.COMPLETE && duration >= RECORD - SECOND &&
            (!live || (failure == null && consumed == sent && render?.fps != null)) &&
            backwards == 0 && callbacks > 1 && lastEntry > firstEntry &&
            (mode == Mode.A || requested)
        return Result(this, stop, valid, samples, callbacks, batched,
            rate(samples, duration), rate(callbacks, lastEntry - firstEntry),
            percentile(.50), percentile(.95), percentile(.99),
            min.takeIf { samples > 0 }, max.takeIf { samples > 0 },
            fractional, samePixelChanges, maxGap / 1e6, repeated, backwards, duration / 1e9, render)
    }

    private fun renderStats(): RenderStats {
        val formal = rows.take(count).filter { phase(it) == "record" && it.current }
        val frames = formal.filter { it.submit != 0L && it.vsync != 0L }
        fun p95(ns: List<Long>): Double? = if (ns.isEmpty()) null
            else ns.sorted()[ceil(ns.size * .95).toInt() - 1] / 1e6
        val span = if (frames.size < 2) 0 else frames.last().submit - frames.first().submit
        val budget = SECOND.toDouble() / setup.refreshHz
        return RenderStats(
            if (span > 0) (frames.size - 1) * 1e9 / span else null,
            p95(formal.filter { it.taken != 0L }.map { it.taken - it.queued }),
            p95(frames.map { it.submit - it.time }),
            p95(frames.map { it.submit - it.drawStart }),
            if (frames.isEmpty()) null else 100.0 * frames.count { it.submit - it.drawStart > budget } / frames.size
        )
    }
}

data class RenderStats(val fps: Double?, val queue: Double?, val age: Double?,
    val draw: Double?, val overPercent: Double?)

data class Result(
    val trial: Trial, val stop: Stop, val valid: Boolean,
    val samples: Int, val callbacks: Int, val batched: Int,
    val sampleHz: Double?, val callbackHz: Double?,
    val p50: Double?, val p95: Double?, val p99: Double?,
    val pressureMin: Float?, val pressureMax: Float?,
    val fractional: Int, val samePixelChanges: Int, val maxGapMs: Double,
    val equalTimes: Int, val backwards: Int, val seconds: Double,
    val render: RenderStats?,
)

private fun quote(value: String) = "\"" + value.replace("\"", "\"\"") + "\""

fun exportCsv(results: List<Result>, writer: Writer) {
    writer.write("mode,stop,valid,unbuffered_requested,model,sdk,refresh_hz,width_px,height_px,density,rotation," +
        "device_id,device_name,vendor_id,product_id,external,device_sources,ranges,source,tool,pointer_id," +
        "down_ns,seq,batch,action,history_index,history_size,current,phase,event_ns,entry_ns,age_ns," +
        "x_px,y_px,pressure,tilt_rad,orientation_rad,buttons,flags," +
        "live,requested_hz,adapter,sent,consumed,skipped,failure,queued_ns,taken_ns,vsync_ns,draw_start_ns,submit_ns\r\n")
    for (result in results) {
        val t = result.trial
        val a = t.setup
        val d = a.device
        val prefix = listOf(t.mode, result.stop, result.valid, t.requested, quote(a.model),
            a.sdk, a.refreshHz, a.widthPx, a.heightPx, a.density, a.rotation,
            d.id, quote(d.name), d.vendor, d.product, d.external, d.sources, quote(d.ranges),
            a.source, a.tool, a.pointer, t.down).joinToString(",")
        val rendering = listOf(t.live, t.requestedHz, quote(t.adapter), t.sent, t.consumed,
            t.skipped, quote(t.failure.orEmpty())).joinToString(",")
        for (i in 0 until t.count) {
            val s = t[i]
            writer.write("$prefix,${i + 1},${s.batch},${s.action},${s.historyIndex},${s.historySize}," +
                "${s.current},${t.phase(s)},${s.time},${s.entry},${s.age},${s.x},${s.y}," +
                "${s.pressure},${s.tilt},${s.orientation},${s.buttons},${s.flags}," +
                "$rendering,${s.queued},${s.taken},${s.vsync},${s.drawStart},${s.submit}\r\n")
        }
    }
}
