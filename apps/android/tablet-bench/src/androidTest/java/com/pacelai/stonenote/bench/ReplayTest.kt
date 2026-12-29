package com.pacelai.stonenote.bench

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test

// Optional emulator workload. A local fixture supplies original entry offsets
// and complete batches. This bypasses MotionEvent dispatch and hardware input.
class ReplayTest {
    @Test fun replayLocalBatches() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("replay") == "true")
        val files = InstrumentationRegistry.getInstrumentation().targetContext.filesDir
        val results = mutableListOf<Result>()
        ActivityScenario.launch(BenchActivity::class.java).use { scenario ->
            for (mode in Mode.entries) {
                val t = Trial(mode)
                val ranges = mutableListOf<IntRange>()
                var from = 0
                File(files, "replay-$mode.tsv").forEachLine { line ->
                    val v = line.split('\t')
                    if (v[0] == "0") t.beginBatch()
                    val row = t.reserve()!!
                    row.historyIndex = v[0].toInt()
                    row.historySize = v[1].toInt()
                    row.time = v[2].toLong()
                    row.entry = v[3].toLong()
                    row.x = v[4].toFloat()
                    row.y = v[5].toFloat()
                    row.pressure = v[6].toFloat()
                    row.action = if (t.count == 1) 0 else 2
                    if (row.current) {
                        ranges.add(from until t.count)
                        from = t.count
                    }
                }
                assertEquals(t.count, from)
                assertTrue(t.count > 0)
                val deadline = SystemClock.uptimeMillis() + 6000
                var ready = false
                while (!ready && SystemClock.uptimeMillis() < deadline) {
                    scenario.onActivity { ready = it.ink.ready && it.hasWindowFocus() }
                    if (!ready) Thread.sleep(50)
                }
                assertTrue(ready)
                val done = CountDownLatch(1)
                val handler = Handler(Looper.getMainLooper())
                scenario.onActivity { a ->
                    val pad = a.dashboard.pad
                    pad.keepScreenOn = true
                    t.setup = Setup(Source(-1, "Replay", 0, 0, false, 0, ""),
                        android.os.Build.MODEL, android.os.Build.VERSION.SDK_INT, pad.display.refreshRate,
                        pad.width, pad.height, pad.resources.displayMetrics.density, pad.display.rotation,
                        2, 0, 0)
                    t.live = true
                    t.requested = mode == Mode.B // copied from source, no OS request in replay
                    a.ink.begin(t)
                    t.down = SystemClock.uptimeNanos() + 250_000_000L
                    for (i in 0 until t.count) t[i].time += t.down
                    for (range in ranges) {
                        val due = t.down + t[range.last].entry
                        handler.postAtTime({
                            val now = SystemClock.uptimeNanos()
                            for (i in range) t[i].entry = now
                            t.sent += range.last - range.first + 1
                            a.ink.enqueue(t, range.first, range.last + 1)
                            if (range.last == t.count - 1) a.ink.finish(t) { done.countDown() }
                        }, (due + 999_999) / 1_000_000)
                    }
                }
                assertTrue(done.await(32, TimeUnit.SECONDS))
                assertNull(t.failure)
                assertEquals(t.count, t.consumed)
                assertTrue(t[t.count - 1].submit > 0)
                results.add(t.summarize(Stop.COMPLETE))
                assertTrue(results.last().valid)
            }
        }
        File(files, "replay-results.csv").bufferedWriter().use { exportCsv(results, it) }
    }
}
