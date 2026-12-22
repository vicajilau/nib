package dev.victorcarreras.nib

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Build
import android.util.Log
import java.io.IOException
import java.io.InputStream
import java.net.InetSocketAddress
import java.net.Socket
import kotlin.concurrent.thread

/**
 * Plays the computer's sound on this device, when the computer offers it.
 *
 * The sound arrives on the app's own loopback port, which the link carries from the computer:
 * raw 16-bit stereo samples at 48 kHz, matching the host's `audio.rs`. The computer only has
 * something to serve while the person has made this device a speaker, so a refused or closed
 * connection is normal and is tried again a little later.
 */
class SpeakerPlayer(private val port: Int = PORT) {
    @Volatile private var running = false
    @Volatile private var socket: Socket? = null
    private var worker: Thread? = null

    fun start() {
        if (running) return
        running = true
        worker = thread(name = "NibSpeaker") { loop() }
    }

    fun stop() {
        running = false
        runCatching { socket?.close() }
        worker?.interrupt()
    }

    private fun loop() {
        while (running) {
            try {
                playOnce()
            } catch (e: IOException) {
                Log.i(TAG, "Speaker connection ended: ${e.message}")
            } catch (e: RuntimeException) {
                // The device refused the audio format or output; nothing to do but try again.
                Log.w(TAG, "Speaker can't play: ${e.message}")
            }
            if (!running) break
            try {
                Thread.sleep(RETRY_MS)
            } catch (_: InterruptedException) {
                break
            }
        }
    }

    private fun playOnce() {
        val connection = Socket()
        socket = connection
        var track: AudioTrack? = null
        try {
            connection.connect(InetSocketAddress("127.0.0.1", port), CONNECT_TIMEOUT_MS)
            connection.tcpNoDelay = true
            val input = connection.getInputStream()
            val buffer = ByteArray(READ_BYTES)
            var carried = 0
            while (running) {
                val n = input.read(buffer, carried, buffer.size - carried)
                if (n < 0) break
                // The output takes whole frames; what is left of a split one waits for the rest.
                val whole = wholeFrames(carried + n)
                if (track == null) track = newTrack().also { it.play() }
                track.write(buffer, 0, whole)
                carried = carried + n - whole
                System.arraycopy(buffer, whole, buffer, 0, carried)
                skipBacklog(input)
            }
        } finally {
            runCatching { track?.stop() }
            runCatching { track?.release() }
            runCatching { connection.close() }
            socket = null
        }
    }

    /**
     * Throws away sound that has piled up behind a slow moment, so the device catches up with
     * the computer instead of lagging further and further behind.
     */
    private fun skipBacklog(input: InputStream) {
        var left = backlogToSkip(input.available())
        while (left > 0 && running) {
            // `skip` may do less than asked; stopping short would leave a frame cut in two.
            val skipped = input.skip(left.toLong()).toInt()
            if (skipped <= 0) break
            left -= skipped
        }
    }

    private fun newTrack(): AudioTrack {
        val minimum = AudioTrack.getMinBufferSize(RATE, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
        val builder = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build()
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setSampleRate(RATE)
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                    .build()
            )
            .setBufferSizeInBytes(maxOf(minimum, TRACK_BYTES))
            .setTransferMode(AudioTrack.MODE_STREAM)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            builder.setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
        }
        return builder.build()
    }

    companion object {
        const val PORT = 6002
        private const val TAG = "NibSpeaker"
        private const val RETRY_MS = 3000L
        private const val CONNECT_TIMEOUT_MS = 2000

        const val RATE = 48_000
        const val FRAME_BYTES = 4
        private const val READ_BYTES = 16 * 1024

        /** The output's own buffer: 100 ms of sound. */
        private const val TRACK_BYTES = RATE * FRAME_BYTES / 10

        /** More than this waiting means the device has fallen behind; 200 ms of sound. */
        const val MAX_BACKLOG_BYTES = RATE * FRAME_BYTES / 5

        /** What is kept when catching up; 40 ms of sound. */
        const val KEEP_BYTES = RATE * FRAME_BYTES / 25

        /** How many of [bytes] make whole frames. */
        fun wholeFrames(bytes: Int): Int = bytes - bytes % FRAME_BYTES

        /** How much of [waiting] to throw away, always a whole number of frames. */
        fun backlogToSkip(waiting: Int): Int =
            if (waiting > MAX_BACKLOG_BYTES) wholeFrames(waiting - KEEP_BYTES) else 0
    }
}
