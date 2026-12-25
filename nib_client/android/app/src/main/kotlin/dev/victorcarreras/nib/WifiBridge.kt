package dev.victorcarreras.nib

import android.app.Activity
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/**
 * Connects the Wi-Fi server to Dart over the `dev.victorcarreras.nib/wifi` channel: Dart opens
 * and closes pairing and manages the paired computers, and hears when pairing and the link
 * change.
 */
class WifiBridge(context: Activity, messenger: BinaryMessenger) {
    private val mainHandler = Handler(Looper.getMainLooper())
    private val channel = MethodChannel(messenger, CHANNEL)

    /** Answers the pairing question the user is looking at, if there is one. */
    @Volatile private var pairingDecision: ((Boolean) -> Unit)? = null

    /** TLS 1.3 needs Android 10; on older devices there is no server and the cable is used. */
    private val server: WifiServer? =
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            null
        } else {
            WifiServer(context, { DeviceDescription.hello(context) }, listener()).also {
                runCatching { it.start() }.onFailure { e -> Log.w(TAG, "Wi-Fi is unavailable: ${e.message}") }
            }
        }

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "available" -> result.success(server != null)
                "startPairing" -> {
                    server?.openPairingWindow()
                    result.success(null)
                }
                "cancelPairing" -> {
                    server?.closePairingWindow()
                    result.success(null)
                }
                "confirmPairing" -> {
                    pairingDecision?.invoke(call.argument<Boolean>("accepted") == true)
                    pairingDecision = null
                    result.success(null)
                }
                "paired" -> result.success(
                    server?.pairedComputers()?.map {
                        mapOf("fingerprint" to it.fingerprint, "name" to it.name)
                    } ?: emptyList<Map<String, String?>>(),
                )
                "forget" -> {
                    call.argument<String>("fingerprint")?.let { server?.forget(it) }
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    /** Visible on the network only while the app is in front. */
    fun setVisible(visible: Boolean) {
        // Off the network when the app isn't in front, and no pairing left open behind it.
        if (!visible) server?.closePairingWindow()
        server?.setAdvertising(visible)
    }

    fun stop() {
        server?.stop()
    }

    private fun tell(method: String, arguments: Any?) {
        mainHandler.post { channel.invokeMethod(method, arguments) }
    }

    private fun listener() = object : WifiServer.Listener {
        override fun onPairingCode(code: String, decide: (Boolean) -> Unit) {
            pairingDecision = decide
            tell("onPairingCode", mapOf("code" to code))
        }

        override fun onPairingEnded(success: Boolean) {
            pairingDecision = null
            tell("onPairingEnded", mapOf("success" to success))
        }

        override fun onPairedChanged() = tell("onPairedChanged", null)

        override fun onLinkChanged(connected: Boolean) = tell("onLinkChanged", mapOf("connected" to connected))
    }

    private companion object {
        const val CHANNEL = "dev.victorcarreras.nib/wifi"
        const val TAG = "NibWifi"
    }
}
