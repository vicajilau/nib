package dev.victorcarreras.nib

import android.app.Activity
import android.os.Build
import android.util.DisplayMetrics

/** What the app tells the computer about this device. */
object DeviceDescription {
    /** The name people know the device by, e.g. "Redmi Pad 2 Pro" rather than its model code. */
    fun name(): String {
        val marketName = runCatching {
            Class.forName("android.os.SystemProperties")
                .getMethod("get", String::class.java)
                .invoke(null, "ro.product.marketname") as String
        }.getOrDefault("")
        return marketName.ifBlank { Build.MODEL }
    }

    /**
     * The start of the Wi-Fi fingerprint, as announced on the network. It lets the computer see
     * that a cable and a Wi-Fi entry are one device; it is not what makes a device trusted.
     */
    fun id(): String = WifiIdentity.hex(WifiIdentity.fingerprint()).take(16)

    /** The hello frame: `key=value` lines read by the host's `parse_hello`. */
    fun hello(activity: Activity): String {
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION") activity.windowManager.defaultDisplay.getRealMetrics(metrics)
        val tablet = activity.resources.configuration.smallestScreenWidthDp >= 600
        return "name=${name()}\ntablet=${if (tablet) 1 else 0}\nwidth=${metrics.widthPixels}\nheight=${metrics.heightPixels}\nid=${id()}\n" +
            CameraCapabilities.hello(activity)
    }
}
