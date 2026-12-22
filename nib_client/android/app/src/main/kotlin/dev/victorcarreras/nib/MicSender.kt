package dev.victorcarreras.nib

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.util.Log
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import kotlin.concurrent.thread

/**
 * What the microphone needs from the rest of the app: the permission to record, and a way to tell
 * the person on the screen that it is recording.
 */
object MicAccess {
    @Volatile var context: Context? = null

    /** Asks the person for the permission to record. */
    @Volatile var requestPermission: (() -> Unit)? = null

    /** Told whether the microphone is being sent to the computer. */
    @Volatile var onActive: ((Boolean) -> Unit)? = null

    fun hasPermission(): Boolean =
        context?.checkCallingOrSelfPermission(Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED
}

/**
 * Sends what this device's microphone hears to the computer, when the person has made it a
 * microphone there.
 *
 * It connects to the app's own loopback port, which the link carries to the computer. The
 * computer answers with a single byte when it is listening and closes the connection when it is
 * not, which is the usual case: nothing is recorded until it says so, and recording stops when it
 * closes the connection. What is sent is raw 16-bit mono samples at 48 kHz, matching the host's
 * `mic.rs`.
 */
class MicSender(private val port: Int = PORT) {
    @Volatile private var running = false
    @Volatile private var socket: Socket? = null
    private var worker: Thread? = null

    /** The permission is asked for once per link; asking again would only nag. */
    private var asked = false

    fun start() {
        if (running) return
        running = true
        worker = thread(name = "NibMic") { loop() }
    }

    fun stop() {
        running = false
        runCatching { socket?.close() }
        worker?.interrupt()
    }

    private fun loop() {
        while (running) {
            try {
                sendOnce()
            } catch (e: IOException) {
                Log.i(TAG, "Microphone connection ended: ${e.message}")
            } catch (e: RuntimeException) {
                // The device refused the recording; nothing to do but try again.
                Log.w(TAG, "Microphone can't record: ${e.message}")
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
        var record: AudioRecord? = null
        try {
            connection.connect(InetSocketAddress("127.0.0.1", port), CONNECT_TIMEOUT_MS)
            connection.tcpNoDelay = true
            // Closed without a word means the computer isn't listening.
            if (connection.getInputStream().read() != LISTENING) return
            if (!MicAccess.hasPermission()) {
                if (!asked) {
                    asked = true
                    MicAccess.requestPermission?.invoke()
                }
                return
            }
            record = newRecord()
            record.startRecording()
            MicAccess.onActive?.invoke(true)
            val output = connection.getOutputStream()
            val buffer = ByteArray(CHUNK_BYTES)
            while (running) {
                val n = record.read(buffer, 0, buffer.size)
                if (n < 0) break
                if (n > 0) output.write(buffer, 0, n)
            }
        } finally {
            runCatching { record?.stop() }
            runCatching { record?.release() }
            if (record != null) MicAccess.onActive?.invoke(false)
            runCatching { connection.close() }
            socket = null
        }
    }

    @Suppress("MissingPermission") // Checked just before, in sendOnce.
    private fun newRecord(): AudioRecord {
        val minimum = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        return AudioRecord(
            MediaRecorder.AudioSource.MIC,
            RATE,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT,
            maxOf(minimum, CHUNK_BYTES * 4),
        )
    }

    companion object {
        const val PORT = 6003
        private const val TAG = "NibMic"
        private const val RETRY_MS = 3000L
        private const val CONNECT_TIMEOUT_MS = 2000
        private const val LISTENING = 1

        const val RATE = 48_000

        /** 20 ms of sound at a time. */
        private const val CHUNK_BYTES = RATE * 2 / 50
    }
}
