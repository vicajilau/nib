package dev.victorcarreras.nib

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ClipboardProtocolTest {
    private val png = byteArrayOf(0x89.toByte(), 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3)

    private fun text(s: String) = ClipItem(ClipboardProtocol.TEXT, s.toByteArray())

    private fun roundTrip(clip: Clip): Clip {
        val out = ByteArrayOutputStream()
        ClipboardProtocol.write(DataOutputStream(out), clip)
        return ClipboardProtocol.read(DataInputStream(ByteArrayInputStream(out.toByteArray())))
    }

    private fun raw(mime: String, data: ByteArray): ByteArray {
        val body = ByteArrayOutputStream()
        val b = DataOutputStream(body)
        b.writeByte(1)
        b.writeByte(mime.length)
        b.write(mime.toByteArray())
        b.writeInt(data.size)
        b.write(data)
        val out = ByteArrayOutputStream()
        DataOutputStream(out).apply { writeInt(body.size()); write(body.toByteArray()) }
        return out.toByteArray()
    }

    private fun parse(bytes: ByteArray) = ClipboardProtocol.read(DataInputStream(ByteArrayInputStream(bytes)))

    @Test
    fun aCopyComesOutAsItWentIn() {
        val clip = Clip(listOf(text("hello, wörld"), ClipItem(ClipboardProtocol.HTML, "<b>hi</b>".toByteArray()), ClipItem(ClipboardProtocol.PNG, png)))
        assertEquals(clip, roundTrip(clip))
        assertEquals(1, roundTrip(Clip(listOf(text("")))).items.size)
    }

    @Test
    fun whatIsNotWhatItSaysIsRefused() {
        assertThrows(IOException::class.java) { parse(raw(ClipboardProtocol.TEXT, byteArrayOf(0xff.toByte(), 0xfe.toByte()))) }
        assertThrows(IOException::class.java) { parse(raw(ClipboardProtocol.PNG, "GIF89a".toByteArray())) }
        assertThrows(IOException::class.java) { parse(raw("application/x-evil", "x".toByteArray())) }
    }

    @Test
    fun oversizedOrRepeatedItemsAreRefused() {
        assertThrows(IOException::class.java) {
            ClipboardProtocol.write(DataOutputStream(ByteArrayOutputStream()), Clip(listOf(ClipItem(ClipboardProtocol.TEXT, ByteArray(ClipboardProtocol.MAX_CLIP + 1)))))
        }
        assertThrows(IOException::class.java) { roundTrip(Clip(listOf(text("a"), text("b")))) }
        assertThrows(IOException::class.java) { parse(byteArrayOf(0x7f, 0, 0, 0)) }
        assertTrue(ClipboardProtocol.isValid(ClipboardProtocol.PNG, png))
    }
}
