package dev.victorcarreras.nib

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager

/**
 * What the microphone needs from the rest of the app: the permission to record, and a way to tell
 * the person on the screen that it is recording.
 */
object MicAccess {
    @Volatile var context: Context? = null

    /** Asks the person for the permission to record. */
    @Volatile var requestPermission: (() -> Unit)? = null

    /** Told whether the microphone is being sent to the computer. */
    @Volatile var onActive: ((Boolean) -> Unit)? = null

    fun hasPermission(): Boolean =
        context?.checkCallingOrSelfPermission(Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED
}
