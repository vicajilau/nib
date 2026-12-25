package dev.victorcarreras.nib

import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.IOException
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction

/** One kind of content of a copy. */
class ClipItem(val mime: String, val data: ByteArray) {
    override fun equals(other: Any?) = other is ClipItem && mime == other.mime && data.contentEquals(other.data)
    override fun hashCode() = 31 * mime.hashCode() + data.contentHashCode()
}

/** What one copy holds. */
class Clip(val items: List<ClipItem>) {
    val size: Int get() = items.sumOf { it.data.size }

    fun dataOf(mime: String): ByteArray? = items.firstOrNull { it.mime == mime }?.data

    override fun equals(other: Any?) = other is Clip && items == other.items
    override fun hashCode() = items.hashCode()
}

/**
 * The messages of the clipboard port, matching the host's `clipboard.rs`: a 4-byte big-endian
 * length of the rest, a count of items, and for each item the length of its type and the type,
 * then the 4-byte length of its data and the data. What arrives is checked before anything is
 * done with it: only the kinds that are shared, each being what it says, within the limit.
 */
object ClipboardProtocol {
    const val PORT = 6004

    /** What the computer says when it is sharing its clipboard. */
    const val SYNCING = 1

    const val TEXT = "text/plain;charset=utf-8"
    const val HTML = "text/html"
    const val PNG = "image/png"

    /** The most that is shared in one copy, all its items together. */
    const val MAX_CLIP = 16 * 1024 * 1024
    private const val MAX_ITEMS = 4
    private val ALLOWED = setOf(TEXT, HTML, PNG)
    private val PNG_HEADER = byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte(), 0x0d, 0x0a, 0x1a, 0x0a)

    fun isValid(mime: String, data: ByteArray): Boolean = when (mime) {
        TEXT, HTML -> isUtf8(data)
        PNG -> data.size >= PNG_HEADER.size && PNG_HEADER.indices.all { data[it] == PNG_HEADER[it] }
        else -> false
    }

    private fun isUtf8(data: ByteArray): Boolean = try {
        Charsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
            .decode(java.nio.ByteBuffer.wrap(data))
        true
    } catch (_: CharacterCodingException) {
        false
    }

    @Throws(IOException::class)
    fun write(out: DataOutputStream, clip: Clip) {
        if (clip.items.isEmpty() || clip.items.size > MAX_ITEMS || clip.size > MAX_CLIP) throw IOException("Not shareable")
        val body = java.io.ByteArrayOutputStream()
        val b = DataOutputStream(body)
        b.writeByte(clip.items.size)
        for (item in clip.items) {
            if (item.mime !in ALLOWED) throw IOException("Kind not shared: ${item.mime}")
            val mime = item.mime.toByteArray(Charsets.US_ASCII)
            b.writeByte(mime.size)
            b.write(mime)
            b.writeInt(item.data.size)
            b.write(item.data)
        }
        out.writeInt(body.size())
        body.writeTo(out)
        out.flush()
    }

    @Throws(IOException::class)
    fun read(input: DataInputStream): Clip {
        val length = input.readInt()
        if (length < 0 || length > MAX_CLIP + 1024) throw IOException("Message too large")
        val body = ByteArray(length)
        input.readFully(body)
        val s = DataInputStream(java.io.ByteArrayInputStream(body))
        val count = s.readUnsignedByte()
        if (count == 0 || count > MAX_ITEMS) throw IOException("Bad item count")
        val items = ArrayList<ClipItem>()
        repeat(count) {
            val mimeBytes = ByteArray(s.readUnsignedByte())
            s.readFully(mimeBytes)
            val mime = String(mimeBytes, Charsets.US_ASCII)
            val size = s.readInt()
            if (size < 0 || size > s.available()) throw IOException("Bad item size")
            val data = ByteArray(size)
            s.readFully(data)
            if (mime !in ALLOWED || !isValid(mime, data) || items.any { it.mime == mime }) throw IOException("Bad item: $mime")
            items.add(ClipItem(mime, data))
        }
        val clip = Clip(items)
        if (clip.size > MAX_CLIP) throw IOException("Message too large")
        return clip
    }
}
