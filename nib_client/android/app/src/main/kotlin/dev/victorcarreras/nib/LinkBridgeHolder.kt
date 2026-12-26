package dev.victorcarreras.nib

/** Lets the server close its link when it stops. */
object LinkBridgeHolder {
    @Volatile var wifi: LinkBridge? = null

    fun closeWifi() {
        wifi?.close()
        wifi = null
    }
}
