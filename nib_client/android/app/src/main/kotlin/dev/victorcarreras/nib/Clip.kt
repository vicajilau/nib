package dev.victorcarreras.nib

/** What one copy holds. */
class Clip(val items: List<ClipItem>) {
    val size: Int get() = items.sumOf { it.data.size }

    fun dataOf(mime: String): ByteArray? = items.firstOrNull { it.mime == mime }?.data

    override fun equals(other: Any?) = other is Clip && items == other.items
    override fun hashCode() = items.hashCode()
}
