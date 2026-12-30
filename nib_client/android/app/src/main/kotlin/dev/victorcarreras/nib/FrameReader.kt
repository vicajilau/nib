package dev.victorcarreras.nib

import java.io.DataInputStream
import java.io.InputStream
import java.net.SocketTimeoutException

/**
 * Reads the video the computer sends: each frame is its length, as four bytes, and then that many
 * bytes of H.264. It knows nothing of sockets or codecs, so it is tested with plain streams.
 *
 * [inView] says whether the screen can be seen. The computer sends no video while it cannot, so a
 * quiet link then is not a lost one and the wait goes on; when the screen is in view a quiet link
 * ends in [SocketTimeoutException], for the caller to take as a link that is gone.
 */
class FrameReader(input: InputStream, private val inView: () -> Boolean) {
    private val input = DataInputStream(input)

    /**
     * The next frame, or null when its length cannot be right: the stream is then out of step and
     * nothing after it can be trusted. A stream that ends throws [java.io.EOFException].
     */
    fun next(): ByteArray? {
        val length = readLength()
        if (length <= 0 || length > MAX_FRAME) return null
        val frame = ByteArray(length)
        input.readFully(frame)
        return frame
    }

    /** The length of the next frame. */
    var lastLength = 0
        private set

    private fun readLength(): Int {
        while (true) {
            try {
                lastLength = input.readInt()
                return lastLength
            } catch (e: SocketTimeoutException) {
                if (!inView()) continue
                throw e
            }
        }
    }

    companion object {
        /** The largest frame taken as real. */
        const val MAX_FRAME = 10 * 1024 * 1024
    }
}
