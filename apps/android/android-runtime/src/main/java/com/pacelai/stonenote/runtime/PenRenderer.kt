package com.pacelai.stonenote.runtime

import android.hardware.input.InputManager
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ArrayBlockingQueue

/** Forward Android input facts. Session owns contact tracking and tool behavior. */
class PenRenderer(changed: () -> Unit, private val pagesChanged: (PageInfo) -> Unit,
                  private val historyChanged: (History) -> Unit) :
    InkRenderer(changed), InputManager.InputDeviceListener {
    private var history = 0
    private val pageBuffer = ByteBuffer.allocateDirect(32).order(ByteOrder.nativeOrder())
    private val editBuffer = ByteBuffer.allocateDirect(48).order(ByteOrder.nativeOrder())
    private var lastBox: SelectionBox? = null
    private var pageState = PageInfo()
    private var pageDirty = true

    // Sample the viewport at most once per navigation frame. Pen samples never
    // query page state. The UI only hears about actual changes of sheet/layout.
    override fun onPresented(vsync: Long, begin: Long, submit: Long) {
        if (pageDirty) publishPages()
        if (history and 16 != 0) publishHistory()
    }

    private fun publishPages() {
        pageDirty = false
        if (NativeInk.pageInfo(pageBuffer) < 0) return fail(NativeInk.info())
        val layout = pageBuffer.getLong(0)
        val index = pageBuffer.getInt(8)
        if (pageState.layout == layout && pageState.index == index) return
        val info = PageInfo(layout, index, pageBuffer.getInt(12),
            pageBuffer.getDouble(16), pageBuffer.getDouble(24))
        pageState = info
        ui.post { pagesChanged(info) }
    }

    // Send a private copy. Never share mutable Compose state with the Vulkan worker.
    fun paper(op: Int, fields: DoubleArray, scope: Int = 0, done: (DoubleArray?) -> Unit = {}) {
        require(fields.size == 16)
        val buffer = ByteBuffer.allocateDirect(128).order(ByteOrder.nativeOrder())
        buffer.asDoubleBuffer().put(fields)
        handler.post {
            val ok = (op != 0 || open) && NativeInk.paper(op, scope, buffer, SystemClock.uptimeNanos()) > 0
            if (ok && open && op in 0..5) {
                schedule()
                if (op != 1) { publishPages(); publishHistory() }
            }
            val result = if (ok) DoubleArray(16).also { buffer.asDoubleBuffer().get(it) } else null
            ui.post { done(result) }
        }
    }

    fun page(action: PageAction, source: PageInfo, destination: Int = source.index,
             width: Double = source.widthMm, height: Double = source.heightMm) {
        if (!ready) return
        val time = SystemClock.uptimeNanos()
        handler.post {
            if (!open) return@post
            val result = NativeInk.page(action.code, source.layout, source.index, destination,
                width, height, time)
            if (result < 0) return@post fail(NativeInk.info())
            if (result > 0) schedule()
            publishPages()
            publishHistory()
        }
    }

    // Only publish changes at command and gesture boundaries, never per pen MOVE.
    private fun publishHistory() {
        val flags = NativeInk.history()
        if (flags < 0) return fail(NativeInk.info())
        val box = if (open && flags ushr 16 != 0) {
            if (NativeInk.editInfo(editBuffer) < 0) return fail(NativeInk.info())
            with(editBuffer) {
                SelectionBox(getDouble(0), getDouble(8), getDouble(16), getDouble(24),
                    getDouble(32).toInt(), getDouble(40)).takeIf { it.flags != 0 }
            }
        } else null
        if (flags == history && box == lastBox) return
        lastBox = box
        history = flags
        ui.post {
            val active = flags and 16 != 0
            historyChanged(History(flags and 1 != 0, flags and 2 != 0, (flags ushr 2) and 3,
                active, flags and 32 != 0, flags ushr 9, box))
        }
    }

    val documents = NativeDocuments(handler) { installed ->
        if (installed) {
            pageDirty = true
            if (open) {
                publishPages()
                schedule()
            }
        }
        publishHistory()
    }

    fun select(preset: InkPreset) = edit(preset.tool.code, preset.argb, preset.width, preset.minWidth)
    fun perform(action: Edit, value: Double = 0.0) = edit(action.code, width = value)
    fun fingerWriting(enabled: Boolean) {
        edit(if (enabled) 8 else 7)
    }
    fun pressureFilter(perMille: Int, remap: Boolean) {
        edit(9, perMille, if (remap) 1.0 else 0.0)
    }

    private fun edit(code: Int, argb: Int = 0, width: Double = 0.0, minWidth: Double = 0.0) {
        val time = SystemClock.uptimeNanos()
        handler.post {
            if (!open) return@post
            val result = NativeInk.edit(code, argb, width, minWidth, time)
            if (result < 0) return@post fail(NativeInk.info())
            if (result > 0) schedule()
            if (code == Edit.Undo.code || code == Edit.Redo.code) publishPages()
            publishHistory()
        }
    }

    override fun onClosed() {
        pageDirty = true
        publishHistory()
    }

    // Only the recycle pool is bounded. No waiting for a free buffer or dropping
    // input when rendering lags. A posted batch belongs to the worker until return.
    private val free = ArrayBlockingQueue<ByteBuffer>(32)

    fun touch(view: View, event: MotionEvent): Boolean {
        if (!ready || !view.hasWindowFocus()) return true
        val index = event.actionIndex
        val action = event.actionMasked
        if (event.getToolType(index) == MotionEvent.TOOL_TYPE_FINGER &&
            (0 until event.pointerCount).all { event.getToolType(it) == MotionEvent.TOOL_TYPE_FINGER }) {
            // A rejected palm can share the stylus device ID. Only cancel
            // the finger stream, leaving device-wide interruption to the OS.
            val slop = if (action == MotionEvent.ACTION_DOWN)
                ViewConfiguration.get(view.context).scaledTouchSlop else 0
            samples(event, index, slop)
            return true
        }
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val tool = event.getToolType(index)
                if (tool == MotionEvent.TOOL_TYPE_STYLUS || tool == MotionEvent.TOOL_TYPE_ERASER) {
                    view.requestUnbufferedDispatch(event)
                }
                if (event.getToolType(index) != MotionEvent.TOOL_TYPE_FINGER) samples(event, index)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
                if (event.getToolType(index) != MotionEvent.TOOL_TYPE_FINGER) samples(event, index)
            }
            MotionEvent.ACTION_MOVE, MotionEvent.ACTION_CANCEL -> {
                for (i in 0 until event.pointerCount) {
                    if (event.getToolType(i) != MotionEvent.TOOL_TYPE_FINGER) samples(event, i)
                }
                // Compose can synthesize CANCEL with neither the original tool
                // nor the device ID when a stylus changes ends during contact.
                if (action == MotionEvent.ACTION_CANCEL) {
                    val unknown = event.getToolType(index) == MotionEvent.TOOL_TYPE_UNKNOWN
                    cancelInput(if (unknown) null else event.deviceId)
                }
            }
        }
        return true
    }

    private fun samples(e: MotionEvent, i: Int, slop: Int = 0) {
        val device = e.deviceId
        val pointer = e.getPointerId(i)
        val tool = e.getToolType(i)
        val action = e.actionMasked
        val cancelled = (e.flags and MotionEvent.FLAG_CANCELED) != 0
        val hasTilt = e.device?.getMotionRange(MotionEvent.AXIS_TILT, e.source) != null
        val finger = tool == MotionEvent.TOOL_TYPE_FINGER
        val lifted = action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_POINTER_UP
        val contacts = when {
            !finger -> -1
            action == MotionEvent.ACTION_CANCEL || cancelled -> 0
            lifted -> e.pointerCount - 1
            else -> e.pointerCount
        }
        val historySize = if (finger && e.pointerCount > 1) 0 else e.historySize
        val count = historySize + 1
        val bytes = count * POINTER_ROW_BYTES + maxOf(contacts, 0) * 8
        val buffer = if (bytes <= BUFFER_BYTES) free.poll() else null
        val rows = buffer ?: ByteBuffer.allocateDirect(maxOf(bytes, BUFFER_BYTES))
            .order(ByteOrder.nativeOrder())
        rows.clear()
        // Historical samples have no independent button state. Only DOWN binds an action.
        for (h in 0 until historySize) {
            rows.putPointer(e.getHistoricalEventTimeNanos(h),
                e.getHistoricalX(i, h), e.getHistoricalY(i, h), e.getHistoricalPressure(i, h),
                e.getHistoricalAxisValue(MotionEvent.AXIS_TILT, i, h), e.getHistoricalOrientation(i, h),
                MotionEvent.ACTION_MOVE, tool, cancelled, hasTilt)
        }
        rows.putPointer(e.eventTimeNanos, e.getX(i), e.getY(i), e.getPressure(i),
            e.getAxisValue(MotionEvent.AXIS_TILT, i), e.getOrientation(i),
            action, tool, cancelled, hasTilt, e.buttonState)
        if (contacts > 0) for (j in 0 until e.pointerCount) {
            if (!lifted || j != i) rows.putFloat(e.getX(j)).putFloat(e.getY(j))
        }
        handler.post {
            try {
                if (!open) return@post
                val result = NativeInk.push(rows, count, device, pointer, contacts, slop)
                if (result < 0) return@post fail(NativeInk.info())
                if (result > 0) schedule()
                if (action != MotionEvent.ACTION_MOVE || cancelled) publishHistory()
                if (pageState.paged && (finger || history and 16 != 0)) pageDirty = true
            } finally {
                if (rows.capacity() == BUFFER_BYTES) free.offer(rows)
            }
        }
    }

    fun cancelInput(device: Int? = null) {
        if (!ready) return
        handler.post {
            if (!open) return@post
            when (NativeInk.cancel(device ?: 0, device == null)) {
                -1 -> return@post fail(NativeInk.info())
                1 -> schedule()
            }
            publishHistory()
        }
    }

    override fun onInputDeviceAdded(deviceId: Int) = Unit
    override fun onInputDeviceRemoved(deviceId: Int) = cancelInput(deviceId)
    override fun onInputDeviceChanged(deviceId: Int) = cancelInput(deviceId)

    private companion object {
        const val BUFFER_BYTES = 16 * POINTER_ROW_BYTES
    }
}
