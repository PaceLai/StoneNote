package com.pacelai.stonenote.runtime

import android.view.MotionEvent
import java.nio.ByteBuffer

// Shared with crates/platform-android/src/pen.rs. One native-order row per
// sample. Device and pointer IDs are constant for the whole JNI call.
const val POINTER_ROW_BYTES = 32

fun ByteBuffer.putPointer(
    time: Long, x: Float, y: Float, pressure: Float, tilt: Float, orientation: Float,
    action: Int, tool: Int, cancelled: Boolean, hasTilt: Boolean, buttonState: Int = 0,
) {
    putLong(time).putFloat(x).putFloat(y).putFloat(pressure)
    putFloat(tilt).putFloat(orientation)
    put(action.toByte()).put(tool.toByte())
    put(if (cancelled) 1 else 0)
    // Byte 31 stores tilt validity and the two Android stylus button bits.
    val mask = MotionEvent.BUTTON_STYLUS_PRIMARY or MotionEvent.BUTTON_STYLUS_SECONDARY
    put(((buttonState and mask) or (if (hasTilt) 1 else 0)).toByte())
}
