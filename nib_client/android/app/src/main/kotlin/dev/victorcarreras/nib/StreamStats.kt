package dev.victorcarreras.nib

/**
 * What the video does on the device, counted, so that a stream that is not smooth can be told
 * apart from one that is: how many frames arrive and how many are shown, and the longest wait
 * between two of each (what is seen as a stutter). The host counts its own side the same way.
 */
class StreamStats(startMillis: Long) {
    /** What happened during one period. */
    data class Report(
        val seconds: Double,
        val received: Int,
        val shown: Int,
        val longestReceiveGapMillis: Long,
        val longestShowGapMillis: Long,
    ) {
        val receivedPerSecond get() = received / seconds
        val shownPerSecond get() = shown / seconds
    }

    private var since = startMillis
    private var received = 0
    private var shown = 0
    private var lastReceived: Long? = null
    private var lastShown: Long? = null
    private var longestReceive = 0L
    private var longestShow = 0L

    @Synchronized
    fun received(nowMillis: Long) {
        lastReceived?.let { longestReceive = maxOf(longestReceive, nowMillis - it) }
        lastReceived = nowMillis
        received++
    }

    @Synchronized
    fun shown(nowMillis: Long) {
        lastShown?.let { longestShow = maxOf(longestShow, nowMillis - it) }
        lastShown = nowMillis
        shown++
    }

    /**
     * The report of the period that is over, if it is, and a fresh start. A wait that is still
     * going on at the end counts, as nothing arriving for the whole period is the longest there is.
     */
    @Synchronized
    fun report(nowMillis: Long): Report? {
        val elapsed = nowMillis - since
        if (elapsed < EVERY_MILLIS) return null
        val report = Report(
            seconds = elapsed / 1000.0,
            received = received,
            shown = shown,
            longestReceiveGapMillis = maxOf(longestReceive, lastReceived?.let { nowMillis - it } ?: 0L),
            longestShowGapMillis = maxOf(longestShow, lastShown?.let { nowMillis - it } ?: 0L),
        )
        since = nowMillis
        received = 0
        shown = 0
        longestReceive = 0
        longestShow = 0
        return report
    }

    companion object {
        const val EVERY_MILLIS = 5_000L
    }
}
