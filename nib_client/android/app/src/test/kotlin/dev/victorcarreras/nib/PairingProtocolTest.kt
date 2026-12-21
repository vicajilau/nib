package dev.victorcarreras.nib

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.IOException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class PairingProtocolTest {
    private fun filled(value: Int, length: Int) = ByteArray(length) { value.toByte() }

    @Test
    fun theCodeMatchesTheHostsTestVector() {
        // The same inputs as the host's `code_has_a_fixed_known_value`, checked there against an
        // independent implementation.
        val code = PairingProtocol.code(filled(1, 32), filled(2, 32), filled(3, 16), filled(4, 16))
        assertEquals("108806", code)
    }

    @Test
    fun theCodeDependsOnEveryInput() {
        val base = PairingProtocol.code(filled(1, 32), filled(2, 32), filled(3, 16), filled(4, 16))
        assertNotEquals(base, PairingProtocol.code(filled(9, 32), filled(2, 32), filled(3, 16), filled(4, 16)))
        assertNotEquals(base, PairingProtocol.code(filled(1, 32), filled(9, 32), filled(3, 16), filled(4, 16)))
        assertNotEquals(base, PairingProtocol.code(filled(1, 32), filled(2, 32), filled(9, 16), filled(4, 16)))
        assertNotEquals(base, PairingProtocol.code(filled(1, 32), filled(2, 32), filled(3, 16), filled(9, 16)))
    }

    @Test
    fun theCodeHasSixDigitsEvenWhenSmall() {
        repeat(200) { i ->
            val code = PairingProtocol.code(filled(i, 32), filled(2, 32), filled(3, 16), filled(4, 16))
            assertEquals(6, code.length)
            assertTrue(code.all { it.isDigit() })
        }
    }

    @Test
    fun theCommitmentIsTheHashOfTheNonce() {
        // SHA-256("nib-pair-commit" + 16 bytes of 0x01), computed independently in Python.
        assertEquals(
            "3d201f32ea71190a3b79ffa0b3eb71f8d235cf90d10fa2b4d36739c923af14a7",
            WifiIdentity.hex(PairingProtocol.commitment(filled(1, 16))),
        )
    }

    @Test
    fun theExchangeSendsTheCommitmentBeforeItAsksForTheOtherNonce() {
        // The computer's side of the conversation: its nonce, then nothing else is needed.
        val noncePc = filled(7, 16)
        val fromPc = ByteArrayOutputStream().apply {
            write(byteArrayOf(0x11, 16)); write(noncePc)
        }.toByteArray()
        val sent = ByteArrayOutputStream()
        val code = PairingProtocol.exchange(
            DataInputStream(ByteArrayInputStream(fromPc)), sent, filled(1, 32), filled(2, 32),
        )
        val out = sent.toByteArray()
        assertEquals(0x10, out[0].toInt())           // COMMIT first
        assertEquals(32, out[1].toInt())
        val commit = out.copyOfRange(2, 34)
        assertEquals(0x12, out[34].toInt())          // then REVEAL
        val nonceTablet = out.copyOfRange(36, 52)
        assertArrayEquals(PairingProtocol.commitment(nonceTablet), commit)
        assertEquals(PairingProtocol.code(filled(1, 32), filled(2, 32), noncePc, nonceTablet), code)
    }

    @Test
    fun aWrongMessageIsAProtocolViolation() {
        val wrong = byteArrayOf(0x12, 16) + filled(0, 16)
        try {
            PairingProtocol.exchange(
                DataInputStream(ByteArrayInputStream(wrong)), ByteArrayOutputStream(),
                filled(1, 32), filled(2, 32),
            )
            fail("expected a protocol violation")
        } catch (_: IOException) {
        }
    }

    @Test
    fun pairingNeedsBothUsersToConfirm() {
        fun run(mine: Boolean, theirs: Int): Boolean =
            PairingProtocol.confirm(
                DataInputStream(ByteArrayInputStream(byteArrayOf(0x13, 1, theirs.toByte()))),
                ByteArrayOutputStream(),
                mine,
            )
        assertTrue(run(true, 1))
        assertFalse(run(true, 0))
        assertFalse(run(false, 1))
        assertFalse(run(false, 0))
        try {
            run(true, 7)
            fail("expected a protocol violation")
        } catch (_: IOException) {
        }
    }

    private fun name(vararg bytes: Byte): DataInputStream =
        DataInputStream(ByteArrayInputStream(byteArrayOf(0x14, bytes.size.toByte()) + bytes))

    @Test
    fun theComputersNameIsReadAndCleaned() {
        assertEquals("Study PC", PairingProtocol.receiveName(name(*"Study PC".toByteArray())))
        assertEquals("PC[31m", PairingProtocol.receiveName(name(*"PC\n\u001b[31m".toByteArray())))
        assertEquals("Computer", PairingProtocol.receiveName(name(*"   ".toByteArray())))
    }

    @Test
    fun aNameThatIsTooLongOrOutOfPlaceIsAViolation() {
        val tooLong = byteArrayOf(0x14, 65) + ByteArray(65) { 'x'.code.toByte() }
        try {
            PairingProtocol.receiveName(DataInputStream(ByteArrayInputStream(tooLong)))
            fail("expected a protocol violation")
        } catch (_: IOException) {
        }
        try {
            PairingProtocol.receiveName(DataInputStream(ByteArrayInputStream(byteArrayOf(0x13, 1, 1))))
            fail("expected a protocol violation")
        } catch (_: IOException) {
        }
    }
}
