package dev.victorcarreras.nib

import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

/**
 * Caps how many connections may be in the middle of their handshake at once, so a peer that
 * stalls can't tie the device up. A slot is only held for the handshake and the first byte: once
 * a connection has said what it is for, it no longer counts.
 */
class HandshakeLimiter(private val max: Int) {
    private val count = AtomicInteger(0)

    val inProgress: Int get() = count.get()

    /** A slot, or null if [max] handshakes are already in progress. */
    fun acquire(): Ticket? {
        if (count.incrementAndGet() > max) {
            count.decrementAndGet()
            return null
        }
        return Ticket()
    }

    inner class Ticket {
        private val released = AtomicBoolean(false)

        /** Gives the slot back. Calling it again does nothing. */
        fun release() {
            if (released.compareAndSet(false, true)) count.decrementAndGet()
        }
    }
}
