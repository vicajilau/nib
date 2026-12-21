package dev.victorcarreras.nib

import java.io.DataInputStream
import java.io.IOException
import java.io.OutputStream
import java.security.MessageDigest
import java.security.SecureRandom

/**
 * The device's half of pairing, matching the host's `pairing.rs` (read its header for the wire
 * format and for why it resists a machine in the middle). Messages are `[type][length][payload]`.
 *
 * The device sends its commitment first, then reveals its nonce only after the computer has sent
 * its own, so neither side can tune a nonce after seeing the other's.
 */
object PairingProtocol {
    private const val COMMIT = 0x10
    private const val NONCE = 0x11
    private const val REVEAL = 0x12
    private const val CONFIRM = 0x13
    private const val NAME = 0x14
    private const val NONCE_LEN = 16
    private const val MAX_NAME = 64

    private fun sha256(vararg parts: ByteArray): ByteArray =
        MessageDigest.getInstance("SHA-256").also { md -> parts.forEach { md.update(it) } }.digest()

    fun commitment(nonce: ByteArray): ByteArray = sha256("nib-pair-commit".toByteArray(), nonce)

    /** The six digits both screens must show. */
    fun code(pc: ByteArray, tablet: ByteArray, noncePc: ByteArray, nonceTablet: ByteArray): String {
        val d = sha256("nib-pair-code".toByteArray(), pc, tablet, noncePc, nonceTablet)
        val value = ((d[0].toLong() and 0xff) shl 24 or
            ((d[1].toLong() and 0xff) shl 16) or
            ((d[2].toLong() and 0xff) shl 8) or
            (d[3].toLong() and 0xff)) % 1_000_000
        return "%06d".format(value)
    }

    private fun send(out: OutputStream, type: Int, payload: ByteArray) {
        out.write(byteArrayOf(type.toByte(), payload.size.toByte()) + payload)
        out.flush()
    }

    private fun receive(input: DataInputStream, type: Int, length: Int): ByteArray {
        val t = input.readUnsignedByte()
        val n = input.readUnsignedByte()
        if (t != type || n != length) throw IOException("pairing protocol violation")
        return ByteArray(n).also { input.readFully(it) }
    }

    /** Steps 1 to 4. Returns the code to show the user. */
    fun exchange(input: DataInputStream, out: OutputStream, pc: ByteArray, tablet: ByteArray): String {
        val nonceTablet = ByteArray(NONCE_LEN).also { SecureRandom().nextBytes(it) }
        send(out, COMMIT, commitment(nonceTablet))
        val noncePc = receive(input, NONCE, NONCE_LEN)
        send(out, REVEAL, nonceTablet)
        return code(pc, tablet, noncePc, nonceTablet)
    }

    /** Step 5. True only when the user here and the one at the computer both confirmed. */
    fun confirm(input: DataInputStream, out: OutputStream, accepted: Boolean): Boolean {
        send(out, CONFIRM, byteArrayOf(if (accepted) 1 else 0))
        val theirs = receive(input, CONFIRM, 1)[0].toInt()
        return when (theirs) {
            0 -> false
            1 -> accepted
            else -> throw IOException("pairing protocol violation")
        }
    }

    /**
     * Step 7: the name the computer asks to be listed as. Display text from a peer that was just
     * trusted, so it is cut, stripped of control characters and never empty.
     */
    fun receiveName(input: DataInputStream): String {
        val type = input.readUnsignedByte()
        val length = input.readUnsignedByte()
        if (type != NAME || length > MAX_NAME) throw IOException("pairing protocol violation")
        val raw = ByteArray(length).also { input.readFully(it) }
        val name = String(raw, Charsets.UTF_8).filter { !it.isISOControl() }.trim()
        return name.ifEmpty { "Computer" }
    }

    /** Step 6, sent only after both confirmed. */
    fun sendName(out: OutputStream, name: String) {
        val bytes = name.toByteArray().let { if (it.size > MAX_NAME) it.copyOf(MAX_NAME) else it }
        send(out, NAME, bytes)
    }
}
