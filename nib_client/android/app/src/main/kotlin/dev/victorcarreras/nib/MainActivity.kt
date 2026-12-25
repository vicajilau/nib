package dev.victorcarreras.nib

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.hardware.usb.UsbAccessory
import android.hardware.usb.UsbManager
import android.media.MediaCodec
import android.media.MediaFormat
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
import java.io.DataInputStream
import java.io.EOFException
import java.io.FileInputStream
import java.io.FileOutputStream
import java.net.Socket
import java.net.SocketTimeoutException
import kotlin.concurrent.thread

/**
 * Native Android host for the Nib video pipeline: connects to the host daemon's
 * TCP video socket, feeds raw H.264 frames into a hardware [MediaCodec] decoder, and renders
 * the decoded output onto a Flutter texture surface exposed via a method channel.
 */
class MainActivity : FlutterActivity() {
    private val CHANNEL = "dev.victorcarreras.nib/decoder"
    private val WIFI_CHANNEL = "dev.victorcarreras.nib/wifi"
    private val APP_CHANNEL = "dev.victorcarreras.nib/app"

    private var textureEntry: TextureRegistry.SurfaceTextureEntry? = null
    private var surface: Surface? = null
    private var mediaCodec: MediaCodec? = null
    private var renderThread: Thread? = null
    @Volatile private var isRunning = false
    /** Whether the screen can be seen. The computer sends no video while it cannot. */
    @Volatile private var inView = true
    private var socket: Socket? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var channel: MethodChannel? = null
    private var wifiChannel: MethodChannel? = null
    private var appChannel: MethodChannel? = null
    private var usbBridge: LinkBridge? = null
    private var wifiServer: WifiServer? = null
    /** Answers the pairing question the user is looking at, if there is one. */
    @Volatile private var pairingDecision: ((Boolean) -> Unit)? = null

    /** A second display must not time out, whether it is streaming or waiting for the host. */
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        MicAccess.context = applicationContext
        ClipboardAccess.context = applicationContext
        MicAccess.requestPermission = {
            if (Build.VERSION.SDK_INT >= 23) {
                runOnUiThread { requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), REQUEST_RECORD_AUDIO) }
            }
        }
        MicAccess.onActive = { active ->
            mainHandler.post { channel?.invokeMethod("onMicChanged", mapOf("active" to active)) }
        }
        openAccessory(intent)
        startWifi()
    }

    override fun onStart() {
        super.onStart()
        inView = true
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) ClipboardAccess.onFocus?.invoke()
    }

    override fun onStop() {
        inView = false
        super.onStop()
    }

    override fun onResume() {
        super.onResume()
        wifiServer?.setAdvertising(true)
    }

    override fun onPause() {
        // Off the network when the app isn't in front, and no pairing left open behind it.
        wifiServer?.closePairingWindow()
        wifiServer?.setAdvertising(false)
        super.onPause()
    }

    /** TLS 1.3 needs Android 10; older devices can still use the cable. */
    private fun startWifi() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
        wifiServer = WifiServer(this, { DeviceDescription.hello(this) }, object : WifiServer.Listener {
            override fun onPairingCode(code: String, decide: (Boolean) -> Unit) {
                pairingDecision = decide
                mainHandler.post { wifiChannel?.invokeMethod("onPairingCode", mapOf("code" to code)) }
            }

            override fun onPairingEnded(success: Boolean) {
                pairingDecision = null
                mainHandler.post { wifiChannel?.invokeMethod("onPairingEnded", mapOf("success" to success)) }
            }

            override fun onPairedChanged() {
                mainHandler.post { wifiChannel?.invokeMethod("onPairedChanged", null) }
            }

            override fun onLinkChanged(connected: Boolean) {
                mainHandler.post { wifiChannel?.invokeMethod("onLinkChanged", mapOf("connected" to connected)) }
            }
        }).also { runCatching { it.start() }.onFailure { e -> Log.w(TAG, "Wi-Fi is unavailable: ${e.message}") } }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openAccessory(intent)
    }

    override fun onDestroy() {
        ClipboardAccess.context = null
        MicAccess.requestPermission = null
        MicAccess.onActive = null
        wifiServer?.stop()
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

    /** Registers the `dev.victorcarreras.nib/decoder` method channel handling `startDecoding`/`stopDecoding` calls from Dart. */
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)

        channel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, CHANNEL)
        channel?.setMethodCallHandler { call, result ->
            when (call.method) {
                "startDecoding" -> {
                    val displayMetrics = resources.displayMetrics
                    val port = call.argument<Int>("port") ?: 6000
                    // A 0 (not just a missing/null) width or height would configure MediaCodec
                    // with a degenerate 0x0 format, which fails on every frame. Treat it the
                    // same as "not provided" and fall back to the display's own resolution.
                    val width = call.argument<Int>("width")?.takeIf { it > 0 } ?: displayMetrics.widthPixels
                    val height = call.argument<Int>("height")?.takeIf { it > 0 } ?: displayMetrics.heightPixels
                    stopDecodingInternal()

                    val entry = flutterEngine.renderer.createSurfaceTexture()
                    textureEntry = entry
                    val surfaceTexture = entry.surfaceTexture()
                    surfaceTexture.setDefaultBufferSize(width, height)

                    val s = Surface(surfaceTexture)
                    surface = s

                    startDecoderLoop(s, port, width, height)
                    result.success(entry.id())
                }
                "stopDecoding" -> {
                    stopDecodingInternal()
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }

        wifiChannel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, WIFI_CHANNEL)
        wifiChannel?.setMethodCallHandler { call, result ->
            when (call.method) {
                "available" -> result.success(wifiServer != null)
                "startPairing" -> {
                    wifiServer?.openPairingWindow()
                    result.success(null)
                }
                "cancelPairing" -> {
                    wifiServer?.closePairingWindow()
                    result.success(null)
                }
                "confirmPairing" -> {
                    pairingDecision?.invoke(call.argument<Boolean>("accepted") == true)
                    pairingDecision = null
                    result.success(null)
                }
                "paired" -> result.success(
                    wifiServer?.pairedComputers()?.map {
                        mapOf("fingerprint" to it.fingerprint, "name" to it.name)
                    } ?: emptyList<Map<String, String?>>(),
                )
                "forget" -> {
                    call.argument<String>("fingerprint")?.let { wifiServer?.forget(it) }
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }

        appChannel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, APP_CHANNEL)
        appChannel?.setMethodCallHandler { call, result ->
            when (call.method) {
                // What the update notice needs to know: the version, and who installed the app.
                "info" -> result.success(
                    mapOf("version" to appVersion(), "installer" to installerPackage()),
                )
                "openUrl" -> {
                    val url = call.argument<String>("url")
                    // Only this project's own addresses, whatever Dart asks for.
                    if (url == null || !url.startsWith(PROJECT_URL)) {
                        result.error("bad_url", "Not an address of the project", null)
                    } else {
                        try {
                            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                            result.success(null)
                        } catch (e: ActivityNotFoundException) {
                            result.error("no_browser", "No app can open the address", null)
                        }
                    }
                }
                else -> result.notImplemented()
            }
        }
    }

    private fun appVersion(): String? =
        packageManager.getPackageInfo(packageName, 0).versionName

    /** The package that installed the app, or null when it came from a file or the browser. */
    private fun installerPackage(): String? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            packageManager.getInstallSourceInfo(packageName).installingPackageName
        } else {
            @Suppress("DEPRECATION")
            packageManager.getInstallerPackageName(packageName)
        }

    /**
     * Runs on a background thread for the lifetime of the decoding session: repeatedly connects
     * to the host's local video TCP port, reads length-prefixed H.264 frames, lazily creates the
     * [MediaCodec] decoder on first frame, and reconnects automatically on disconnect/timeout.
     */
    private fun startDecoderLoop(surface: Surface, port: Int, width: Int, height: Int) {
        isRunning = true

        thread(name = "FlutterNibDecoderThread") {
            var hasLoggedWaiting = false
            while (isRunning) {
                var currentSocket: Socket? = null
                while (isRunning && currentSocket == null) {
                    try {
                        val s = Socket("127.0.0.1", port)
                        s.tcpNoDelay = true
                        s.soTimeout = 2000 // 2-second timeout to detect cable unplugging immediately
                        currentSocket = s
                        socket = s
                    } catch (_: Exception) {
                        if (!hasLoggedWaiting) {
                            Log.d(TAG, "Waiting for Nib host on 127.0.0.1:$port...")
                            hasLoggedWaiting = true
                        }
                        Thread.sleep(1000)
                    }
                }

                if (!isRunning || currentSocket == null) break

                if (!surface.isValid) {
                    Log.w(TAG, "Surface is not valid, aborting MediaCodec configure")
                    break
                }

                var receivedFirstFrame = false
                try {
                    val dataInputStream = DataInputStream(currentSocket.getInputStream())

                    while (isRunning && currentSocket.isConnected && !currentSocket.isClosed) {
                        // The computer stops sending while the screen is out of view, so a quiet
                        // link then is not a lost one; keep waiting rather than reporting it.
                        val frameLen = try {
                            dataInputStream.readInt()
                        } catch (e: SocketTimeoutException) {
                            if (!inView) continue
                            throw e
                        }
                        if (frameLen <= 0 || frameLen > 10 * 1024 * 1024) {
                            Log.e(TAG, "Invalid frame length: $frameLen")
                            break
                        }

                        val frameData = ByteArray(frameLen)
                        dataInputStream.readFully(frameData)

                        if (!receivedFirstFrame) {
                            receivedFirstFrame = true
                            hasLoggedWaiting = false
                            mainHandler.post { channel?.invokeMethod("onConnected", null) }
                            Log.i(TAG, "SUCCESS! First video frame received from Nib host (${width}x${height})")
                        }

                        if (mediaCodec == null) {
                            val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
                                setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, width * height * 3)
                                setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                                setInteger(MediaFormat.KEY_PRIORITY, 0)
                            }
                            mediaCodec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC).apply {
                                configure(format, surface, null, 0)
                                start()
                            }
                            renderThread = startRenderThread(mediaCodec!!)
                        }

                        feedCodec(frameData, frameLen)
                    }
                } catch (_: SocketTimeoutException) {
                    Log.d(TAG, "Socket read timeout (cable unplugged or host stopped)")
                } catch (_: EOFException) {
                    if (receivedFirstFrame) {
                        Log.i(TAG, "Host video stream closed (EOF)")
                    } else if (!hasLoggedWaiting) {
                        Log.d(TAG, "Waiting for Nib host video stream...")
                        hasLoggedWaiting = true
                    }
                } catch (e: Exception) {
                    Log.e(TAG, "Error in stream read: ${e.message ?: e.javaClass.simpleName}")
                }

                try { currentSocket.close() } catch (_: Exception) {}
                socket = null
                releaseCodec()
                mainHandler.post { channel?.invokeMethod("onDisconnected", null) }
                Thread.sleep(1000)
            }
        }
    }

    /** Queues a single received H.264 frame into the decoder's input buffer. */
    private fun feedCodec(data: ByteArray, length: Int) {
        val codec = mediaCodec ?: return
        try {
            val inputIndex = codec.dequeueInputBuffer(10_000L)
            if (inputIndex >= 0) {
                val inputBuffer = codec.getInputBuffer(inputIndex) ?: return
                inputBuffer.clear()
                inputBuffer.put(data, 0, length)
                codec.queueInputBuffer(inputIndex, 0, length, System.nanoTime() / 1000, 0)
            }
        } catch (e: Exception) {
            Log.w(TAG, "Buffer processing exception: ${e.message}")
        }
    }

    /**
     * Renders each frame as soon as [codec] has decoded it. Draining from the input side would
     * hold a decoded frame back until the next one arrived from the host.
     */
    private fun startRenderThread(codec: MediaCodec): Thread = thread(name = "FlutterNibRenderThread") {
        val bufferInfo = MediaCodec.BufferInfo()
        try {
            while (!Thread.currentThread().isInterrupted) {
                val outputIndex = codec.dequeueOutputBuffer(bufferInfo, 10_000L)
                if (outputIndex >= 0) codec.releaseOutputBuffer(outputIndex, true)
            }
        } catch (e: IllegalStateException) {
            Log.w(TAG, "Decoder output stopped: ${e.message}")
        }
    }

    /** Stops the render thread before the codec, so it never touches a released decoder. */
    @Synchronized
    private fun releaseCodec() {
        renderThread?.let {
            it.interrupt()
            it.join()
        }
        renderThread = null
        try {
            mediaCodec?.stop()
            mediaCodec?.release()
        } catch (_: Exception) {}
        mediaCodec = null
    }

    /** Stops the decoder loop and releases the socket, [MediaCodec], surface, and texture entry. */
    private fun stopDecodingInternal() {
        isRunning = false
        try {
            socket?.close()
        } catch (_: Exception) {}
        socket = null
        releaseCodec()
        surface?.release()
        surface = null
        textureEntry?.release()
        textureEntry = null
    }

    companion object {
        private const val PROJECT_URL = "https://github.com/vicajilau/nib/"
        private const val TAG = "FlutterNibDecoder"
        private const val REQUEST_RECORD_AUDIO = 7
    }
}
