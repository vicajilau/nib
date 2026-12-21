package dev.victorcarreras.nib

import android.content.Context

/**
 * The computers this device has been paired with, by certificate fingerprint. A computer that
 * isn't in this list can't start a stream; forgetting one takes effect on its next connection.
 */
class TrustedComputers(context: Context) {
    private val prefs = context.getSharedPreferences("nib_wifi", Context.MODE_PRIVATE)

    @Synchronized
    fun list(): Set<String> = prefs.getStringSet(KEY, emptySet())!!.toSet()

    fun contains(fingerprintHex: String): Boolean = fingerprintHex in list()

    @Synchronized
    fun add(fingerprintHex: String) {
        prefs.edit().putStringSet(KEY, list() + fingerprintHex).commit()
    }

    @Synchronized
    fun remove(fingerprintHex: String) {
        prefs.edit().putStringSet(KEY, list() - fingerprintHex).commit()
    }

    private companion object {
        const val KEY = "paired"
    }
}
