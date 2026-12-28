package dev.victorcarreras.nib

import android.content.Context
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.util.Log
import android.util.Range
import android.view.OrientationEventListener
import android.view.Surface
import java.io.IOException
import java.io.InputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * Sends what this device's camera sees to the computer, when the person has made it a webcam
 * there.
 *
 * It connects to the app's own loopback port, which the link carries to the computer. The
 * computer answers with what it wants (which camera, what size, how much) when the camera is on,
 * and closes the connection when it is not, which is the usual case: nothing is filmed until it
 * says so, and filming stops when it closes the connection. What is sent is H.264, matching the
 * host's `camera` module (see [CameraProtocol]).
 */
class CameraSender(private val port: Int = CameraProtocol.PORT) {
    @Volatile private var running = false
    @Volatile private var socket: Socket? = null
    @Volatile private var session: CameraSession? = null
    private var worker: Thread? = null

    /** The permission is asked for once per link; asking again would only nag. */
    private var asked = false

    fun start() {
        if (running) return
        running = true
        worker = thread(name = "NibCamera") { loop() }
    }

    fun stop() {
        running = false
        session?.stop()
        runCatching { socket?.close() }
        worker?.interrupt()
        // This sender goes with its link, and a new link makes another. The service, if there is
        // one, stays a while for it.
        CameraAccess.context?.let { CameraService.waiting(it) }
    }

    private fun loop() {
        while (running) {
            try {
                sendOnce()
            } catch (e: IOException) {
                Log.i(TAG, "Camera connection ended: ${e.message}")
            } catch (e: RuntimeException) {
                // The device refused the camera; nothing to do but try again.
                Log.w(TAG, "Camera can't film: ${e.message}")
            }
            if (!running) break
            try {
                Thread.sleep(RETRY_MS)
            } catch (_: InterruptedException) {
                break
            }
        }
    }

    private fun sendOnce() {
        val connection = Socket()
        socket = connection
        try {
            connection.connect(InetSocketAddress("127.0.0.1", port), CONNECT_TIMEOUT_MS)
            connection.tcpNoDelay = true
            val input = connection.getInputStream()
            // Closed without a word means the computer isn't asking for the camera.
            connection.soTimeout = ANSWER_TIMEOUT_MS
            val first = CameraProtocol.readMessage(input) ?: return
            connection.soTimeout = 0
            if (first.kind != CameraProtocol.TO_CONFIG) return
            val config = CameraProtocol.parseConfig(first.payload) ?: return
            val context = CameraAccess.context ?: return
            if (!CameraAccess.hasPermission()) {
                if (!asked) {
                    asked = true
                    CameraAccess.requestPermission?.invoke()
                }
                return
            }
            val filming = CameraSession(context, config, connection, input)
            session = filming
            filming.run()
        } finally {
            session = null
            runCatching { connection.close() }
            socket = null
        }
    }

    companion object {
        private const val TAG = "NibCamera"
        private const val RETRY_MS = 3000L
        private const val CONNECT_TIMEOUT_MS = 2000
        private const val ANSWER_TIMEOUT_MS = 5000
    }
}

/**
 * One connection's worth of filming: the camera, the encoder that codes what it sees, and the
 * threads that move the result to the computer and listen to what the computer says. It ends when
 * the computer hangs up or anything goes wrong, and gives everything back.
 */
private class CameraSession(
    private val context: Context,
    private val config: CameraProtocol.Config,
    private val connection: Socket,
    private val input: InputStream,
) {
    private val output = connection.getOutputStream()
    private val writeLock = Any()
    @Volatile private var stopped = false

    private val cameraThread = HandlerThread("NibCameraDevice").apply { start() }
    private val handler = Handler(cameraThread.looper)
    private var device: CameraDevice? = null
    private var captureSession: CameraCaptureSession? = null
    private var codec: MediaCodec? = null
    private var inputSurface: Surface? = null
    private var orientation: OrientationEventListener? = null
    private var drain: Thread? = null

    private var sensorOrientation = 0
    @Volatile private var deviceTurn = 0
    @Volatile private var lastRotation = -1

    /** Whether the person has been told the camera is filming. */
    private var active = false

    fun stop() {
        stopped = true
        runCatching { connection.close() }
    }

    @Suppress("MissingPermission") // Checked before, in CameraSender.
    fun run() {
        try {
            val manager = context.getSystemService(CameraManager::class.java)
            val id = CameraCapabilities.find(manager, config.front)
            if (id == null) {
                Log.w(TAG, "The device has no ${if (config.front) "front" else "back"} camera")
                return
            }
            sensorOrientation = manager.getCameraCharacteristics(id)
                .get(CameraCharacteristics.SENSOR_ORIENTATION) ?: 0
            // The camera may only be used while this runs, which Android allows for an app that
            // has put itself on the screen's notification for it.
            if (!CameraService.start(context) || !CameraService.awaitReady(SERVICE_WAIT_MS)) {
                Log.w(TAG, "The camera can't be used now: its service did not start")
                return
            }
            val encoder = newEncoder()
            codec = encoder
            val surface = encoder.createInputSurface()
            inputSurface = surface
            encoder.start()
            openCamera(manager, id, surface)
            if (stopped) return

            send(CameraProtocol.started(CameraProtocol.Mode(config.width, config.height, config.fps)))
            sendRotation(force = true)
            watchOrientation()
            drain = thread(name = "NibCameraDrain") { drainEncoder(encoder) }
            CameraAccess.onActive?.invoke(true)
            active = true
            Log.i(TAG, "Filming ${config.width}x${config.height}@${config.fps} from camera $id")
            listenToComputer(encoder)
        } finally {
            teardown()
        }
    }

    private fun newEncoder(): MediaCodec {
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, config.width, config.height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, config.kbps * 1000)
            setInteger(MediaFormat.KEY_FRAME_RATE, config.fps)
            // A key frame every second, so a picture that could not be rebuilt is back at once.
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
            if (Build.VERSION.SDK_INT >= 23) setInteger(MediaFormat.KEY_PRIORITY, 0)
            if (Build.VERSION.SDK_INT >= 29) setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
        }
        val encoder = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        encoder.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        return encoder
    }

    @Suppress("MissingPermission", "DEPRECATION")
    private fun openCamera(manager: CameraManager, id: String, target: Surface) {
        val opened = CountDownLatch(1)
        manager.openCamera(
            id,
            object : CameraDevice.StateCallback() {
                override fun onOpened(camera: CameraDevice) {
                    device = camera
                    opened.countDown()
                }

                override fun onDisconnected(camera: CameraDevice) {
                    camera.close()
                    stop()
                    opened.countDown()
                }

                override fun onError(camera: CameraDevice, error: Int) {
                    Log.w(TAG, "The camera failed: error $error")
                    camera.close()
                    stop()
                    opened.countDown()
                }
            },
            handler,
        )
        if (!opened.await(OPEN_WAIT_MS, TimeUnit.MILLISECONDS)) throw IOException("the camera did not open")
        val camera = device ?: throw IOException("the camera did not open")

        val configured = CountDownLatch(1)
        camera.createCaptureSession(
            listOf(target),
            object : CameraCaptureSession.StateCallback() {
                override fun onConfigured(session: CameraCaptureSession) {
                    captureSession = session
                    configured.countDown()
                }

                override fun onConfigureFailed(session: CameraCaptureSession) {
                    configured.countDown()
                }
            },
            handler,
        )
        if (!configured.await(OPEN_WAIT_MS, TimeUnit.MILLISECONDS)) throw IOException("the camera did not start")
        val session = captureSession ?: throw IOException("the camera did not start")

        val request = camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD).apply {
            addTarget(target)
            fpsRange(manager, id)?.let { set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, it) }
        }
        session.setRepeatingRequest(request.build(), null, handler)
    }

    /** The narrowest frame rate range that holds the rate asked for, if the camera has one. */
    private fun fpsRange(manager: CameraManager, id: String): Range<Int>? =
        manager.getCameraCharacteristics(id)
            .get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)
            ?.filter { it.lower <= config.fps && it.upper >= config.fps }
            ?.minByOrNull { it.upper - it.lower }

    /** Sends the coded frames as the encoder makes them, with the parameter sets on key frames. */
    private fun drainEncoder(encoder: MediaCodec) {
        val info = MediaCodec.BufferInfo()
        var parameterSets: ByteArray? = null
        try {
            while (!stopped) {
                val index = encoder.dequeueOutputBuffer(info, DRAIN_WAIT_US)
                if (index < 0) continue
                val buffer = encoder.getOutputBuffer(index)
                if (buffer != null && info.size > 0) {
                    buffer.position(info.offset)
                    buffer.limit(info.offset + info.size)
                    val data = ByteArray(info.size)
                    buffer.get(data)
                    if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                        parameterSets = data
                    } else {
                        val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                        val sets = parameterSets
                        val coded = if (key && sets != null) sets + data else data
                        send(CameraProtocol.frame(info.presentationTimeUs, key, coded))
                    }
                }
                encoder.releaseOutputBuffer(index, false)
            }
        } catch (_: IllegalStateException) {
            // The encoder was stopped under it: the session is over.
        }
    }

    /** Applies what the computer says until it hangs up: how much to send, and key frames. */
    private fun listenToComputer(encoder: MediaCodec) {
        while (!stopped) {
            val message = try {
                CameraProtocol.readMessage(input)
            } catch (_: IOException) {
                null
            } ?: break
            when (message.kind) {
                CameraProtocol.TO_BITRATE -> CameraProtocol.bitrateOf(message)?.let { kbps ->
                    Log.i(TAG, "Asked to send at $kbps kbit/s")
                    encoder.setParameters(Bundle().apply {
                        putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, kbps * 1000)
                    })
                }
                CameraProtocol.TO_KEY_FRAME -> encoder.setParameters(Bundle().apply {
                    putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0)
                })
            }
        }
    }

    /** Follows how the device is held, which is not the screen's orientation: that is locked. */
    private fun watchOrientation() {
        val listener = object : OrientationEventListener(context.applicationContext) {
            override fun onOrientationChanged(degrees: Int) {
                if (degrees == ORIENTATION_UNKNOWN) return
                val turn = CameraProtocol.quarterTurn(degrees)
                if (turn != deviceTurn) {
                    deviceTurn = turn
                    // This runs on the main thread, which may not touch the network.
                    handler.post { sendRotation(force = false) }
                }
            }
        }
        orientation = listener
        Handler(Looper.getMainLooper()).post { if (!stopped) listener.enable() }
    }

    private fun sendRotation(force: Boolean) {
        val rotation = CameraProtocol.uprightRotation(sensorOrientation, deviceTurn, config.front)
        if (!force && rotation == lastRotation) return
        lastRotation = rotation
        send(CameraProtocol.rotation(rotation))
    }

    /** Writes one message, one at a time; a link that fails ends the session. */
    private fun send(bytes: ByteArray) {
        try {
            synchronized(writeLock) {
                output.write(bytes)
                output.flush()
            }
        } catch (_: IOException) {
            stop()
        }
    }

    private fun teardown() {
        stopped = true
        val listener = orientation
        if (listener != null) Handler(Looper.getMainLooper()).post { listener.disable() }
        runCatching { captureSession?.stopRepeating() }
        runCatching { captureSession?.close() }
        runCatching { device?.close() }
        runCatching { codec?.stop() }
        drain?.let { runCatching { it.join(1000) } }
        runCatching { codec?.release() }
        runCatching { inputSurface?.release() }
        cameraThread.quitSafely()
        // A session that filmed is probably over because the link dropped: the service waits for a
        // new one, which Android would not let it start if the app were not on the screen.
        if (active) CameraService.waiting(context) else CameraService.stop(context)
        if (active) CameraAccess.onActive?.invoke(false)
    }

    private companion object {
        const val TAG = "NibCamera"
        const val SERVICE_WAIT_MS = 2000L
        const val OPEN_WAIT_MS = 5000L
        const val DRAIN_WAIT_US = 100_000L
    }
}
