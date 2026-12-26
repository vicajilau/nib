package dev.victorcarreras.nib

/** One kind of content of a copy. */
class ClipItem(val mime: String, val data: ByteArray) {
    override fun equals(other: Any?) = other is ClipItem && mime == other.mime && data.contentEquals(other.data)
    override fun hashCode() = 31 * mime.hashCode() + data.contentHashCode()
}
