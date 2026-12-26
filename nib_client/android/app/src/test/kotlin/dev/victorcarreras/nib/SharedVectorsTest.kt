package dev.victorcarreras.nib

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.io.IOException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The vectors in `test-vectors/protocol.txt`, which the host and the iOS client check too, so that
 * all of them keep reading and writing the same bytes.
 */
class SharedVectorsTest {
    private fun of(kind: String): List<List<String>> {
        val file = File("../../../test-vectors/protocol.txt")
        val found = file.readLines()
            .filter { !it.startsWith("#") && it.isNotBlank() }
            .map { it.split("\t") }
            .filter { it[0] == kind }
            .map { it.drop(1) }
        assertTrue("no `$kind` vectors", found.isNotEmpty())
        return found
    }

    private fun unhex(text: String) = ByteArray(text.length / 2) { text.substring(it * 2, it * 2 + 2).toInt(16).toByte() }

    private fun hex(bytes: ByteArray) = bytes.joinToString("") { "%02x".format(it) }

    private fun reader(wire: ByteArray) = DataInputStream(ByteArrayInputStream(wire))

    @Test
    fun theCommitmentsAreTheSame() {
        for (v in of("commitment")) {
            assertEquals(v[1], hex(PairingProtocol.commitment(unhex(v[0]))))
        }
    }

    @Test
    fun thePairingCodesAreTheSame() {
        for (v in of("pairing-code")) {
            assertEquals(v[4], PairingProtocol.code(unhex(v[0]), unhex(v[1]), unhex(v[2]), unhex(v[3])))
        }
    }

    @Test
    fun theCopiesReadAsTheirItemsAndWriteBackTheSameBytes() {
        for (v in of("clipboard-ok")) {
            val wire = unhex(v[0])
            val items = v[1].split("|").map {
                val at = it.lastIndexOf('=')
                ClipItem(it.substring(0, at), unhex(it.substring(at + 1)))
            }
            val clip = ClipboardProtocol.read(reader(wire))
            assertEquals(v[1], Clip(items), clip)
            val out = ByteArrayOutputStream()
            ClipboardProtocol.write(DataOutputStream(out), clip)
            assertArrayEquals(v[1], wire, out.toByteArray())
        }
    }

    @Test
    fun theCopiesThatMustBeRefusedAre() {
        for (v in of("clipboard-bad")) {
            assertThrows(v[1], IOException::class.java) { ClipboardProtocol.read(reader(unhex(v[0]))) }
        }
    }
}
