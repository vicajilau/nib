package dev.victorcarreras.nib

import android.Manifest
import android.content.Intent
import android.hardware.usb.UsbAccessory
import android.hardware.usb.UsbManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.Surface
import android.view.WindowManager
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import io.flutter.view.TextureRegistry
import java.io.FileInputStream
import java.io.FileOutputStream

/**
 * The Android side of Nib. It owns the screen's lifecycle and the cable link, and hands the rest
 * to [VideoDecoder] (the picture), [WifiBridge] (pairing and the Wi-Fi link) and [AppBridge]
 * (the app's own details), each reached from Dart over its own method channel.
 */
class MainActivity : FlutterActivity() {
    private var textureEntry: TextureRegistry.SurfaceTextureEntry? = null
    private var surface: Surface? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var channel: MethodChannel? = null
    private var usbBridge: LinkBridge? = null
    private var wifi: WifiBridge? = null
    private val decoder = VideoDecoder(
        onConnected = { mainHandler.post { channel?.invokeMethod("onConnected", null) } },
        onDisconnected = { mainHandler.post { channel?.invokeMethod("onDisconnected", null) } },
    )

    /** A second display must not time out, whether it is streaming or waiting for the host. */
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        MicAccess.context = applicationContext
        ClipboardAccess.context = applicationContext
        CameraAccess.context = applicationContext
        MicAccess.requestPermission = {
            if (Build.VERSION.SDK_INT >= 23) {
                runOnUiThread { requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), REQUEST_RECORD_AUDIO) }
            }
        }
        MicAccess.onActive = { active ->
            mainHandler.post { channel?.invokeMethod("onMicChanged", mapOf("active" to active)) }
        }
        CameraAccess.requestPermission = {
            if (Build.VERSION.SDK_INT >= 23) {
                // The notification that says the camera is in use needs its own permission from
                // Android 13. Filming does not depend on it, so it is asked for alongside.
                val wanted = if (Build.VERSION.SDK_INT >= 33) {
                    arrayOf(Manifest.permission.CAMERA, Manifest.permission.POST_NOTIFICATIONS)
                } else {
                    arrayOf(Manifest.permission.CAMERA)
                }
                runOnUiThread { requestPermissions(wanted, REQUEST_CAMERA) }
            }
        }
        CameraAccess.onActive = { active ->
            mainHandler.post { channel?.invokeMethod("onCameraChanged", mapOf("active" to active)) }
        }
        openAccessory(intent)
    }

    override fun onStart() {
        super.onStart()
        decoder.inView = true
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) ClipboardAccess.onFocus?.invoke()
    }

    override fun onStop() {
        decoder.inView = false
        super.onStop()
    }

    override fun onResume() {
        super.onResume()
        wifi?.setVisible(true)
    }

    override fun onPause() {
        wifi?.setVisible(false)
        super.onPause()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openAccessory(intent)
    }

    override fun onDestroy() {
        ClipboardAccess.context = null
        MicAccess.requestPermission = null
        MicAccess.onActive = null
        CameraAccess.context = null
        CameraAccess.requestPermission = null
        CameraAccess.onActive = null
        wifi?.stop()
        usbBridge?.close()
        super.onDestroy()
    }

    /**
     * When the computer connected as a USB accessory, serves the video
     * and input ports over that link.
     */
    private fun openAccessory(intent: Intent?) {
        if (intent?.action != UsbManager.ACTION_USB_ACCESSORY_ATTACHED) return
        val accessory: UsbAccessory? = if (Build.VERSION.SDK_INT >= 33) {
            intent.getParcelableExtra(UsbManager.EXTRA_ACCESSORY, UsbAccessory::class.java)
        } else {
            @Suppress("DEPRECATION") intent.getParcelableExtra(UsbManager.EXTRA_ACCESSORY)
        }
        val descriptor = accessory?.let {
            (getSystemService(USB_SERVICE) as UsbManager).openAccessory(it)
        }
        if (descriptor == null) {
            Log.w(TAG, "The USB accessory couldn't be opened")
            return
        }
        usbBridge?.close()
        usbBridge = LinkBridge(
            input = FileInputStream(descriptor.fileDescriptor),
            output = FileOutputStream(descriptor.fileDescriptor),
            hello = DeviceDescription.hello(this),
            closeLink = { runCatching { descriptor.close() } },
            onClosed = { usbBridge = null },
        ).also { it.start() }
    }

    /** Registers the method channels Dart talks to: the decoder's here, the others in their bridges. */
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val messenger = flutterEngine.dartExecutor.binaryMessenger

        channel = MethodChannel(messenger, CHANNEL).also { channel ->
            channel.setMethodCallHandler { call, result ->
                when (call.method) {
                    "startDecoding" -> {
                        startDecoding(flutterEngine, call.argument("port"), call.argument("width"), call.argument("height"))
                        result.success(textureEntry?.id())
                    }
                    "stopDecoding" -> {
                        stopDecoding()
                        result.success(null)
                    }
                    else -> result.notImplemented()
                }
            }
        }
        wifi?.stop()
        wifi = WifiBridge(this, messenger)
        AppBridge(this, messenger)
    }

    /** Starts showing the host's picture on a new texture, replacing any earlier one. */
    private fun startDecoding(flutterEngine: FlutterEngine, port: Int?, width: Int?, height: Int?) {
        val displayMetrics = resources.displayMetrics
        // A 0 (not just a missing/null) width or height would configure MediaCodec
        // with a degenerate 0x0 format, which fails on every frame. Treat it the
        // same as "not provided" and fall back to the display's own resolution.
        val w = width?.takeIf { it > 0 } ?: displayMetrics.widthPixels
        val h = height?.takeIf { it > 0 } ?: displayMetrics.heightPixels
        stopDecoding()

        val entry = flutterEngine.renderer.createSurfaceTexture()
        textureEntry = entry
        val surfaceTexture = entry.surfaceTexture()
        surfaceTexture.setDefaultBufferSize(w, h)

        val s = Surface(surfaceTexture)
        surface = s
        decoder.start(s, port ?: 6000, w, h)
    }

    /** Stops the decoder and releases the surface and texture entry. */
    private fun stopDecoding() {
        decoder.stop()
        surface?.release()
        surface = null
        textureEntry?.release()
        textureEntry = null
    }

    companion object {
        private const val CHANNEL = "dev.victorcarreras.nib/decoder"
        private const val TAG = "FlutterNibDecoder"
        private const val REQUEST_RECORD_AUDIO = 7
        private const val REQUEST_CAMERA = 8
    }
}
