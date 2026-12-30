package dev.victorcarreras.nib

import java.io.ByteArrayInputStream
import java.io.EOFException
import java.io.InputStream
import java.net.SocketTimeoutException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class FrameReaderTest {
    private fun framed(vararg frames: ByteArray): ByteArray =
        frames.fold(ByteArray(0)) { all, frame ->
            val length = frame.size
            all + byteArrayOf(
                (length shr 24).toByte(), (length shr 16).toByte(),
                (length shr 8).toByte(), length.toByte(),
            ) + frame
        }

    /** A stream that times out [timeouts] times before it gives [then]. */
    private class Quiet(private val timeouts: Int, private val then: ByteArray) : InputStream() {
        private var left = timeouts
        private val rest = ByteArrayInputStream(then)

        override fun read(): Int {
            if (left > 0) {
                left--
                throw SocketTimeoutException("quiet")
            }
            return rest.read()
        }
    }

    @Test
    fun `frames come out one after another`() {
        val reader = FrameReader(
            ByteArrayInputStream(framed(byteArrayOf(1, 2, 3), byteArrayOf(4))),
        ) { true }
        assertArrayEquals(byteArrayOf(1, 2, 3), reader.next())
        assertArrayEquals(byteArrayOf(4), reader.next())
    }

    @Test
    fun `a length that cannot be right ends the stream's trust`() {
        val zero = byteArrayOf(0, 0, 0, 0)
        val reader = FrameReader(ByteArrayInputStream(zero)) { true }
        assertNull(reader.next())
        assertEquals(0, reader.lastLength)

        val huge = byteArrayOf(0x7f, 0, 0, 0)
        val other = FrameReader(ByteArrayInputStream(huge)) { true }
        assertNull(other.next())
        assertTrue(other.lastLength > FrameReader.MAX_FRAME)

        val negative = byteArrayOf(-1, -1, -1, -1)
        assertNull(FrameReader(ByteArrayInputStream(negative)) { true }.next())
    }

    @Test
    fun `a stream that ends is an end of file`() {
        val reader = FrameReader(ByteArrayInputStream(ByteArray(0))) { true }
        try {
            reader.next()
            fail("expected an end of file")
        } catch (_: EOFException) {
        }
    }

    @Test
    fun `a quiet link is waited for while the screen is out of view`() {
        val reader = FrameReader(Quiet(3, framed(byteArrayOf(9)))) { false }
        assertArrayEquals(byteArrayOf(9), reader.next())
    }

    @Test
    fun `a quiet link is a lost one while the screen is in view`() {
        val reader = FrameReader(Quiet(1, framed(byteArrayOf(9)))) { true }
        try {
            reader.next()
            fail("expected a timeout")
        } catch (_: SocketTimeoutException) {
        }
    }
}
