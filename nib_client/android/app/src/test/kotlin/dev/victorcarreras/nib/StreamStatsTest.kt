package dev.victorcarreras.nib

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class StreamStatsTest {
    @Test
    fun nothingIsReportedBeforeThePeriodIsOver() {
        val stats = StreamStats(0)
        stats.received(10)
        assertNull(stats.report(4_999))
    }

    @Test
    fun theFramesAndTheLongestWaitsAreCounted() {
        val stats = StreamStats(0)
        var at = 0L
        var frames = 0
        // 60 frames a second, with a stutter of 200 ms in what arrives, and the frame before it not shown.
        while (at < 4_980) {
            at += if (at == 1_984L) 200 else 16
            stats.received(at)
            if (at != 1_984L) stats.shown(at + 3)
            frames++
        }
        val report = stats.report(5_000)!!
        assertEquals(frames, report.received)
        assertEquals(frames - 1, report.shown)
        assertEquals(200L, report.longestReceiveGapMillis)
        assertEquals(216L, report.longestShowGapMillis)
        assertEquals(frames / 5.0, report.receivedPerSecond, 0.001)
    }

    @Test
    fun aPeriodStartsOverAfterItIsReported() {
        val stats = StreamStats(0)
        stats.received(100)
        stats.report(5_000)!!
        stats.received(5_100)
        assertNull(stats.report(9_000))
        assertEquals(1, stats.report(10_000)!!.received)
    }

    @Test
    fun aStreamThatReceivesNothingReportsAWaitAsLongAsThePeriod() {
        val stats = StreamStats(0)
        stats.received(100)
        assertEquals(4_900L, stats.report(5_000)!!.longestReceiveGapMillis)
    }
}
