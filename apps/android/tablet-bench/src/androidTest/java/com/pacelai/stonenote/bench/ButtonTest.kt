package com.pacelai.stonenote.bench

import android.os.SystemClock
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.io.StringWriter
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ButtonTest {
    @Test fun dispatchAndExport() {
        ActivityScenario.launch(ButtonActivity::class.java).use { scenario ->
            scenario.onActivity { a ->
                val t = SystemClock.uptimeMillis()
                val props = MotionEvent.PointerProperties().apply {
                    id = 3
                    toolType = MotionEvent.TOOL_TYPE_STYLUS
                }
                fun send(action: Int, buttons: Int, generic: Boolean = true) {
                    val coords = MotionEvent.PointerCoords().apply { x = 20.25f; y = 600f }
                    val ev = MotionEvent.obtain(t, t, action, 1, arrayOf(props), arrayOf(coords),
                        0, buttons, 1f, 1f, -1, 0, InputDevice.SOURCE_STYLUS, 0)
                    if (generic) a.dispatchGenericMotionEvent(ev) else a.dispatchTouchEvent(ev)
                    ev.recycle()
                }
                a.toggle.performClick()
                send(MotionEvent.ACTION_HOVER_MOVE, 0)
                send(MotionEvent.ACTION_BUTTON_PRESS, 32)
                send(MotionEvent.ACTION_DOWN, 32, false)
                send(MotionEvent.ACTION_MOVE, 96, false)
                send(MotionEvent.ACTION_MOVE, 96, false)
                send(MotionEvent.ACTION_MOVE, 0, false)
                send(MotionEvent.ACTION_UP, 0, false)
                send(MotionEvent.ACTION_BUTTON_RELEASE, 0)
                a.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_STYLUS_BUTTON_PRIMARY))
                a.onWindowFocusChanged(false)
                a.toggle.performClick()
                send(MotionEvent.ACTION_HOVER_MOVE, 32)
                val csv = StringWriter().also { a.log.writeCsv(it) }.toString().trim().lines()
                assertTrue(csv.all { it.split(",").size == 16 })
                assertEquals(listOf("START","ACTION_HOVER_MOVE","ACTION_BUTTON_PRESS","ACTION_DOWN",
                    "ACTION_MOVE","ACTION_MOVE","ACTION_MOVE","ACTION_UP","ACTION_BUTTON_RELEASE",
                    "KEY_UP","BLUR","STOP"), csv.drop(1).map { it.split(",")[2] })
                assertEquals("96", csv[5].split(",")[7])
                assertEquals(1, a.log.recent.count { it.contains("主键 副键") })
                a.log.clear()
                assertTrue(a.log.rows.isEmpty())
            }
        }
    }
}
