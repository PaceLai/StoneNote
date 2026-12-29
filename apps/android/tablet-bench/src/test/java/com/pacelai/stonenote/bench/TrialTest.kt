package com.pacelai.stonenote.bench

import java.io.StringWriter
import org.junit.Assert.*
import org.junit.Test

class TrialTest {
    private fun trial(mode: Mode = Mode.A): Trial = Trial(mode).apply {
        setup = Setup(Source(3, "Tablet, \"Pen\"", 1386, 1, true, 16386, "pressure [0,1]"),
            "Test", 37, 120f, 1000, 800, 2f, 1, 2, 0, 16386)
        down = 500L * SECOND
    }

    private fun Trial.add(ms: Long, history: Int = 0, delay: Long = 2) {
        beginBatch()
        for (i in 0..history) reserve()!!.apply {
            action = 2
            historyIndex = i
            historySize = history
            time = down + (ms - history + i) * 1_000_000
            entry = down + (ms + delay) * 1_000_000
            x = 20.125f + i * .25f
            y = 20f
            pressure = 1.125f
        }
    }

    @Test fun boundaryBatchesSplitByEventTime() {
        val t = trial()
        t.add(3000, 1)
        t.add(3002, 1)
        t.add(23000, 1)
        assertEquals(listOf("warmup", "record", "record", "record", "record", "tail"),
            (0 until t.count).map { t.phase(t[it]) })
        val r = t.summarize(Stop.COMPLETE)
        assertEquals(4, r.samples)
        assertEquals(2, r.callbacks)
        assertEquals(2, r.batched)
        assertEquals(4, r.fractional)
        assertEquals(3, r.samePixelChanges)
        assertEquals(1.125f, r.pressureMax)
        assertEquals(2.0, r.p99)
    }

    @Test fun frequencyAndNearestRankAreIndependentOfBatching() {
        val t = trial()
        for (i in 0 until 10000) t.add(3001L + i * 2, 1)
        val r = t.summarize(Stop.COMPLETE)
        assertTrue(r.valid)
        assertEquals(1000.0, r.sampleHz)
        assertEquals(500.0, r.callbackHz)
        val varied = trial()
        for (i in 1..100) varied.add(3000L + i * 100, 2, i.toLong())
        val q = varied.summarize(Stop.MANUAL)
        assertEquals(50.0, q.p50)
        assertEquals(95.0, q.p95)
        assertEquals(99.0, q.p99)
        assertFalse(q.valid)
    }

    @Test fun incompleteOrNonmonotonicRunsCannotPass() {
        val t = trial(Mode.B)
        assertNull(t.summarize(Stop.MANUAL).p50)
        t.add(3000, delay = -1)
        t.add(22001)
        assertEquals(-1.0, t.summarize(Stop.MANUAL).p50)
        assertFalse(t.summarize(Stop.COMPLETE).valid)
        t.requested = true
        assertTrue(t.summarize(Stop.COMPLETE).valid)
        for (reason in Stop.entries.filterNot { it == Stop.COMPLETE })
            assertFalse(t.summarize(reason).valid)
        t.add(22001)
        t.add(22000)
        val r = t.summarize(Stop.COMPLETE)
        assertFalse(r.valid)
        assertEquals(1, r.backwards)
        assertEquals(1, r.equalTimes)
    }

    @Test fun exportPreservesEndSampleTimestampAndCsvEscaping() {
        val t = trial()
        t.add(3001, 1)
        t.add(3002)
        t[2].action = 1
        val r = t.summarize(Stop.LIFT)
        assertEquals(2, r.samples)
        val w = StringWriter()
        exportCsv(listOf(r), w)
        val lines = w.toString().trimEnd().lines()
        assertEquals(4, lines.size)
        assertTrue(lines[1].contains("\"Tablet, \"\"Pen\"\"\""))
        assertTrue(lines[1].contains("false,record,503000000000,503003000000,3000000,20.125,20.0,1.125"))
        assertTrue(lines[3].contains("true,end,"))
    }

    @Test fun renderMetricsUseCurrentPointsAndSubmittedFramesInRecordOnly() {
        val t = trial()
        t.live = true
        t.requestedHz = 144f
        t.adapter = "Test, Vulkan"
        fun batch(ms: Long, queue: Long, draw: Long?) {
            t.add(ms, history = 1)
            val current = t[t.count - 1]
            for (i in t.count - 2 until t.count) {
                t[i].queued = current.entry
                t[i].taken = current.entry + queue * 1_000_000
            }
            if (draw != null) {
                current.vsync = current.taken
                current.drawStart = current.taken + 1_000_000
                current.submit = current.drawStart + draw * 1_000_000
            }
        }
        batch(2900, 40, 50)
        batch(3000, 1, 1)
        batch(5000, 5, null)
        batch(22992, 1, 9)
        batch(23000, 40, 50)
        t.sent = t.count
        t.consumed = t.count
        val result = t.summarize(Stop.COMPLETE)
        assertTrue(result.valid)
        val stats = result.render!!
        assertEquals(.05, stats.fps)
        assertEquals(5.0, stats.queue)
        assertEquals(13.0, stats.age)
        assertEquals(9.0, stats.draw)
        assertEquals(50.0, stats.overPercent) // 120 Hz reported at DOWN
        val csv = StringWriter()
        exportCsv(listOf(result), csv)
        val lines = csv.toString().lines()
        assertEquals(51, lines.first().split(',').size)
        assertTrue(lines[4].endsWith("true,144.0,\"Test, Vulkan\",10,10,0,\"\"," +
            "503002000000,503003000000,503003000000,503004000000,503005000000"))
        t.consumed--
        assertFalse(t.summarize(Stop.COMPLETE).valid)
        t.consumed++
        t.failure = "Surface lost"
        assertFalse(t.summarize(Stop.COMPLETE).valid)
        t.failure = null
        t[7].submit = 0
        assertFalse(t.summarize(Stop.COMPLETE).valid)
    }

    @Test fun fixedCapacityDoesNotOverwrite() {
        val t = Trial(Mode.A, 1)
        t.add(3000)
        assertNull(t.reserve())
        assertEquals(1, t.count)
        assertEquals(3 * SECOND, t[0].time)
    }
}
