package dev.victorcarreras.nib

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager

/**
 * What the camera needs from the rest of the app: the permission to film, and a way to tell the
 * person on the screen that it is filming.
 */
object CameraAccess {
    @Volatile var context: Context? = null

    /** Asks the person for the permission to film. */
    @Volatile var requestPermission: (() -> Unit)? = null

    /** Told whether the camera is being sent to the computer. */
    @Volatile var onActive: ((Boolean) -> Unit)? = null

    fun hasPermission(): Boolean =
        context?.checkCallingOrSelfPermission(Manifest.permission.CAMERA) ==
            PackageManager.PERMISSION_GRANTED
}
