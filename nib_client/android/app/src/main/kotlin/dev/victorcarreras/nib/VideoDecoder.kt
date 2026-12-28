package dev.victorcarreras.nib

import android.media.MediaCodec
import android.media.MediaFormat
import android.os.SystemClock
import android.util.Log
import android.view.Surface
import java.io.DataInputStream
import java.io.EOFException
import java.net.Socket
import java.net.SocketTimeoutException
import kotlin.concurrent.thread

/**
 * Connects to the host's local video port, feeds the raw H.264 frames it sends into a hardware
 * [MediaCodec] decoder and renders the output onto a [Surface]. It reconnects by itself when
 * the link drops, until [stop] is called.
 */
class VideoDecoder(
    private val onConnected: () -> Unit,
    private val onDisconnected: () -> Unit,
) {
    private var mediaCodec: MediaCodec? = null
    private var renderThread: Thread? = null
    private var socket: Socket? = null
    @Volatile private var isRunning = false

    /**
     * Which run is the current one. A run that was stopped may still be waiting on its socket
     * when the next one starts, and [isRunning] is true again by then: without this it would
     * carry on beside the new run, and the two would take the computer's one video client from
     * each other, a second at a time.
     */
    @Volatile private var run = 0

    /** Whether the screen can be seen. The computer sends no video while it cannot. */
    @Volatile var inView = true

    /**
     * Runs on a background thread until [stop]: repeatedly connects to the host's video port,
     * reads length-prefixed frames, creates the decoder on the first one, and starts over when
     * the link drops or times out.
     */
    fun start(surface: Surface, port: Int, width: Int, height: Int) {
        isRunning = true
        val mine = ++run

        thread(name = "FlutterNibDecoderThread") {
            var hasLoggedWaiting = false
            while (isRunning && run == mine) {
                val currentSocket = connect(port, mine) {
                    if (!hasLoggedWaiting) {
                        Log.d(TAG, "Waiting for Nib host on 127.0.0.1:$port...")
                        hasLoggedWaiting = true
                    }
                } ?: break

                if (run != mine) {
                    try { currentSocket.close() } catch (_: Exception) {}
                    break
                }
                if (!surface.isValid) {
                    Log.w(TAG, "Surface is not valid, aborting MediaCodec configure")
                    break
                }

                var receivedFirstFrame = false
                try {
                    readFrames(currentSocket, mine, surface, width, height) {
                        receivedFirstFrame = true
                        hasLoggedWaiting = false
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
                if (run != mine) break
                socket = null
                releaseCodec()
                onDisconnected()
                Thread.sleep(1000)
            }
        }
    }

    /** Stops the loop and releases the socket and the decoder. */
    fun stop() {
        isRunning = false
        run++
        try {
            socket?.close()
        } catch (_: Exception) {}
        socket = null
        releaseCodec()
    }

    /** Tries the host's port until it answers, or null once stopped. [onWaiting] runs per miss. */
    private fun connect(port: Int, mine: Int, onWaiting: () -> Unit): Socket? {
        while (isRunning && run == mine) {
            try {
                val s = Socket("127.0.0.1", port)
                s.tcpNoDelay = true
                s.soTimeout = 2000 // 2-second timeout to detect cable unplugging immediately
                if (run != mine) {
                    s.close()
                    return null
                }
                socket = s
                return s
            } catch (_: Exception) {
                onWaiting()
                Thread.sleep(1000)
            }
        }
        return null
    }

    /** Reads frames from [link] into the decoder until the link or the loop ends. */
    private fun readFrames(link: Socket, mine: Int, surface: Surface, width: Int, height: Int, onFirstFrame: () -> Unit) {
        val input = DataInputStream(link.getInputStream())
        var receivedFirstFrame = false

        while (isRunning && run == mine && link.isConnected && !link.isClosed) {
            // The computer stops sending while the screen is out of view, so a quiet
            // link then is not a lost one; keep waiting rather than reporting it.
            val frameLen = try {
                input.readInt()
            } catch (e: SocketTimeoutException) {
                if (!inView) continue
                throw e
            }
            if (frameLen <= 0 || frameLen > MAX_FRAME) {
                Log.e(TAG, "Invalid frame length: $frameLen")
                return
            }

            val frameData = ByteArray(frameLen)
            input.readFully(frameData)

            if (!receivedFirstFrame) {
                receivedFirstFrame = true
                onFirstFrame()
                onConnected()
                Log.i(TAG, "SUCCESS! First video frame received from Nib host (${width}x${height})")
            }

            if (mediaCodec == null) openCodec(surface, width, height)
            feedCodec(frameData, frameLen)
            stats.received(SystemClock.elapsedRealtime())
            report()
        }
    }

    private fun openCodec(surface: Surface, width: Int, height: Int) {
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
            setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, width * height * 3)
            setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            setInteger(MediaFormat.KEY_PRIORITY, 0)
        }
        val codec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC).apply {
            configure(format, surface, null, 0)
            start()
        }
        mediaCodec = codec
        renderThread = startRenderThread(codec)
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
                if (outputIndex >= 0) {
                    codec.releaseOutputBuffer(outputIndex, true)
                    stats.shown(SystemClock.elapsedRealtime())
                }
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

    private val stats = StreamStats(SystemClock.elapsedRealtime())

    /** Says how the video is doing, every few seconds: `adb logcat -s FlutterNibDecoder`. */
    private fun report() {
        val r = stats.report(SystemClock.elapsedRealtime()) ?: return
        Log.i(
            TAG,
            "Video: %.1f fps received, %.1f fps shown, longest gap %d ms received, %d ms shown".format(
                r.receivedPerSecond, r.shownPerSecond, r.longestReceiveGapMillis, r.longestShowGapMillis,
            ),
        )
    }

    private companion object {
        const val TAG = "FlutterNibDecoder"
        const val MAX_FRAME = 10 * 1024 * 1024
    }
}
