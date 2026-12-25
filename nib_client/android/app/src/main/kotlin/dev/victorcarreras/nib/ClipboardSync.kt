package dev.victorcarreras.nib

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/** What the clipboard needs from the rest of the app. */
object ClipboardAccess {
    @Volatile var context: Context? = null

    /** Told when the app comes to the front, the only time Android lets it read the clipboard. */
    @Volatile var onFocus: (() -> Unit)? = null
}

/**
 * Shares this device's clipboard with the computer, when the person turned that on there.
 *
 * It connects to the app's own loopback port, which the link carries to the computer. The
 * computer answers with a single byte when it is sharing and closes the connection when it is
 * not, which is the usual case. Then what is copied here is sent, and what the computer sends
 * is put on the clipboard. Android only lets the app in front read the clipboard, so copies made
 * while Nib isn't on the screen are not seen.
 */
class ClipboardSync(private val port: Int = ClipboardProtocol.PORT) {
    @Volatile private var running = false
    @Volatile private var socket: Socket? = null
    private var worker: Thread? = null
    private val main = Handler(Looper.getMainLooper())
    private val sender = Executors.newSingleThreadExecutor()
    private val lock = Any()
    private var output: DataOutputStream? = null

    /** Until when the clipboard's own change is ignored, after this app put something on it. */
    @Volatile private var ignoreUntil = 0L

    private val listener = ClipboardManager.OnPrimaryClipChangedListener { copied() }

    fun start() {
        if (running) return
        running = true
        worker = thread(name = "NibClipboard") { loop() }
    }

    fun stop() {
        running = false
        runCatching { socket?.close() }
        worker?.interrupt()
        sender.shutdownNow()
    }

    private fun loop() {
        while (running) {
            try {
                syncOnce()
            } catch (e: IOException) {
                Log.i(TAG, "Clipboard connection ended: ${e.message}")
            } catch (e: RuntimeException) {
                Log.w(TAG, "Clipboard sharing failed: ${e.message}")
            }
            if (!running) break
            try {
                Thread.sleep(RETRY_MS)
            } catch (_: InterruptedException) {
                break
            }
        }
    }

    private fun syncOnce() {
        val connection = Socket()
        socket = connection
        try {
            connection.connect(InetSocketAddress("127.0.0.1", port), CONNECT_TIMEOUT_MS)
            connection.tcpNoDelay = true
            val input = DataInputStream(connection.getInputStream().buffered())
            // Closed without a word means the computer isn't sharing its clipboard.
            if (input.read() != ClipboardProtocol.SYNCING) return
            Log.i(TAG, "The computer is sharing its clipboard")
            synchronized(lock) { output = DataOutputStream(connection.getOutputStream().buffered()) }
            main.post { manager()?.addPrimaryClipChangedListener(listener) }
            // What was copied while another app was in front is only seen once this one is back.
            ClipboardAccess.onFocus = { main.post { copied() } }
            // The link comes back when the person returns to the app, so what they copied meanwhile
            // is looked at now, if this app is the one in front.
            main.post { copied() }
            while (running) apply(ClipboardProtocol.read(input))
        } finally {
            synchronized(lock) { output = null }
            ClipboardAccess.onFocus = null
            main.post { manager()?.removePrimaryClipChangedListener(listener) }
            runCatching { connection.close() }
            socket = null
        }
    }

    private fun manager(): ClipboardManager? =
        ClipboardAccess.context?.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    /** The clipboard changed: send it to the computer unless it is what the computer just sent. */
    private fun copied() {
        if (System.currentTimeMillis() < ignoreUntil) return
        val context = ClipboardAccess.context ?: return
        // A copy made before the last thing that was moved, or before this app started, is not
        // news: sending it would put an old text over what the person copied since.
        val copiedAt = manager()?.primaryClipDescription?.timestamp ?: 0L
        if (copiedAt in 1..lastMoved) return
        val clip = runCatching { read(context) }.getOrNull() ?: return
        if (clip == last) return
        last = clip
        lastMoved = maxOf(lastMoved, copiedAt)
        Log.i(TAG, "Sending the clipboard: ${clip.size} bytes")
        runCatching {
            sender.execute {
                try {
                    synchronized(lock) { output?.let { ClipboardProtocol.write(it, clip) } }
                } catch (e: IOException) {
                    Log.i(TAG, "Couldn't send the clipboard: ${e.message}")
                    runCatching { socket?.close() }
                }
            }
        }
    }

    private fun read(context: Context): Clip? {
        val data = manager()?.primaryClip ?: return null
        if (data.itemCount == 0) return null
        val item = data.getItemAt(0)
        val items = ArrayList<ClipItem>()
        var room = ClipboardProtocol.MAX_CLIP
        val uri = item.uri
        if (uri != null && context.contentResolver.getType(uri)?.startsWith("image/") == true) {
            readImage(context, uri, room)?.let {
                items.add(ClipItem(ClipboardProtocol.PNG, it))
                room -= it.size
            }
        }
        val text = item.text?.toString() ?: if (uri == null) item.coerceToText(context)?.toString() else null
        if (text != null && text.toByteArray().size <= room) {
            items.add(ClipItem(ClipboardProtocol.TEXT, text.toByteArray()))
            room -= text.toByteArray().size
        }
        val html = item.htmlText
        if (html != null && html.toByteArray().size <= room) items.add(ClipItem(ClipboardProtocol.HTML, html.toByteArray()))
        return if (items.isEmpty()) null else Clip(items)
    }

    /** The image as PNG, or nothing if it is too large or can't be read. */
    private fun readImage(context: Context, uri: Uri, limit: Int): ByteArray? {
        val bytes = context.contentResolver.openInputStream(uri)?.use { input ->
            val out = ByteArrayOutputStream()
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buffer)
                if (n < 0) break
                out.write(buffer, 0, n)
                if (out.size() > limit) return null
            }
            out.toByteArray()
        } ?: return null
        if (ClipboardProtocol.isValid(ClipboardProtocol.PNG, bytes)) return bytes
        val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size) ?: return null
        val png = ByteArrayOutputStream()
        bitmap.compress(Bitmap.CompressFormat.PNG, 100, png)
        return png.toByteArray().takeIf { it.size <= limit }
    }

    /** Puts what the computer copied on this device's clipboard. */
    private fun apply(clip: Clip) {
        Log.i(TAG, "Received the clipboard: ${clip.size} bytes")
        val context = ClipboardAccess.context ?: return
        val text = clip.dataOf(ClipboardProtocol.TEXT)?.toString(Charsets.UTF_8)
        val html = clip.dataOf(ClipboardProtocol.HTML)?.toString(Charsets.UTF_8)
        val png = clip.dataOf(ClipboardProtocol.PNG)
        val data = when {
            png != null -> ClipData.newUri(context.contentResolver, LABEL, save(context, png)).also {
                if (text != null) it.addItem(ClipData.Item(text))
            }
            html != null -> ClipData.newHtmlText(LABEL, text ?: html, html)
            text != null -> ClipData.newPlainText(LABEL, text)
            else -> return
        }
        last = clip
        lastMoved = System.currentTimeMillis()
        ignoreUntil = lastMoved + IGNORE_MS
        main.post { runCatching { manager()?.setPrimaryClip(data) } }
    }

    /** An image copied from the computer, kept where only this app's provider hands it out. */
    private fun save(context: Context, png: ByteArray): Uri {
        val dir = File(context.cacheDir, "clip").apply { mkdirs() }
        dir.listFiles()?.forEach { it.delete() }
        val file = File(dir, "image-${System.currentTimeMillis()}.png")
        file.writeBytes(png)
        return FileProvider.getUriForFile(context, "${context.packageName}.clip", file)
    }

    companion object {
        private const val TAG = "NibClipboard"
        private const val LABEL = "Nib"
        private const val RETRY_MS = 3000L
        private const val CONNECT_TIMEOUT_MS = 2000
        private const val IGNORE_MS = 1500L

        /**
         * What was last moved either way. It outlives each link: when the link comes back only
         * what changed since is sent, so an old copy never replaces a newer one on the computer.
         */
        @Volatile private var last: Clip? = null

        /** When something was last moved, or when the app started: older copies are not sent. */
        @Volatile private var lastMoved = System.currentTimeMillis()
    }
}
