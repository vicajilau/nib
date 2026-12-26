package dev.victorcarreras.nib

import android.content.Context

/** What the clipboard needs from the rest of the app. */
object ClipboardAccess {
    @Volatile var context: Context? = null

    /** Told when the app comes to the front, the only time Android lets it read the clipboard. */
    @Volatile var onFocus: (() -> Unit)? = null
}
