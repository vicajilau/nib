package dev.victorcarreras.nib

import android.content.Context

/** A computer this device has been paired with. */
data class Computer(val fingerprint: String, val name: String?)

/**
 * The computers this device has been paired with, by certificate fingerprint. A computer that
 * isn't in this list can't start a stream; forgetting one takes effect on its next connection.
 *
 * Each entry is `fingerprint|name`. Entries stored before names existed are just the
 * fingerprint, and are read as having no name.
 */
class TrustedComputers(context: Context) {
    private val prefs = context.getSharedPreferences("nib_wifi", Context.MODE_PRIVATE)

    @Synchronized
    fun list(): List<Computer> = prefs.getStringSet(KEY, emptySet())!!
        .map(::parse)
        .sortedBy { it.fingerprint }

    fun contains(fingerprintHex: String): Boolean = list().any { it.fingerprint == fingerprintHex }

    /** Trusts a computer, or updates the name of one already trusted. */
    @Synchronized
    fun add(fingerprintHex: String, name: String?) {
        val others = entries().filterNot { parse(it).fingerprint == fingerprintHex }
        val clean = name?.filter { it != SEPARATOR && !it.isISOControl() }?.trim()?.take(64)
        val entry = if (clean.isNullOrEmpty()) fingerprintHex else "$fingerprintHex$SEPARATOR$clean"
        prefs.edit().putStringSet(KEY, (others + entry).toSet()).commit()
    }

    @Synchronized
    fun remove(fingerprintHex: String) {
        val kept = entries().filterNot { parse(it).fingerprint == fingerprintHex }
        prefs.edit().putStringSet(KEY, kept.toSet()).commit()
    }

    private fun entries(): Set<String> = prefs.getStringSet(KEY, emptySet())!!.toSet()

    private companion object {
        const val KEY = "paired"
        const val SEPARATOR = '|'

        fun parse(entry: String): Computer {
            val at = entry.indexOf(SEPARATOR)
            return if (at < 0) Computer(entry, null)
            else Computer(entry.substring(0, at), entry.substring(at + 1).ifEmpty { null })
        }
    }
}
