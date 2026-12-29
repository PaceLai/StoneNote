package com.pacelai.stonenote

import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.PixelCopy
import android.view.SurfaceView
import androidx.core.view.allViews
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.Assume.assumeTrue
import com.pacelai.stonenote.runtime.Edit
import com.pacelai.stonenote.runtime.InkTool
import com.pacelai.stonenote.runtime.PageAction
import com.pacelai.stonenote.runtime.PageInfo
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class CanvasTest {
    private fun ready(scenario: ActivityScenario<MainActivity>): CanvasModel {
        var model: CanvasModel? = null
        for (attempt in 1..200) {
            scenario.onActivity {
                val renderer = it.editor.renderer
                assertNull(renderer.error)
                if (it.hasWindowFocus() && renderer.ready) {
                    assertTrue(renderer.adapter.startsWith("Vulkan"))
                    assertNull(it.editor.status)
                    model = it.editor
                }
            }
            if (model != null) break
            Thread.sleep(50)
        }
        return checkNotNull(model) { "No Vulkan frame" }
    }

    private val MainActivity.canvas
        get() = window.decorView.allViews.filterIsInstance<SurfaceView>().single()

    private fun copy(scenario: ActivityScenario<MainActivity>, bitmap: Bitmap) {
        val done = CountDownLatch(1)
        var status = -1
        scenario.onActivity {
            assertNull(it.editor.renderer.error)
            PixelCopy.request(it.canvas, bitmap, { result ->
                status = result
                done.countDown()
            }, Handler(Looper.getMainLooper()))
        }
        assertTrue(done.await(4, TimeUnit.SECONDS))
        assertEquals(PixelCopy.SUCCESS, status)
    }

    private fun checkFrame(scenario: ActivityScenario<MainActivity>): CanvasModel {
        val editor = ready(scenario)
        val bitmap = Bitmap.createBitmap(48, 48, Bitmap.Config.ARGB_8888)
        copy(scenario, bitmap)
        assertEquals(Color.WHITE, bitmap.getPixel(24, 24))
        return editor
    }

    @Test fun resumeAndRecreateKeepEditor() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val original = checkFrame(scenario)
            scenario.moveToState(Lifecycle.State.CREATED)
            scenario.moveToState(Lifecycle.State.RESUMED)
            assertSame(original, checkFrame(scenario))
            scenario.recreate()
            assertSame(original, checkFrame(scenario))
        }
    }

    // Exercise the Activity and Compose interop as well as the native SurfaceView.
    // The coordinates below are percentages of the canvas, excluding system bars.
    private class Pen(val activity: MainActivity, val view: SurfaceView) {
        private val origin = IntArray(2).also { view.getLocationInWindow(it) }
        private var time = SystemClock.uptimeMillis()
        private var start = time

        private fun coords(x: Int, y: Int, p: Float) = MotionEvent.PointerCoords().apply {
            this.x = origin[0] + view.width * (x / 100f)
            this.y = origin[1] + view.height * (y / 100f)
            pressure = p
        }

        fun pinch() {
            val finger = MotionEvent.TOOL_TYPE_FINGER
            send(MotionEvent.ACTION_DOWN, 40, 60, tool = finger)
            fun pair(action: Int, left: Int, right: Int) {
                val pointers = Array(2) { MotionEvent.PointerProperties().apply { id = 7 + it; toolType = finger } }
                val e = MotionEvent.obtain(start, ++time, action, 2, pointers,
                    arrayOf(coords(left, 60, 1f), coords(right, 60, 1f)),
                    0, 0, 1f, 1f, -1, 0, InputDevice.SOURCE_TOUCHSCREEN, 0)
                try { activity.dispatchTouchEvent(e) } finally { e.recycle() }
            }
            val index = 1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT
            pair(MotionEvent.ACTION_POINTER_DOWN or index, 40, 60)
            pair(MotionEvent.ACTION_MOVE, 35, 75)
            pair(MotionEvent.ACTION_POINTER_UP or index, 35, 75)
            send(MotionEvent.ACTION_UP, 35, 60, tool = finger)
        }

        fun send(action: Int, x: Int, y: Int, p: Float = 1f,
                 tool: Int = MotionEvent.TOOL_TYPE_STYLUS, history: Pair<Int, Int>? = null,
                 buttons: Int = 0) {
            time++
            if (action == MotionEvent.ACTION_DOWN) start = time
            val pointer = MotionEvent.PointerProperties().apply { id = 7; toolType = tool }
            val first = history?.let { coords(it.first, it.second, p) } ?: coords(x, y, p)
            val source = if (tool == MotionEvent.TOOL_TYPE_FINGER)
                InputDevice.SOURCE_TOUCHSCREEN else InputDevice.SOURCE_STYLUS
            val event = MotionEvent.obtain(start, time, action, 1, arrayOf(pointer),
                arrayOf(first), 0, buttons, 1f, 1f, -1, 0, source, 0)
            if (history != null) event.addBatch(++time, arrayOf(coords(x, y, p)), 0)
            try {
                activity.dispatchTouchEvent(event)
            } finally {
                event.recycle()
            }
        }
    }

    private fun Bitmap.dark(x: Int, y: Int) =
        Color.red(getPixel(width * x / 100, height * y / 100)) < 160

    private fun awaitFile(scenario: ActivityScenario<MainActivity>, error: Boolean = false) {
        repeat(240) {
            var done = false
            scenario.onActivity {
                done = !it.editor.files.busy
                if (done && !error) assertNull(it.editor.files.error)
            }
            if (done) return
            Thread.sleep(25)
        }
        fail("Document worker timed out")
    }

    @Test fun windowsRoundTrip() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("interop") == "true")
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            for (paged in listOf(false, true)) {
                scenario.onActivity { a ->
                    a.editor.files.open(Uri.fromFile(File(a.filesDir, "windows-$paged.stonenote")))
                }
                awaitFile(scenario)
                scenario.onActivity { a ->
                    assertEquals(paged, a.editor.pages.paged)
                    if (paged) assertEquals(2, a.editor.pages.count)
                    assertFalse(a.editor.history.canUndo)
                    with(Pen(a, a.canvas)) {
                        send(MotionEvent.ACTION_DOWN, 25, 55)
                        send(MotionEvent.ACTION_MOVE, 50, 55)
                        send(MotionEvent.ACTION_UP, 50, 55, 0f)
                    }
                }
                awaitInk(scenario, 38, 55)
                scenario.onActivity { a ->
                    val file = File(a.filesDir, "android-$paged.stonenote")
                    file.createNewFile()
                    a.editor.files.save(paged, Uri.fromFile(file))
                }
                awaitFile(scenario)
                scenario.onActivity { a ->
                    assertFalse(a.editor.history.modified(paged))
                    assertEquals("android-$paged.stonenote", a.editor.files.bound(paged)?.name)
                }
            }
        }
    }

    @Test fun saveBeforeReplacementAndRecoverBothKindsAsUntitledCopies() {
        lateinit var dir: File
        lateinit var saved: File
        lateinit var blank: File
        var before = emptySet<File>()
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            scenario.onActivity { a ->
                dir = File(a.noBackupFilesDir, "recovery")
                before = dir.listFiles().orEmpty().toSet()
                blank = File.createTempFile("empty", ".stonenote", a.cacheDir)
                saved = File.createTempFile("backup", ".stonenote", a.cacheDir)
                a.editor.files.save(false, Uri.fromFile(blank))
            }
            awaitFile(scenario)
            fun dot(y: Int) {
                scenario.onActivity { a ->
                    with(Pen(a, a.canvas)) {
                        send(MotionEvent.ACTION_DOWN, 50, y)
                        send(MotionEvent.ACTION_UP, 50, y)
                    }
                }
                awaitInk(scenario, 50, y)
            }
            dot(45)
            scenario.onActivity { it.editor.files.open(Uri.fromFile(blank)) }
            awaitFile(scenario)
            scenario.onActivity { it.editor.files.saveBeforeReplacing(false, Uri.fromFile(saved)) }
            awaitFile(scenario)
            awaitInk(scenario, 50, 45, false)
            assertTrue(saved.length() > blank.length())
            // The replacement dialog can still own input after the file worker finishes.
            ready(scenario)
            dot(55)
            scenario.onActivity { it.editor.renderer.page(PageAction.SwitchCanvas, it.editor.pages) }
            awaitPages(scenario, 1, 1)
            dot(70)
        }
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            val model = ready(scenario)
            fun copies() = model.files.available.filter { it.file !in before && it.file.parentFile == dir }
            for (i in 1..100) {
                if (copies().size >= 2) break
                Thread.sleep(25)
            }
            val entries = copies()
            assertEquals(2, entries.size)
            for (paged in listOf(false, true)) {
                val entry = entries.single { it.paged == paged }
                scenario.onActivity { it.editor.files.recover(entry) }
                awaitFile(scenario)
                awaitInk(scenario, 50, if (paged) 70 else 55)
                scenario.onActivity { a ->
                    assertTrue(a.editor.history.modified(paged))
                    assertFalse(a.editor.history.canUndo)
                    assertNull(a.editor.files.bound(paged))
                    a.editor.files.save(paged, Uri.fromFile(if (paged) saved else blank))
                }
                awaitFile(scenario)
                assertFalse(entry.file.exists())
            }
            saved.delete()
            blank.delete()
        }
    }

    @Test fun failedReadWriteAndCancelledReplacementPreserveInkAndBinding() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            lateinit var note: File
            lateinit var damaged: File
            scenario.onActivity { a ->
                note = File.createTempFile("note", ".stonenote", a.cacheDir)
                damaged = File.createTempFile("broken", ".stonenote", a.cacheDir)
                a.editor.files.save(false, Uri.fromFile(note))
            }
            awaitFile(scenario)
            val original = note.readBytes()
            assertTrue(original.size > 16)
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 35, 60)
                    send(MotionEvent.ACTION_UP, 35, 60)
                }
            }
            awaitInk(scenario, 35, 60)
            scenario.onActivity { it.editor.files.open(Uri.fromFile(damaged)) }
            awaitFile(scenario, error = true)
            scenario.onActivity {
                assertNotNull(it.editor.files.error)
                it.editor.files.error = null
                it.editor.files.save(false, Uri.fromFile(it.cacheDir))
            }
            awaitFile(scenario, error = true)
            scenario.onActivity {
                assertNotNull(it.editor.files.error)
                it.editor.files.error = null
                assertTrue(it.editor.history.modified(false))
                assertEquals(Uri.fromFile(note), it.editor.files.bound(false)?.uri)
                it.editor.files.open(Uri.fromFile(note))
            }
            awaitFile(scenario)
            scenario.onActivity {
                assertEquals(false, it.editor.files.replacing)
                it.editor.files.confirmReplacement(false)
            }
            awaitFile(scenario)
            awaitInk(scenario, 35, 60)
            assertArrayEquals(original, note.readBytes())
            scenario.onActivity { it.editor.files.open(Uri.fromFile(note)) }
            awaitFile(scenario)
            scenario.onActivity { it.editor.files.confirmReplacement(true) }
            awaitFile(scenario)
            awaitInk(scenario, 35, 60, false)
            scenario.onActivity {
                assertFalse(it.editor.history.modified(false))
                assertFalse(it.editor.history.canUndo)
            }
            note.delete()
            damaged.delete()
        }
    }

    private fun awaitInk(scenario: ActivityScenario<MainActivity>, x: Int, y: Int, dark: Boolean = true): Bitmap {
        val bitmap = Bitmap.createBitmap(1000, 500, Bitmap.Config.ARGB_8888)
        repeat(80) {
            copy(scenario, bitmap)
            if (bitmap.dark(x, y) == dark) return bitmap
            Thread.sleep(25)
        }
        error("Expected dark=$dark at ($x, $y)")
    }

    @Test fun batchedMovesPreserveCornersAndPressureWithoutConnectingStrokes() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 20, 35)
                    send(MotionEvent.ACTION_MOVE, 80, 35, history = 50 to 15)
                    send(MotionEvent.ACTION_UP, 80, 48, 0f)
                    for ((y, pressure) in listOf(55 to .2f, 75 to 1f)) {
                        send(MotionEvent.ACTION_DOWN, 20, y, pressure)
                        send(MotionEvent.ACTION_MOVE, 80, y, pressure)
                        send(MotionEvent.ACTION_UP, 80, y, 0f)
                    }
                    send(MotionEvent.ACTION_DOWN, 90, 90)
                    send(MotionEvent.ACTION_UP, 90, 90, 0f)
                }
            }
            fun assertInk() {
                val image = awaitInk(scenario, 90, 90)
                assertTrue("lost historical corner", image.dark(50, 15))
                assertFalse("shortcut through corner", image.dark(50, 35))
                assertFalse("UP drew a tail", image.dark(80, 44))
                assertFalse("joined strokes", image.dark(50, 65))
                fun width(y: Int) = (-25..25).count {
                    Color.red(image.getPixel(500, y * 5 + it)) < 160
                }
                assertTrue(width(55) > 0)
                assertTrue(width(75) > width(55) * 2)
            }
            assertInk()
            scenario.recreate()
            ready(scenario)
            assertInk()
        }
    }

    @Test fun burstOfOneHundredTapsWithReusedId() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            // Keep all 100 downs below the floating toolbar on landscape phones.
            val columns = 14..86 step 8
            val rows = 32..86 step 6
            // No pause for vsync between taps. The final frame must contain all
            // 100 strokes even if many were committed between two displays.
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    for (y in rows) for (x in columns) {
                        send(MotionEvent.ACTION_DOWN, x, y)
                        send(MotionEvent.ACTION_UP, x, y, 0f)
                    }
                }
            }
            val image = awaitInk(scenario, 86, 86)
            for (y in rows) for (x in columns) {
                assertTrue("missing tap ($x, $y)", image.dark(x, y))
                assertFalse("joined taps ($x, $y)", image.dark(x + 4, y))
            }
        }
    }

    private fun awaitPages(scenario: ActivityScenario<MainActivity>, number: Int, count: Int) {
        var last = PageInfo()
        repeat(120) {
            scenario.onActivity { a ->
                assertNull(a.editor.renderer.error)
                last = a.editor.pages
            }
            if (last.count == count && (count == 0 || last.number == number)) return
            Thread.sleep(25)
        }
        error("Expected page $number of $count, got $last")
    }

    @Test fun pagedInkFollowsReorderAndDocumentsKeepTheirOwnViewsAndHistory() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            fun command(action: PageAction, target: Int = 0) = scenario.onActivity {
                it.editor.renderer.page(action, it.editor.pages, target)
            }
            fun dot(y: Int) = scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 50, y)
                    send(MotionEvent.ACTION_UP, 50, y)
                }
            }
            dot(75)
            awaitInk(scenario, 50, 75)
            command(PageAction.SwitchCanvas)
            awaitPages(scenario, 1, 1)
            awaitInk(scenario, 50, 75, false)
            dot(45)
            awaitInk(scenario, 50, 45)
            command(PageAction.Add)
            awaitPages(scenario, 2, 2)
            awaitInk(scenario, 50, 45, false)
            dot(60)
            awaitInk(scenario, 50, 60)
            command(PageAction.Move)
            awaitPages(scenario, 1, 2)
            command(PageAction.Jump, 1)
            awaitPages(scenario, 2, 2)
            assertFalse(awaitInk(scenario, 50, 45).dark(50, 60))
            command(PageAction.Delete)
            awaitPages(scenario, 1, 1)
            awaitInk(scenario, 50, 60)
            command(PageAction.SwitchCanvas)
            awaitPages(scenario, 0, 0)
            awaitInk(scenario, 50, 75)
            scenario.onActivity { it.editor.renderer.perform(Edit.Undo) }
            awaitInk(scenario, 50, 75, false)
            command(PageAction.SwitchCanvas)
            awaitPages(scenario, 1, 1)
            awaitInk(scenario, 50, 60)
            scenario.onActivity { it.editor.renderer.perform(Edit.Undo) }
            awaitPages(scenario, 2, 2)
            awaitInk(scenario, 50, 45)
            scenario.recreate()
            ready(scenario)
            awaitPages(scenario, 2, 2)
            awaitInk(scenario, 50, 45)
        }
    }

    @Test fun panningUpdatesCurrentPageAndOneUndoRestoresCrossPageErase() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            fun command(action: PageAction, target: Int = 0) = scenario.onActivity {
                it.editor.renderer.page(action, it.editor.pages, target)
            }
            command(PageAction.SwitchCanvas)
            awaitPages(scenario, 1, 1)
            command(PageAction.Add)
            awaitPages(scenario, 2, 2)
            command(PageAction.Jump)
            awaitPages(scenario, 1, 2)
            command(PageAction.FitWhole)
            val finger = MotionEvent.TOOL_TYPE_FINGER
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 15, 85, tool = finger)
                    send(MotionEvent.ACTION_MOVE, 15, 30, tool = finger)
                    send(MotionEvent.ACTION_UP, 15, 30, tool = finger)
                }
            }
            awaitPages(scenario, 2, 2)
            scenario.onActivity { a ->
                a.editor.applyPreset(a.editor.current.copy(width = 30.0))
                with(Pen(a, a.canvas)) {
                    for (y in listOf(32, 65)) {
                        send(MotionEvent.ACTION_DOWN, 50, y)
                        send(MotionEvent.ACTION_UP, 50, y)
                    }
                }
            }
            assertTrue(awaitInk(scenario, 50, 65).dark(50, 32))
            command(PageAction.ClearPage)
            assertTrue(awaitInk(scenario, 50, 65, false).dark(50, 32))
            scenario.onActivity { it.editor.renderer.perform(Edit.Undo) }
            awaitInk(scenario, 50, 65)
            scenario.onActivity { a ->
                a.editor.choose(InkTool.StrokeEraser)
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 50, 32)
                    send(MotionEvent.ACTION_MOVE, 50, 65)
                    send(MotionEvent.ACTION_UP, 50, 65)
                }
            }
            assertFalse(awaitInk(scenario, 50, 65, false).dark(50, 32))
            scenario.onActivity { it.editor.renderer.perform(Edit.Undo) }
            assertTrue(awaitInk(scenario, 50, 65).dark(50, 32))
        }
    }

    @Test fun eraseUndoRedoAndClearUseOneHistory() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 20, 60)
                    send(MotionEvent.ACTION_MOVE, 80, 60)
                    send(MotionEvent.ACTION_UP, 80, 60)
                }
            }
            awaitInk(scenario, 50, 60)
            fun erase(tool: InkTool) {
                scenario.onActivity { a ->
                    a.editor.choose(tool)
                    with(Pen(a, a.canvas)) {
                        send(MotionEvent.ACTION_DOWN, 50, 60)
                        send(MotionEvent.ACTION_UP, 50, 60)
                    }
                }
            }
            fun edit(command: Edit) = scenario.onActivity { it.editor.renderer.perform(command) }
            erase(InkTool.AreaEraser)
            assertTrue(awaitInk(scenario, 50, 60, false).dark(30, 60))
            edit(Edit.Undo)
            awaitInk(scenario, 50, 60)
            edit(Edit.Redo)
            awaitInk(scenario, 50, 60, false)
            edit(Edit.Undo)
            awaitInk(scenario, 50, 60)
            erase(InkTool.StrokeEraser)
            awaitInk(scenario, 30, 60, false)
            edit(Edit.Undo)
            awaitInk(scenario, 30, 60)
            edit(Edit.Clear)
            awaitInk(scenario, 30, 60, false)
            edit(Edit.Undo)
            awaitInk(scenario, 30, 60)
        }
    }

    @Test fun releasingSecondButtonDuringDragCannotInkOrBlockNextStroke() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 20, 60, tool = MotionEvent.TOOL_TYPE_ERASER)
                    send(MotionEvent.ACTION_MOVE, 30, 60, tool = MotionEvent.TOOL_TYPE_ERASER)
                    send(MotionEvent.ACTION_MOVE, 40, 60)
                    send(MotionEvent.ACTION_UP, 40, 60)
                    send(MotionEvent.ACTION_DOWN, 70, 70)
                    send(MotionEvent.ACTION_UP, 70, 70)
                }
            }
            val image = awaitInk(scenario, 70, 70)
            assertFalse(image.dark(40, 60))
            scenario.onActivity { it.editor.renderer.perform(Edit.Undo) }
            awaitInk(scenario, 70, 70, false)
            scenario.onActivity { assertFalse(it.editor.history.canUndo) }
        }
    }

    @Test fun penButtonsPanThenEraseWithoutChangingTheSelection() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 50, 60)
                    send(MotionEvent.ACTION_UP, 50, 60)
                    send(MotionEvent.ACTION_DOWN, 20, 60, tool = MotionEvent.TOOL_TYPE_ERASER)
                    send(MotionEvent.ACTION_MOVE, 30, 60, tool = MotionEvent.TOOL_TYPE_ERASER, history = 25 to 60)
                    send(MotionEvent.ACTION_UP, 30, 60, tool = MotionEvent.TOOL_TYPE_ERASER)
                }
            }
            val moved = awaitInk(scenario, 60, 60)
            assertFalse(moved.dark(50, 60))
            assertFalse(moved.dark(30, 60))
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 60, 60, buttons = MotionEvent.BUTTON_STYLUS_PRIMARY)
                    send(MotionEvent.ACTION_UP, 60, 60)
                }
                assertEquals(InkTool.Pen, a.editor.current.tool)
            }
            awaitInk(scenario, 60, 60, false)
            scenario.onActivity { it.editor.renderer.perform(Edit.Undo) }
            awaitInk(scenario, 60, 60)
        }
    }

    @Test fun fingerPanAndPinchMoveInkWithoutLeavingDots() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            val finger = MotionEvent.TOOL_TYPE_FINGER
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 50, 60)
                    send(MotionEvent.ACTION_UP, 50, 60)
                    send(MotionEvent.ACTION_DOWN, 20, 60, tool = finger)
                    send(MotionEvent.ACTION_MOVE, 30, 60, tool = finger)
                    send(MotionEvent.ACTION_UP, 30, 60, tool = finger)
                }
            }
            assertFalse(awaitInk(scenario, 60, 60).dark(50, 60))
            scenario.onActivity { a ->
                a.editor.toggleFingerWriting()
                Pen(a, a.canvas).pinch()
            }
            val image = awaitInk(scenario, 75, 60)
            assertFalse(image.dark(35, 60))
            assertFalse(image.dark(60, 60))
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 20, 75, tool = finger)
                    send(MotionEvent.ACTION_MOVE, 60, 75, tool = finger)
                    send(MotionEvent.ACTION_UP, 60, 75, tool = finger)
                }
            }
            awaitInk(scenario, 40, 75)
        }
    }

    @Test fun cancelAndBackgroundKeepInkButEndContact() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            ready(scenario)
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_DOWN, 20, 15, tool = MotionEvent.TOOL_TYPE_FINGER)
                    send(MotionEvent.ACTION_UP, 20, 15, tool = MotionEvent.TOOL_TYPE_FINGER)
                    send(MotionEvent.ACTION_DOWN, 20, 30)
                    send(MotionEvent.ACTION_CANCEL, 80, 30)
                    send(MotionEvent.ACTION_MOVE, 80, 30)
                    send(MotionEvent.ACTION_DOWN, 20, 55)
                    send(MotionEvent.ACTION_MOVE, 80, 55)
                }
            }
            awaitInk(scenario, 50, 55)
            scenario.moveToState(Lifecycle.State.CREATED)
            scenario.moveToState(Lifecycle.State.RESUMED)
            ready(scenario)
            scenario.onActivity { a ->
                with(Pen(a, a.canvas)) {
                    send(MotionEvent.ACTION_MOVE, 80, 85)
                    send(MotionEvent.ACTION_DOWN, 20, 85)
                    send(MotionEvent.ACTION_UP, 20, 85)
                }
            }
            val image = awaitInk(scenario, 20, 85)
            assertFalse("finger wrote ink", image.dark(20, 15))
            assertTrue(image.dark(20, 30))
            assertFalse("cancel drew a line", image.dark(50, 30))
            assertTrue(image.dark(50, 55))
            assertFalse("stale MOVE wrote ink", image.dark(80, 85))
        }
    }
}
