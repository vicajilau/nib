package dev.victorcarreras.nib

import java.util.concurrent.atomic.AtomicBoolean

/**
 * The time in which a computer that is not paired may pair. The user opens it, and it admits one
 * attempt: whoever uses it first closes it, and so does the time running out.
 */
class PairingWindow {
    private val open = AtomicBoolean(false)

    /** Whether a computer may pair now. */
    val isOpen: Boolean get() = open.get()

    /** Opens it, or keeps it open. */
    fun open() = open.set(true)

    /** Takes the one attempt: true for the first caller while it is open, false for any other. */
    fun use(): Boolean = open.compareAndSet(true, false)

    /** Closes it. True if it was open, which is when what shows it must be updated. */
    fun close(): Boolean = open.getAndSet(false)
}
