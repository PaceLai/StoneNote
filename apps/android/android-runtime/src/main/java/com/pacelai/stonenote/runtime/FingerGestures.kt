package com.pacelai.stonenote.runtime

import android.view.MotionEvent
import android.view.ViewConfiguration
import android.view.View
import kotlin.math.hypot

/** UI-thread gesture recognition. Send centroid deltas in raw pixels. */
internal class FingerGestures(
    private val ink: (MotionEvent, Int) -> Unit,
    private val transform: (Long, Float, Float, Float, Float, Double) -> Unit,
) {
    var write = false
    private var device: Int? = null
    private var pending: MotionEvent? = null
    private var drawing = false
    private var x = 0f
    private var y = 0f
    private var span = 0f

    fun reset(id: Int? = null) {
        if (id != null && id != device) return
        pending?.recycle()
        pending = null
        device = null
        drawing = false
        span = 0f
    }

    private fun beginInk() {
        pending?.let { down ->
            ink(down, down.actionIndex)
            down.recycle()
            pending = null
            drawing = true
        }
    }

    fun touch(view: View, e: MotionEvent) {
        val action = e.actionMasked
        if (action == MotionEvent.ACTION_DOWN) {
            reset()
            device = e.deviceId
            x = e.x
            y = e.y
            // Defer a dot until a tap or deliberate drag. Pinching must not leave ink.
            if (write) pending = MotionEvent.obtain(e)
            return
        }
        if (device != e.deviceId) return
        if (action == MotionEvent.ACTION_CANCEL || e.flags and MotionEvent.FLAG_CANCELED != 0) {
            if (drawing) ink(e, e.actionIndex)
            reset()
            return
        }
        if (action == MotionEvent.ACTION_UP) {
            beginInk()
            if (drawing) ink(e, 0)
            reset()
            return
        }
        if (e.pointerCount == 1 && (pending != null || drawing)) {
            if (!drawing && hypot(e.x - x, e.y - y) < ViewConfiguration.get(view.context).scaledTouchSlop)
                return
            beginInk()
            ink(e, 0)
            return
        }
        // Rebase on every pointer transition, even if Android changes the indices.
        val skip = if (action == MotionEvent.ACTION_POINTER_UP) e.actionIndex else -1
        val a = if (skip == 0) 1 else 0
        val b = if (skip == a + 1) a + 2 else a + 1
        val two = b < e.pointerCount
        val ax = e.getX(a)
        val ay = e.getY(a)
        val dx = if (two) e.getX(b) - ax else 0f
        val dy = if (two) e.getY(b) - ay else 0f
        val nx = ax + dx / 2
        val ny = ay + dy / 2
        val distance = hypot(dx, dy)
        if (action == MotionEvent.ACTION_MOVE) {
            val scale = if (span > 1f && distance > 1f) distance.toDouble() / span else 1.0
            transform(e.eventTimeNanos, x, y, nx, ny, scale)
        } else {
            pending?.recycle()
            pending = null
            if (drawing) transform(e.eventTimeNanos, x, y, x, y, 1.0)
            drawing = false
        }
        x = nx
        y = ny
        span = distance
    }
}
