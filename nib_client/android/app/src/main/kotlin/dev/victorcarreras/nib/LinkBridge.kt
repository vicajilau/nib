package dev.victorcarreras.nib

import android.util.Log
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread

/**
 * The device end of Nib's link to the computer, whatever carries it: the USB accessory pipe or a
 * TLS connection over Wi-Fi.
 *
 * The video and input sockets the rest of the app connects to are served here, on the same
 * loopback ports (6000 for video, 6001 for input, 6002 for sound, 6003 for the microphone, 6004 for the clipboard and 6005 for the camera). Each connection is carried across the link to the
 * computer, which opens the real connection on its side. The framing matches the host's
 * `mux/frame.rs`.
 *
 * Only one link can be up at a time, since they all serve the same two ports.
 */
/** The link that is up, if any. */
private val active = AtomicReference<LinkBridge?>()

/** Whether a link is up, which leaves no room for another. */
fun linkIsUp(): Boolean = active.get() != null

class LinkBridge(
    private val input: InputStream,
    private val output: OutputStream,
    private val hello: String,
    private val closeLink: () -> Unit,
    private val onClosed: () -> Unit,
) {
    private val writeLock = Any()
    private val channels = ConcurrentHashMap<Int, Socket>()
    private val servers = ConcurrentHashMap.newKeySet<ServerSocket>()
    private val nextChannel = AtomicInteger(1)
    private val speaker = SpeakerPlayer()
    private val mic = MicSender()
    private val camera = CameraSender()
    private val clipboard = ClipboardSync()
    @Volatile private var closed = false

    /** Starts serving the ports and talking to the host. False if another link is already up. */
    fun start(): Boolean {
        if (!active.compareAndSet(null, this)) {
            runCatching { closeLink() }
            return false
        }
        thread(name = "NibLinkReader") { run() }
        return true
    }

    fun close() {
        if (closed) return
        closed = true
        speaker.stop()
        mic.stop()
        camera.stop()
        clipboard.stop()
        servers.forEach { runCatching { it.close() } }
        channels.values.forEach { runCatching { it.close() } }
        channels.clear()
        runCatching { closeLink() }
        active.compareAndSet(this, null)
        onClosed()
    }

    private fun run() {
        PORTS.forEach { listen(it) }
        speaker.start()
        mic.start()
        camera.start()
        clipboard.start()
        try {
            send(KIND_HELLO, 0, hello.toByteArray())
            readFrames()
        } catch (e: IOException) {
            Log.i(TAG, "Link closed: ${e.message}")
        } finally {
            close()
        }
    }

    /** Accepts the app's own connections to [port] and hands each one to the host. */
    private fun listen(port: Int) {
        val server = try {
            ServerSocket(port, 8, InetAddress.getByName("127.0.0.1"))
        } catch (e: IOException) {
            Log.w(TAG, "Port $port is taken, so it can't be served over the link: ${e.message}")
            return
        }
        servers.add(server)
        thread(name = "NibLinkAccept-$port") {
            while (!closed) {
                val socket = try { server.accept() } catch (_: IOException) { break }
                socket.tcpNoDelay = true
                val channel = nextChannel.getAndIncrement()
                channels[channel] = socket
                try {
                    send(KIND_OPEN, channel, ByteBuffer.allocate(2).order(ByteOrder.LITTLE_ENDIAN).putShort(port.toShort()).array())
                } catch (_: IOException) {
                    break
                }
                thread(name = "NibLinkPump-$channel") { pump(channel, socket) }
            }
        }
    }

    /** Forwards what the app writes on one connection to the host. */
    private fun pump(channel: Int, socket: Socket) {
        val buffer = ByteArray(CHUNK - HEADER)
        try {
            val stream = socket.getInputStream()
            while (true) {
                val n = stream.read(buffer)
                if (n < 0) break
                send(KIND_DATA, channel, buffer.copyOf(n))
            }
        } catch (_: IOException) {
        }
        if (channels.remove(channel) != null) {
            runCatching { send(KIND_CLOSE, channel, ByteArray(0)) }
            runCatching { socket.close() }
        }
    }

    /** Reads frames from the host until the link drops. */
    private fun readFrames() {
        val chunk = ByteArray(CHUNK)
        var pending = ByteArray(0)
        while (!closed) {
            val n = input.read(chunk)
            if (n < 0) return
            pending += chunk.copyOf(n)
            while (pending.size >= HEADER) {
                val header = ByteBuffer.wrap(pending, 0, HEADER).order(ByteOrder.LITTLE_ENDIAN)
                val kind = header.get().toInt()
                val channel = header.int
                val length = header.int
                if (length < 0 || length > MAX_PAYLOAD) throw IOException("malformed frame")
                if (pending.size < HEADER + length) break
                val payload = pending.copyOfRange(HEADER, HEADER + length)
                pending = pending.copyOfRange(HEADER + length, pending.size)
                handle(kind, channel, payload)
            }
        }
    }

    private fun handle(kind: Int, channel: Int, payload: ByteArray) {
        when (kind) {
            KIND_DATA -> {
                val socket = channels[channel] ?: return
                try {
                    socket.getOutputStream().write(payload)
                } catch (_: IOException) {
                    if (channels.remove(channel) != null) {
                        runCatching { send(KIND_CLOSE, channel, ByteArray(0)) }
                    }
                    runCatching { socket.close() }
                }
            }
            KIND_CLOSE -> channels.remove(channel)?.let { runCatching { it.close() } }
        }
    }

    private fun send(kind: Int, channel: Int, payload: ByteArray) {
        val frame = ByteBuffer.allocate(HEADER + payload.size).order(ByteOrder.LITTLE_ENDIAN)
            .put(kind.toByte()).putInt(channel).putInt(payload.size).put(payload).array()
        synchronized(writeLock) {
            var at = 0
            while (at < frame.size) {
                val n = minOf(CHUNK, frame.size - at)
                output.write(frame, at, n)
                at += n
            }
        }
    }

    private companion object {
        const val TAG = "NibLink"
        val PORTS = listOf(6000, 6001, SpeakerPlayer.PORT, MicSender.PORT, CameraProtocol.PORT, ClipboardProtocol.PORT)
        const val KIND_HELLO = 1
        const val KIND_OPEN = 2
        const val KIND_DATA = 3
        const val KIND_CLOSE = 4
        const val HEADER = 9
        const val CHUNK = 16 * 1024
        const val MAX_PAYLOAD = 1 shl 20
    }
}
