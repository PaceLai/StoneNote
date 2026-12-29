package com.pacelai.stonenote.bench

import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.PixelCopy
import android.graphics.Bitmap
import android.os.Handler
import android.os.Looper
import android.app.AlertDialog
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import androidx.lifecycle.Lifecycle
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class CaptureTest {
    private fun coords(x: Float, p: Float) = MotionEvent.PointerCoords().apply {
        this.x = x
        y = 40.5f
        pressure = p
        orientation = .25f
        setAxisValue(MotionEvent.AXIS_TILT, .37f)
    }

    private fun event(start: Long, offset: Long, action: Int, tool: Int = MotionEvent.TOOL_TYPE_STYLUS): MotionEvent {
        val props = MotionEvent.PointerProperties().apply { id = 7; toolType = tool }
        return MotionEvent.obtain(start, start + offset, action, 1, arrayOf(props),
            arrayOf(coords(1.75f, .375f)), 0, 0, 1f, 1f, -1, 0, InputDevice.SOURCE_STYLUS, 0)
    }

    @Test fun historyAndCurrentSampleOncePerBatchForBothModes() {
        ActivityScenario.launch(BenchActivity::class.java).use { scenario ->
            scenario.onActivity { a ->
                val ui = a.dashboard
                ui.live.performClick()
                val c = ui.pad.capture
                for (mode in Mode.entries) {
                    if (mode == Mode.B) ui.b.performClick()
                    ui.start.performClick()
                    val start = SystemClock.uptimeMillis()
                    fun send(e: MotionEvent) {
                        c.touch(e, e.eventTimeNanos + 2_000_000)
                        e.recycle()
                    }
                    send(event(start, 0, MotionEvent.ACTION_DOWN, MotionEvent.TOOL_TYPE_FINGER))
                    assertFalse(c.running)
                    send(event(start, 0, MotionEvent.ACTION_DOWN))
                    assertTrue(c.running)
                    val move = event(start, 2999, MotionEvent.ACTION_MOVE)
                    move.addBatch(start + 3000, arrayOf(coords(2.125f, .5f)), 0)
                    move.addBatch(start + 3003, arrayOf(coords(2.75f, .875f)), 0)
                    send(move)
                    send(event(start, 22999, MotionEvent.ACTION_MOVE))
                    send(event(start, 23001, MotionEvent.ACTION_UP))
                    assertFalse(c.armed)
                    val r = a.runs.results.getValue(mode)
                    assertTrue(r.valid)
                    assertEquals(mode == Mode.B, r.trial.requested)
                    assertEquals(6, r.trial.count)
                    assertEquals(3, r.samples)
                    assertEquals(2, r.callbacks)
                    assertEquals(1, r.batched)
                    val h = r.trial[2]
                    assertEquals(2.125f, h.x)
                    assertEquals(.5f, h.pressure)
                    assertEquals(.37f, h.tilt, .0001f)
                    assertEquals(5_000_000L, h.age)
                    assertEquals(2.0, r.p99)
                }
            }
        }
    }

    @Test fun cancellationKeepsPartialTraceAndDoesNotContinue() {
        ActivityScenario.launch(BenchActivity::class.java).use { scenario ->
            scenario.onActivity { a ->
                val c = a.dashboard.pad.capture
                a.dashboard.live.performClick()
                c.arm(Mode.A)
                val now = SystemClock.uptimeMillis()
                for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_UP)) {
                    val e = event(now, 0, action)
                    a.dashboard.pad.onTouchEvent(e)
                    e.recycle()
                }
                val r = a.runs.results.getValue(Mode.A)
                assertEquals(Stop.CANCEL, r.stop)
                assertFalse(r.valid)
                assertEquals(2, r.trial.count)
            }
        }
    }

    private fun waitUntil(scenario: ActivityScenario<BenchActivity>, test: (BenchActivity) -> Boolean) {
        repeat(120) {
            var ready = false
            scenario.onActivity { ready = test(it) }
            if (ready) return
            Thread.sleep(50)
        }
        fail("render thread timeout")
    }

    private fun startStroke(a: BenchActivity, mode: Mode) {
        val ui = a.dashboard
        if (mode == Mode.B) ui.b.performClick()
        ui.start.performClick()
        val e = event(SystemClock.uptimeMillis(), 0, MotionEvent.ACTION_DOWN)
        e.setLocation(ui.pad.width / 2f, ui.pad.height / 2f)
        ui.pad.onTouchEvent(e)
        e.recycle()
        assertTrue(ui.pad.capture.running)
    }

    private fun checkRecovery(scenario: ActivityScenario<BenchActivity>) {
        waitUntil(scenario) { it.hasWindowFocus() && it.ink.ready && !it.dashboard.pad.capture.finishing }
        scenario.onActivity {
            startStroke(it, Mode.B)
            it.dashboard.pad.capture.stop(Stop.MANUAL)
        }
        waitUntil(scenario) { Mode.B in it.runs.results }
        scenario.onActivity {
            val t = it.runs.results.getValue(Mode.B).trial
            assertNull(t.failure)
            assertEquals(1, t.consumed)
            assertTrue(t[0].submit > 0)
        }
    }

    private fun checkInterrupted(scenario: ActivityScenario<BenchActivity>) {
        waitUntil(scenario) { Mode.A in it.runs.results }
        scenario.onActivity {
            val result = it.runs.results.getValue(Mode.A)
            assertEquals(Stop.INTERRUPTED, result.stop)
            assertFalse(result.valid)
            assertEquals(1, result.trial.count)
            assertTrue(Mode.A in it.runs.unsaved)
        }
        checkRecovery(scenario)
    }

    @Test fun losingFocusToDialogStopsRecording() {
        ActivityScenario.launch(BenchActivity::class.java).use { scenario ->
            waitUntil(scenario) { it.hasWindowFocus() && it.ink.ready }
            lateinit var dialog: AlertDialog
            scenario.onActivity {
                startStroke(it, Mode.A)
                dialog = AlertDialog.Builder(it).setMessage("Focus test").show()
            }
            waitUntil(scenario) { !it.hasWindowFocus() && Mode.A in it.runs.results }
            scenario.onActivity { dialog.dismiss() }
            checkInterrupted(scenario)
        }
    }

    @Test fun backgroundInterruptsAndResumeCanPresentAgain() {
        ActivityScenario.launch(BenchActivity::class.java).use { scenario ->
            waitUntil(scenario) { it.hasWindowFocus() && it.ink.ready }
            scenario.onActivity { startStroke(it, Mode.A) }
            scenario.moveToState(Lifecycle.State.CREATED)
            scenario.moveToState(Lifecycle.State.RESUMED)
            checkInterrupted(scenario)
        }
    }

    @Test fun rotationInterruptsAndRebuildsSurface() {
        ActivityScenario.launch(BenchActivity::class.java).use { scenario ->
            waitUntil(scenario) { it.hasWindowFocus() && it.ink.ready }
            var original = 0
            scenario.onActivity {
                startStroke(it, Mode.A)
                original = it.resources.configuration.orientation
                it.requestedOrientation = if (original == Configuration.ORIENTATION_LANDSCAPE)
                    ActivityInfo.SCREEN_ORIENTATION_PORTRAIT else ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
            }
            waitUntil(scenario) { it.resources.configuration.orientation != original }
            checkInterrupted(scenario)
        }
    }

    @Test fun rejectedBatchDisablesLiveUntilSurfaceRecreated() {
        ActivityScenario.launch(BenchActivity::class.java).use { scenario ->
            waitUntil(scenario) { it.ink.ready }
            val trial = Trial(Mode.A)
            scenario.onActivity {
                // Exercise the JNI error path without changing production code.
                it.ink.begin(trial)
                it.ink.enqueue(trial, 0, 0)
            }
            waitUntil(scenario) { it.ink.error != null }
            scenario.onActivity {
                assertEquals("Invalid sample count", trial.failure)
                assertFalse(it.dashboard.start.isEnabled)
                it.dashboard.live.performClick()
                assertTrue(it.dashboard.start.isEnabled)
                assertNull(it.dashboard.pad.capture.worker)
            }
            scenario.recreate()
            checkRecovery(scenario)
        }
    }

    @Test fun vulkanPresentsRealInkAndConsumesWholeBatches() {
        ActivityScenario.launch(BenchActivity::class.java).use { scenario ->
            waitUntil(scenario) { it.ink.ready || it.ink.error != null }
            scenario.onActivity { a ->
                assertTrue(a.ink.error, a.ink.ready)
                android.util.Log.i("BenchCheck", a.ink.adapter)
                a.dashboard.b.performClick()
                a.dashboard.start.performClick()
            }
            val now = SystemClock.uptimeMillis()
            for (i in 0..35) {
                scenario.onActivity { a ->
                    val pad = a.dashboard.pad
                    val x = pad.width * (.2f + .6f * i / 35)
                    val e = event(now, SystemClock.uptimeMillis() - now,
                        if (i == 0) MotionEvent.ACTION_DOWN else MotionEvent.ACTION_MOVE)
                    e.setLocation(x, pad.height / 2f)
                    if (i > 0) {
                        val p = coords(x + 1.25f, .65f)
                        p.y = pad.height / 2f
                        e.addBatch(e.eventTime + 1, arrayOf(p), 0)
                    }
                    pad.onTouchEvent(e)
                    e.recycle()
                }
                Thread.sleep(12)
            }
            scenario.onActivity { it.dashboard.pad.capture.stop(Stop.MANUAL) }
            waitUntil(scenario) { it.runs.results.containsKey(Mode.B) }
            // Force native surface teardown. The newly created renderer must
            // reconstruct the line from the retained session, not an old buffer.
            scenario.onActivity { it.dashboard.surface.visibility = android.view.View.INVISIBLE }
            waitUntil(scenario) { !it.ink.ready }
            scenario.onActivity { it.dashboard.surface.visibility = android.view.View.VISIBLE }
            waitUntil(scenario) { it.ink.ready }
            val image = Bitmap.createBitmap(400, 300, Bitmap.Config.ARGB_8888)
            val latch = CountDownLatch(1)
            var status = -1
            scenario.onActivity { a ->
                val t = a.runs.results.getValue(Mode.B).trial
                assertNull(t.failure)
                assertEquals(71, t.consumed)
                assertEquals(71, t.sent)
                assertTrue((0 until t.count).count { t[it].submit > 0 } > 1)
                assertTrue((0 until t.count).all { t[it].taken >= t[it].queued && t[it].queued > 0 })
                PixelCopy.request(a.dashboard.surface, image, { status = it; latch.countDown() },
                    Handler(Looper.getMainLooper()))
            }
            assertTrue(latch.await(4, TimeUnit.SECONDS))
            assertEquals(PixelCopy.SUCCESS, status)
            fun dark(x: Int, y: Int) = android.graphics.Color.red(image.getPixel(x, y)) < 160
            assertTrue((145..155).any { y -> (95..305).count { x -> dark(x, y) } > 195 })
            assertFalse(dark(200, 30))
        }
    }
}
