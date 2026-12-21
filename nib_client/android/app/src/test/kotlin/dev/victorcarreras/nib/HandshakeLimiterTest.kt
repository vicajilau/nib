package dev.victorcarreras.nib

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class HandshakeLimiterTest {
    @Test
    fun refusesOnlyWhileTheLimitIsReached() {
        val limiter = HandshakeLimiter(2)
        val first = limiter.acquire()
        assertNotNull(first)
        assertNotNull(limiter.acquire())
        assertNull(limiter.acquire())
        assertEquals(2, limiter.inProgress)
        first!!.release()
        assertNotNull(limiter.acquire())
    }

    @Test
    fun manyConnectionsInSequenceNeverUseUpTheSlots() {
        // The bug this guards against: a slot that is never given back, so that after a few
        // connections in total every new one is refused.
        val limiter = HandshakeLimiter(4)
        repeat(100) {
            val ticket = limiter.acquire()
            assertNotNull("connection $it was refused", ticket)
            ticket!!.release()
        }
        assertEquals(0, limiter.inProgress)
    }

    @Test
    fun releasingTwiceGivesBackOnlyOneSlot() {
        val limiter = HandshakeLimiter(1)
        val ticket = limiter.acquire()!!
        ticket.release()
        ticket.release()
        assertNotNull(limiter.acquire())
        assertNull(limiter.acquire())
    }
}
