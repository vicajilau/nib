package dev.victorcarreras.nib

/**
 * What a computer that connects is told, from what is known of it once the handshake has proved
 * who it is. It is the one place that says who may stream, who is told it is no longer paired and
 * who is refused, so it is tested without a network.
 */
object ConnectionPolicy {
    /** The answer is no: the computer is not paired, or there is no pairing window open. */
    const val REFUSED = 0

    /** The answer is yes, and the connection goes on. */
    const val ACCEPTED = 1

    /** The device already has a computer streaming to it. */
    const val BUSY = 2

    /** A paired computer may stream, unless another one already is. One that is not paired may not. */
    fun forStream(paired: Boolean, linkIsUp: Boolean): Int = when {
        !paired -> REFUSED
        linkIsUp -> BUSY
        else -> ACCEPTED
    }

    /** A computer that asks whether it is still paired is told, and nothing else happens. */
    fun forProbe(paired: Boolean): Int = if (paired) ACCEPTED else REFUSED

    /** A computer can have this device forget it only if it is paired, and only itself. */
    fun forForget(paired: Boolean): Int = if (paired) ACCEPTED else REFUSED
}
