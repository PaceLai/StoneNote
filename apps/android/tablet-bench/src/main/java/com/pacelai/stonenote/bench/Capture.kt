package com.pacelai.stonenote.bench

import android.os.Build
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View

fun InputDevice.describe(): Source {
    val axes = motionRanges.filter { it.axis in listOf(MotionEvent.AXIS_X, MotionEvent.AXIS_Y,
        MotionEvent.AXIS_PRESSURE, MotionEvent.AXIS_TILT, MotionEvent.AXIS_ORIENTATION) }
        .joinToString(" | ") {
            "${MotionEvent.axisToString(it.axis)}@${it.source} [${it.min},${it.max}] res=${it.resolution} flat=${it.flat} fuzz=${it.fuzz}"
        }
    return Source(id, name, vendorId, productId, isExternal, sources, axes)
}

// One continuous pen contact per trial. A and B differ only at DOWN.
class Capture(
    private val pad: View,
    private val onState: () -> Unit,
    private val onResult: (Result) -> Unit,
    private val onProbe: (MotionEvent, Int) -> Unit,
) {
    private var active: Trial? = null
    var worker: InkWorker? = null
    var requestedHz = 0f
    var finishing = false
        private set
    val armed get() = active != null
    val running get() = (active?.count ?: 0) > 0
    val deviceId get() = active?.takeIf { running }?.setup?.device?.id
    private val timeout = Runnable { stop(Stop.COMPLETE) }
    private var nextProbe = 0L

    fun arm(mode: Mode) {
        check(!armed && !finishing)
        active = Trial(mode).also {
            it.requestedHz = requestedHz
            it.live = worker != null
            worker?.begin(it)
        }
        pad.keepScreenOn = true
        onState()
    }

    fun stop(reason: Stop) {
        val trial = active ?: return
        active = null
        pad.removeCallbacks(timeout)
        pad.keepScreenOn = false
        fun complete() {
            finishing = false
            if (trial.count > 0) onResult(trial.summarize(reason))
            onState()
        }
        val renderer = worker
        if (renderer != null && trial.live) {
            finishing = true
            onState()
            renderer.finish(trial, ::complete)
        } else complete()
    }

    fun hover(event: MotionEvent) {
        if (!running && event.pointerCount > 0) probe(event, 0, SystemClock.uptimeNanos())
    }

    private fun probe(event: MotionEvent, index: Int, now: Long) {
        if (now >= nextProbe || event.actionMasked == MotionEvent.ACTION_DOWN) {
            nextProbe = now + SECOND / 5
            onProbe(event, index)
        }
    }

    fun touch(e: MotionEvent, entry: Long) {
        val t = active
        val action = e.actionMasked
        if (t == null || t.count == 0) {
            val index = e.actionIndex
            if (index >= e.pointerCount) return
            val tool = e.getToolType(index)
            val pen = tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER
            if (t == null || action != MotionEvent.ACTION_DOWN || !pen) {
                probe(e, index, entry)
                return
            }
            if (t.mode == Mode.B) {
                pad.requestUnbufferedDispatch(e)
                t.requested = true
            }
            t.down = e.eventTimeNanos
            val source = e.device?.describe() ?: Source(e.deviceId, "Unknown", 0, 0, false, e.source, "")
            t.setup = Setup(source, Build.MODEL, Build.VERSION.SDK_INT, pad.display.refreshRate,
                pad.width, pad.height, pad.resources.displayMetrics.density, pad.display.rotation,
                tool, e.getPointerId(index), e.source)
            // A small grace period allows the last batched MOVE to arrive.
            pad.postDelayed(timeout, ((t.down + WARMUP + RECORD - entry) / 1_000_000 + 100).coerceAtLeast(0))
        }
        val index = e.findPointerIndex(t.setup.pointer)
        if (index < 0 || e.deviceId != t.setup.device.id || e.source != t.setup.source ||
            e.pointerCount != 1 || e.getToolType(index) != t.setup.tool ||
            (action == MotionEvent.ACTION_DOWN && t.count > 0)) {
            stop(Stop.INTERRUPTED)
            return
        }

        t.beginBatch()
        val history = e.historySize
        for (h in 0..history) {
            val row = t.reserve() ?: return stop(Stop.OVERFLOW)
            row.historySize = history
            row.historyIndex = h
            row.action = action
            row.buttons = e.buttonState
            row.flags = e.flags
            row.entry = entry
            if (h == history) {
                row.time = e.eventTimeNanos
                row.x = e.getX(index)
                row.y = e.getY(index)
                row.pressure = e.getPressure(index)
                row.tilt = e.getAxisValue(MotionEvent.AXIS_TILT, index)
                row.orientation = e.getOrientation(index)
            } else {
                row.time = e.getHistoricalEventTimeNanos(h)
                row.x = e.getHistoricalX(index, h)
                row.y = e.getHistoricalY(index, h)
                row.pressure = e.getHistoricalPressure(index, h)
                row.tilt = e.getHistoricalAxisValue(MotionEvent.AXIS_TILT, index, h)
                row.orientation = e.getHistoricalOrientation(index, h)
            }
        }
        if (t.live && (action == MotionEvent.ACTION_DOWN || action == MotionEvent.ACTION_MOVE)
            && e.flags and MotionEvent.FLAG_CANCELED == 0) {
            val from = t.count - history - 1
            t.sent += t.count - from
            worker?.enqueue(t, from, t.count)
        }
        if (t.batches == 1) onState()
        when {
            action == MotionEvent.ACTION_CANCEL || e.flags and MotionEvent.FLAG_CANCELED != 0 -> stop(Stop.CANCEL)
            e.eventTimeNanos >= t.down + WARMUP + RECORD -> stop(Stop.COMPLETE)
            action == MotionEvent.ACTION_UP -> stop(Stop.LIFT)
            action != MotionEvent.ACTION_DOWN && action != MotionEvent.ACTION_MOVE -> stop(Stop.INTERRUPTED)
        }
    }
}
