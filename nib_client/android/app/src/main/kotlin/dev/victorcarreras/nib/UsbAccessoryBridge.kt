package dev.victorcarreras.nib

import android.os.ParcelFileDescriptor
import android.util.Log
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread

/**
 * The device end of Nib's USB link, used when the computer reaches the device as an Android
 * accessory instead of through ADB.
 *
 * The video and input sockets the rest of the app connects to are served here, on the same
 * loopback ports `adb reverse` would map. Each connection is carried across the accessory pipe
 * to the computer, which opens the real connection on its side. The framing matches the host's
 * `usb_transport.rs`.
 */
class UsbAccessoryBridge(
    private val descriptor: ParcelFileDescriptor,
    private val hello: String,
    private val onClosed: () -> Unit,
) {
    private val input = FileInputStream(descriptor.fileDescriptor)
    private val output = FileOutputStream(descriptor.fileDescriptor)
    private val writeLock = Any()
    private val channels = ConcurrentHashMap<Int, Socket>()
    private val servers = ConcurrentHashMap.newKeySet<ServerSocket>()
    private val nextChannel = AtomicInteger(1)
    @Volatile private var closed = false

    /** Starts serving the ports and talking to the host. */
    fun start() {
        thread(name = "NibUsbReader") { run() }
    }

    fun close() {
        if (closed) return
        closed = true
        servers.forEach { runCatching { it.close() } }
        channels.values.forEach { runCatching { it.close() } }
        channels.clear()
        runCatching { descriptor.close() }
        onClosed()
    }

    private fun run() {
        PORTS.forEach { listen(it) }
        try {
            send(KIND_HELLO, 0, hello.toByteArray())
            readFrames()
        } catch (e: IOException) {
            Log.i(TAG, "USB link closed: ${e.message}")
        } finally {
            close()
        }
    }

    /** Accepts the app's own connections to [port] and hands each one to the host. */
    private fun listen(port: Int) {
        val server = try {
            ServerSocket(port, 8, InetAddress.getByName("127.0.0.1"))
        } catch (e: IOException) {
            Log.w(TAG, "Port $port is taken, so it can't be served over USB: ${e.message}")
            return
        }
        servers.add(server)
        thread(name = "NibUsbAccept-$port") {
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
                thread(name = "NibUsbPump-$channel") { pump(channel, socket) }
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
        const val TAG = "NibUsbAccessory"
        val PORTS = listOf(6000, 6001)
        const val KIND_HELLO = 1
        const val KIND_OPEN = 2
        const val KIND_DATA = 3
        const val KIND_CLOSE = 4
        const val HEADER = 9
        const val CHUNK = 16 * 1024
        const val MAX_PAYLOAD = 1 shl 20
    }
}
