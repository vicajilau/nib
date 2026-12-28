package dev.victorcarreras.nib

import java.io.EOFException
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * What the app and the computer say to each other on the camera's connection, matching the
 * host's `camera/protocol.rs`.
 *
 * Both ends write messages of one shape: a kind byte and the length of the payload (four bytes,
 * little endian) followed by the payload. The computer says what to film and, later, how much the
 * link can carry; the app says what it got, the coded frames, and which way up they are.
 */
object CameraProtocol {
    /** The loopback port the link carries to the computer's camera server. */
    const val PORT = 6005

    /** The size of a message's header. */
    const val HEADER = 5

    /** The most a message may carry; a stream that claims more is corrupt. */
    const val MAX_PAYLOAD = 1 shl 20

    // What the computer says.
    const val TO_CONFIG = 1
    const val TO_BITRATE = 2
    const val TO_KEY_FRAME = 3

    // What the app says.
    private const val FROM_STARTED = 1
    private const val FROM_FRAME = 2
    private const val FROM_ROTATION = 3

    /** What the computer asks the app to film. */
    data class Config(
        val front: Boolean,
        val width: Int,
        val height: Int,
        val fps: Int,
        val kbps: Int,
    )

    /** One message from the computer: its kind and its payload. */
    class Message(val kind: Int, val payload: ByteArray)

    /** One way a camera can deliver. */
    data class Mode(val width: Int, val height: Int, val fps: Int) {
        override fun toString() = "${width}x$height@$fps"
    }

    /** Reads what the computer wants filmed (`key=value` lines), or null if it makes no sense. */
    fun parseConfig(payload: ByteArray): Config? {
        val values = String(payload, Charsets.UTF_8).lines()
            .mapNotNull { line -> line.split('=', limit = 2).takeIf { it.size == 2 } }
            .associate { (key, value) -> key.trim() to value.trim() }
        val facing = values["facing"] ?: return null
        if (facing != "front" && facing != "back") return null
        val width = values["width"]?.toIntOrNull() ?: return null
        val height = values["height"]?.toIntOrNull() ?: return null
        val fps = values["fps"]?.toIntOrNull() ?: return null
        val kbps = values["kbps"]?.toIntOrNull() ?: return null
        if (width !in 16..8192 || height !in 16..8192 || fps !in 1..120 || kbps !in 1..100_000) {
            return null
        }
        return Config(facing == "front", width, height, fps, kbps)
    }

    /** Reads the next message the computer sent, or null if it hung up. */
    fun readMessage(input: InputStream): Message? {
        val header = ByteArray(HEADER)
        if (!readFully(input, header)) return null
        val buffer = ByteBuffer.wrap(header).order(ByteOrder.LITTLE_ENDIAN)
        val kind = buffer.get().toInt() and 0xFF
        val length = buffer.int
        if (length < 0 || length > MAX_PAYLOAD) throw EOFException("malformed message")
        val payload = ByteArray(length)
        if (!readFully(input, payload)) return null
        return Message(kind, payload)
    }

    private fun readFully(input: InputStream, into: ByteArray): Boolean {
        var at = 0
        while (at < into.size) {
            val n = input.read(into, at, into.size - at)
            if (n < 0) return false
            at += n
        }
        return true
    }

    /** The new bitrate a message from the computer carries, in kbit/s. */
    fun bitrateOf(message: Message): Int? =
        if (message.kind == TO_BITRATE && message.payload.size == 4) {
            ByteBuffer.wrap(message.payload).order(ByteOrder.LITTLE_ENDIAN).int
        } else {
            null
        }

    private fun message(kind: Int, payload: ByteArray): ByteArray =
        ByteBuffer.allocate(HEADER + payload.size).order(ByteOrder.LITTLE_ENDIAN)
            .put(kind.toByte()).putInt(payload.size).put(payload).array()

    /** What the camera actually delivers, which can be less than was asked. */
    fun started(mode: Mode): ByteArray = message(FROM_STARTED, mode.toString().toByteArray())

    /**
     * One coded frame in Annex B form, with its parameter sets when it is a key frame. `micros` is
     * when it was taken, on this device's own clock.
     */
    fun frame(micros: Long, key: Boolean, data: ByteArray): ByteArray {
        val payload = ByteBuffer.allocate(9 + data.size).order(ByteOrder.LITTLE_ENDIAN)
            .putLong(micros).put(if (key) 1 else 0).put(data).array()
        return message(FROM_FRAME, payload)
    }

    /** How many degrees clockwise the picture must be turned to be upright. */
    fun rotation(degrees: Int): ByteArray =
        message(FROM_ROTATION, ByteBuffer.allocate(2).order(ByteOrder.LITTLE_ENDIAN).putShort(degrees.toShort()).array())

    /** The device's turn from `OrientationEventListener`, to the nearest quarter turn. */
    fun quarterTurn(orientation: Int): Int = ((orientation + 45) / 90 * 90) % 360

    /**
     * How many degrees clockwise the picture the camera makes must be turned to be upright, given
     * how the sensor is mounted and how the device is held. This is the rule Android gives for a
     * photo's orientation; the camera's own picture is never mirrored, front camera or not.
     */
    fun uprightRotation(sensorOrientation: Int, deviceTurn: Int, front: Boolean): Int {
        val turn = if (front) -deviceTurn else deviceTurn
        return ((sensorOrientation + turn) % 360 + 360) % 360
    }

    /** The widest picture offered: more than a call needs, and more than a link carries well. */
    private const val MAX_WIDTH = 1920
    private const val MAX_HEIGHT = 1080
    private const val MAX_FPS = 30
    private const val MAX_OFFERED = 6

    /**
     * The modes to tell the computer about, from what a camera can do: the 16:9 ones first (the
     * others are shown with bars), the biggest first, none above 1080p or 30 fps, and no more
     * than a handful.
     */
    fun offer(modes: List<Mode>): List<Mode> =
        modes.filter { it.width <= MAX_WIDTH && it.height <= MAX_HEIGHT && it.fps >= 1 }
            .map { it.copy(fps = minOf(it.fps, MAX_FPS)) }
            .distinct()
            .sortedWith(
                compareBy<Mode> { !it.isWidescreen() }
                    .thenByDescending { it.width * it.height }
                    .thenByDescending { it.fps },
            )
            .take(MAX_OFFERED)

    /** Whether a picture is 16:9, give or take a couple of percent (1920x1088 counts). */
    private fun Mode.isWidescreen(): Boolean =
        Math.abs(width.toLong() * 9 - height.toLong() * 16) * 50 <= height.toLong() * 16

    /** The hello line for one camera, or nothing if it has no mode to offer. */
    fun helloLine(facing: String, modes: List<Mode>): String =
        if (modes.isEmpty()) "" else "camera.$facing=${modes.joinToString(",")}\n"
}
