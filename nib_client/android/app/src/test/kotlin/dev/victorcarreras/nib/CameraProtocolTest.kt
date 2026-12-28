package dev.victorcarreras.nib

import dev.victorcarreras.nib.CameraProtocol.Mode
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.EOFException

class CameraProtocolTest {
    private fun bytes(vararg values: Int) = ByteArray(values.size) { values[it].toByte() }

    @Test
    fun `what the computer wants filmed is read`() {
        val config = CameraProtocol.parseConfig(
            "facing=back\nwidth=1280\nheight=720\nfps=30\nkbps=4000\n".toByteArray(),
        )
        assertEquals(CameraProtocol.Config(false, 1280, 720, 30, 4000), config)
        assertEquals(true, CameraProtocol.parseConfig(
            "facing=front\nwidth=640\nheight=480\nfps=15\nkbps=900\n".toByteArray(),
        )?.front)
    }

    @Test
    fun `a request that makes no sense is not filmed`() {
        for (text in listOf(
            "",
            "facing=sideways\nwidth=1280\nheight=720\nfps=30\nkbps=4000\n",
            "facing=front\nwidth=1280\nheight=720\nfps=30\n",
            "facing=front\nwidth=0\nheight=720\nfps=30\nkbps=4000\n",
            "facing=front\nwidth=1280\nheight=720\nfps=900\nkbps=4000\n",
            "facing=front\nwidth=x\nheight=720\nfps=30\nkbps=4000\n",
        )) {
            assertNull(text, CameraProtocol.parseConfig(text.toByteArray()))
        }
    }

    @Test
    fun `the messages are the ones the computer reads`() {
        // The same bytes the host's own tests write and read, so the two ends cannot drift apart.
        assertArrayEquals(
            bytes(3, 2, 0, 0, 0, 90, 0),
            CameraProtocol.rotation(90),
        )
        val started = CameraProtocol.started(Mode(1280, 720, 30))
        assertEquals(1, started[0].toInt())
        assertEquals("1280x720@30", String(started.copyOfRange(5, started.size)))
        val frame = CameraProtocol.frame(1_234_567L, true, bytes(0, 0, 0, 1, 0x67))
        assertEquals(2, frame[0].toInt())
        assertEquals(9 + 5, frame[1].toInt() and 0xFF)
        // The time it was taken, 1_234_567 = 0x12D687, little endian, then 1 for a key frame.
        assertArrayEquals(bytes(0x87, 0xD6, 0x12, 0, 0, 0, 0, 0, 1), frame.copyOfRange(5, 14))
        assertArrayEquals(bytes(0, 0, 0, 1, 0x67), frame.copyOfRange(14, frame.size))
    }

    @Test
    fun `a message from the computer is read whole, however it arrives`() {
        val wire = bytes(2, 4, 0, 0, 0, 0xC4, 0x09, 0, 0, 3, 0, 0, 0, 0)
        val input = ByteArrayInputStream(wire)
        val bitrate = CameraProtocol.readMessage(input)!!
        assertEquals(CameraProtocol.TO_BITRATE, bitrate.kind)
        assertEquals(2500, CameraProtocol.bitrateOf(bitrate))
        val keyFrame = CameraProtocol.readMessage(input)!!
        assertEquals(CameraProtocol.TO_KEY_FRAME, keyFrame.kind)
        assertNull(CameraProtocol.bitrateOf(keyFrame))
        assertNull("it hung up", CameraProtocol.readMessage(input))
    }

    @Test
    fun `a message cut short or too long is not read`() {
        assertNull(CameraProtocol.readMessage(ByteArrayInputStream(bytes(2, 4, 0, 0, 0, 1))))
        val huge = ByteArrayInputStream(bytes(2, 0xFF, 0xFF, 0xFF, 0x7F))
        var refused = false
        try {
            CameraProtocol.readMessage(huge)
        } catch (_: EOFException) {
            refused = true
        }
        assertTrue(refused)
    }

    @Test
    fun `the device's turn is taken to the nearest quarter`() {
        assertEquals(0, CameraProtocol.quarterTurn(0))
        assertEquals(0, CameraProtocol.quarterTurn(44))
        assertEquals(90, CameraProtocol.quarterTurn(46))
        assertEquals(180, CameraProtocol.quarterTurn(170))
        assertEquals(270, CameraProtocol.quarterTurn(300))
        assertEquals(0, CameraProtocol.quarterTurn(340))
    }

    @Test
    fun `the picture is turned upright by the sensor's mounting and the way the device is held`() {
        // A phone, sensor mounted at 90, held upright: the back camera's picture is turned 90.
        assertEquals(90, CameraProtocol.uprightRotation(90, 0, false))
        // Turned a quarter one way the back camera's picture needs no turn.
        assertEquals(0, CameraProtocol.uprightRotation(90, 270, false))
        assertEquals(180, CameraProtocol.uprightRotation(90, 90, false))
        // The front camera turns the other way as the device is turned.
        assertEquals(270, CameraProtocol.uprightRotation(270, 0, true))
        assertEquals(180, CameraProtocol.uprightRotation(270, 90, true))
        assertEquals(0, CameraProtocol.uprightRotation(270, 270, true))
    }

    @Test
    fun `what a camera offers is the biggest first, capped, and never above 1080p at 30`() {
        val offered = CameraProtocol.offer(
            listOf(
                Mode(4000, 3000, 30),
                Mode(1920, 1080, 60),
                Mode(1280, 720, 30),
                Mode(1920, 1080, 30),
                Mode(640, 480, 30),
                Mode(320, 240, 30),
                Mode(176, 144, 30),
                Mode(160, 120, 30),
            ),
        )
        assertEquals(
            listOf(Mode(1920, 1080, 30), Mode(1280, 720, 30), Mode(640, 480, 30), Mode(320, 240, 30), Mode(176, 144, 30), Mode(160, 120, 30)),
            offered,
        )
    }

    @Test
    fun `a 16 by 9 mode is offered even when bigger 4 by 3 ones would fill the list`() {
        val offered = CameraProtocol.offer(
            listOf(
                Mode(1920, 1080, 30), Mode(1920, 1012, 30), Mode(1728, 1080, 30), Mode(1440, 1080, 30),
                Mode(1280, 960, 30), Mode(1080, 1080, 30), Mode(1280, 768, 30), Mode(1280, 720, 30),
                Mode(1024, 768, 30), Mode(640, 480, 30),
            ),
        )
        assertEquals(Mode(1920, 1080, 30), offered.first())
        assert(Mode(1280, 720, 30) in offered)
    }

    @Test
    fun `a camera is a line of the hello only if it has something to offer`() {
        assertEquals(
            "camera.front=1280x720@30,640x480@30\n",
            CameraProtocol.helloLine("front", listOf(Mode(1280, 720, 30), Mode(640, 480, 30))),
        )
        assertEquals("", CameraProtocol.helloLine("back", emptyList()))
    }
}
