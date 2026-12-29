package com.pacelai.stonenote.bench

import android.os.SystemClock
import android.view.MotionEvent
import android.view.SurfaceView
import com.pacelai.stonenote.runtime.InkRenderer
import com.pacelai.stonenote.runtime.POINTER_ROW_BYTES
import com.pacelai.stonenote.runtime.putPointer
import java.nio.ByteBuffer
import java.nio.ByteOrder

// Only trial data and timing belong to the benchmark.
class InkWorker(view: SurfaceView, changed: () -> Unit) : InkRenderer(changed) {
    private val buffer = ByteBuffer.allocateDirect(32768 * POINTER_ROW_BYTES).order(ByteOrder.nativeOrder())
    private var latest: Sample? = null
    private var trial: Trial? = null

    init { bind(view) }

    override fun onRelease() {
        latest = null
        trial = null
    }

    override fun onFailure(message: String) { trial?.failure = message }
    override fun onSkipped() { trial?.let { it.skipped++ } }

    override fun onPresented(vsync: Long, begin: Long, submit: Long) {
        latest?.let {
            it.vsync = vsync
            it.drawStart = begin
            it.submit = submit
        }
        latest = null
    }

    fun begin(t: Trial) {
        t.adapter = adapter
        handler.post {
            trial = t
            latest = null
            resetTrial()
        }
    }

    fun enqueue(t: Trial, from: Int, end: Int) {
        val queued = SystemClock.uptimeNanos()
        handler.post {
            if (t !== trial || !open) return@post
            val taken = SystemClock.uptimeNanos()
            buffer.clear()
            for (i in from until end) {
                val row = t[i]
                row.queued = queued
                row.taken = taken
                // Replay the benchmark's single synthetic contact. ReplayTest
                // may supply ranges without MotionEvent metadata.
                buffer.putPointer(row.time, row.x, row.y, row.pressure, row.tilt, row.orientation,
                    if (i == 0) MotionEvent.ACTION_DOWN else MotionEvent.ACTION_MOVE,
                    MotionEvent.TOOL_TYPE_STYLUS, cancelled = false, hasTilt = false)
            }
            val count = pushTrial(buffer, end - from)
            if (count < 0) return@post
            t.consumed = count
            latest = t[end - 1]
            schedule()
        }
    }

    fun finish(t: Trial, done: () -> Unit) {
        handler.post {
            drain(t, done, SystemClock.uptimeMillis() + 1500)
        }
    }

    // Let pending work use its actual vsync, including transient acquire retries.
    private fun drain(t: Trial, done: () -> Unit, deadline: Long) {
        if (trial === t) {
            if (open && latest != null && pending && SystemClock.uptimeMillis() < deadline) {
                handler.postDelayed({ drain(t, done, deadline) }, 8)
                return
            }
            if (latest != null) t.failure = "末帧未提交"
            latest = null
            trial = null
        } else if (t.count > 0 && t.failure == null) t.failure = "绘制表面已重建"
        android.util.Log.i("StoneNote", "samples ${t.consumed}/${t.sent}, skipped ${t.skipped}, ${t.failure.orEmpty()}")
        ui.post(done)
    }
}
