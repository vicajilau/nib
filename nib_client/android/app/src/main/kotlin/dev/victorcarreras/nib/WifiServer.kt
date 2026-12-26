package dev.victorcarreras.nib

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.util.Log
import java.io.DataInputStream
import java.io.IOException
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.CompletableFuture
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLServerSocket
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread

/**
 * Lets a computer reach this device over Wi-Fi, over TLS 1.3 with both ends authenticated by
 * certificate fingerprint. The computer connects to the device, so the computer never opens a
 * port.
 *
 * A computer is accepted only if it was paired earlier, or while the user has opened the pairing
 * window, which admits one attempt and then closes. Everything else is refused during the TLS
 * handshake, before any data is read. There is no unencrypted mode.
 *
 * The matching host code is `wifi/` in the host application; `pairing` there describes the
 * exchange in [PairingProtocol].
 */
class WifiServer(
    context: Context,
    private val describe: () -> String,
    private val listener: Listener,
) {
    /** What the server tells the app: pairing progress, the link, and the paired list. */
    interface Listener {
        /** A computer is pairing: ask the user whether this code matches the one it shows. */
        fun onPairingCode(code: String, decide: (Boolean) -> Unit)
        /** The pairing attempt finished, whether the computer is now trusted or not. */
        fun onPairingEnded(success: Boolean)

        /** A computer connected to stream, or the connection it had ended. */
        fun onLinkChanged(connected: Boolean)

        /** The list of paired computers changed without the user doing it here. */
        fun onPairedChanged()
    }

    private val appContext = context.applicationContext
    private val trusted = TrustedComputers(appContext)
    private val nsd = appContext.getSystemService(Context.NSD_SERVICE) as NsdManager
    private val windowOpen = AtomicBoolean(false)
    private val handshakes = HandshakeLimiter(MAX_PENDING)
    private val timers = Executors.newSingleThreadScheduledExecutor()
    private var windowTimer: ScheduledFuture<*>? = null
    private var server: SSLServerSocket? = null
    private var registration: NsdManager.RegistrationListener? = null
    @Volatile private var advertising = false

    /**
     * Lets any computer finish the TLS handshake. The handshake still proves that it holds the
     * key of the certificate it presented, but whether to trust that certificate is decided right
     * after, from the first byte it sends, and answered with an explicit status. That way a
     * computer that isn't trusted gets a clear "no" instead of a connection that just breaks, and
     * nothing is read from it before the answer.
     */
    private val trustManager = object : X509TrustManager {
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
            if (chain.size != 1) throw CertificateException("expected a single certificate")
        }

        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) =
            throw CertificateException("this side never connects out")

        override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
    }

    fun pairedComputers(): List<Computer> = trusted.list()

    fun forget(fingerprintHex: String) = trusted.remove(fingerprintHex)

    @Synchronized
    fun start() {
        if (server != null) return
        val context = SSLContext.getInstance("TLSv1.3").apply {
            init(WifiIdentity.keyManagers(), arrayOf(trustManager), null)
        }
        val socket = context.serverSocketFactory.createServerSocket(0) as SSLServerSocket
        socket.needClientAuth = true
        socket.enabledProtocols = arrayOf("TLSv1.3")
        server = socket
        thread(name = "NibWifiAccept") { acceptLoop(socket) }
        Log.i(TAG, "Listening for computers on port ${socket.localPort}")
    }

    @Synchronized
    fun stop() {
        closePairingWindow()
        setAdvertising(false)
        runCatching { server?.close() }
        server = null
        LinkBridgeHolder.closeWifi()
    }

    /** Lets one new computer pair during the next two minutes. */
    fun openPairingWindow() {
        windowOpen.set(true)
        windowTimer?.cancel(false)
        windowTimer = timers.schedule({ closePairingWindow() }, 120, TimeUnit.SECONDS)
        refreshAdvertisement()
    }

    fun closePairingWindow() {
        windowTimer?.cancel(false)
        if (windowOpen.getAndSet(false)) refreshAdvertisement()
    }

    /** Announce this device on the local network, only while the app is in the foreground. */
    @Synchronized
    fun setAdvertising(enabled: Boolean) {
        advertising = enabled
        refreshAdvertisement()
    }

    @Synchronized
    private fun refreshAdvertisement() {
        registration?.let { runCatching { nsd.unregisterService(it) } }
        registration = null
        val port = server?.localPort ?: return
        if (!advertising) return
        val info = NsdServiceInfo().apply {
            serviceName = "Nib"
            serviceType = "_nib._tcp."
            setPort(port)
            // Enough for a paired computer to recognise this device. The name is only shown
            // while the user is pairing, so the network doesn't learn it otherwise.
            setAttribute("id", DeviceDescription.id())
            if (windowOpen.get()) {
                setAttribute("pair", "1")
                setAttribute("name", DeviceDescription.name())
            }
        }
        val callback = object : NsdManager.RegistrationListener {
            override fun onServiceRegistered(info: NsdServiceInfo) = Unit
            override fun onRegistrationFailed(info: NsdServiceInfo, errorCode: Int) {
                Log.w(TAG, "Couldn't announce the device: $errorCode")
            }
            override fun onServiceUnregistered(info: NsdServiceInfo) = Unit
            override fun onUnregistrationFailed(info: NsdServiceInfo, errorCode: Int) = Unit
        }
        registration = callback
        nsd.registerService(info, NsdManager.PROTOCOL_DNS_SD, callback)
    }

    private fun acceptLoop(socket: SSLServerSocket) {
        while (!socket.isClosed) {
            val client = try { socket.accept() as SSLSocket } catch (_: IOException) { break }
            // A stalled handshake must not tie the device up: a few at a time, the rest refused.
            val ticket = handshakes.acquire()
            if (ticket == null) {
                runCatching { client.close() }
                continue
            }
            thread(name = "NibWifiHandshake") {
                try {
                    handle(client, ticket)
                } catch (e: Exception) {
                    Log.i(TAG, "Connection ended: ${e.message}")
                    runCatching { client.close() }
                } finally {
                    ticket.release()
                }
            }
        }
    }

    private fun handle(socket: SSLSocket, ticket: HandshakeLimiter.Ticket) {
        socket.soTimeout = HANDSHAKE_TIMEOUT_MS
        socket.startHandshake()
        val peer = socket.session.peerCertificates.single() as X509Certificate
        val peerHex = WifiIdentity.hex(WifiIdentity.fingerprintOf(peer))
        val input = DataInputStream(socket.inputStream)
        val purpose = input.readUnsignedByte()
        // The handshake is over and the connection has said what it is for, so it no longer
        // counts against the limit, however long a stream or a pairing then lasts.
        ticket.release()
        when (purpose) {
            PURPOSE_STREAM -> stream(socket, peerHex)
            PURPOSE_PAIR -> pair(socket, peer, peerHex, input)
            PURPOSE_FORGET -> forgetPeer(socket, peerHex)
            PURPOSE_PROBE -> probe(socket, peerHex)
            else -> socket.close()
        }
    }

    /** Tells the computer whether it may go on. Anything but [ACCEPTED] ends the connection. */
    private fun answer(socket: SSLSocket, status: Int): Boolean {
        socket.outputStream.write(status)
        socket.outputStream.flush()
        if (status != ACCEPTED) runCatching { socket.close() }
        return status == ACCEPTED
    }

    private fun stream(socket: SSLSocket, peerHex: String) {
        if (!trusted.contains(peerHex)) {
            answer(socket, REFUSED)
            return
        }
        if (linkIsUp()) {
            answer(socket, BUSY)
            return
        }
        answer(socket, ACCEPTED)
        socket.soTimeout = 0
        val bridge = LinkBridge(
            input = socket.inputStream,
            output = socket.outputStream,
            hello = describe(),
            closeLink = { runCatching { socket.close() } },
            onClosed = { listener.onLinkChanged(false) },
        )
        if (bridge.start()) {
            LinkBridgeHolder.wifi = bridge
            listener.onLinkChanged(true)
        }
    }

    /** The computer asks whether it is still paired with this device; nothing else happens. */
    private fun probe(socket: SSLSocket, peerHex: String) {
        answer(socket, if (trusted.contains(peerHex)) ACCEPTED else REFUSED)
        runCatching { socket.close() }
    }

    /**
     * A computer we trust says it forgot us, so forget it too. It can only name itself: the
     * handshake already proved who is asking, and nobody else's entry is touched.
     */
    private fun forgetPeer(socket: SSLSocket, peerHex: String) {
        if (trusted.contains(peerHex)) {
            trusted.remove(peerHex)
            listener.onPairedChanged()
            answer(socket, ACCEPTED)
        } else {
            answer(socket, REFUSED)
        }
        runCatching { socket.close() }
    }

    private fun pair(socket: SSLSocket, peer: X509Certificate, peerHex: String, input: DataInputStream) {
        // One attempt per window: whoever gets here first uses it up.
        if (!windowOpen.compareAndSet(true, false)) {
            answer(socket, REFUSED)
            return
        }
        refreshAdvertisement()
        answer(socket, ACCEPTED)
        var success = false
        try {
            socket.soTimeout = PAIRING_TIMEOUT_MS
            val out = socket.outputStream
            val code = PairingProtocol.exchange(
                input, out, WifiIdentity.fingerprintOf(peer), WifiIdentity.fingerprint(),
            )
            val decision = CompletableFuture<Boolean>()
            listener.onPairingCode(code) { decision.complete(it) }
            val accepted = runCatching { decision.get(PAIRING_TIMEOUT_MS - 10_000L, TimeUnit.MILLISECONDS) }
                .getOrDefault(false)
            if (PairingProtocol.confirm(input, out, accepted)) {
                PairingProtocol.sendName(out, DeviceDescription.name())
                trusted.add(peerHex, PairingProtocol.receiveName(input))
                success = true
            }
        } finally {
            runCatching { socket.close() }
            listener.onPairingEnded(success)
        }
    }

    private companion object {
        const val TAG = "NibWifi"
        const val PURPOSE_STREAM = 1
        const val PURPOSE_PAIR = 2
        const val PURPOSE_FORGET = 3
        const val PURPOSE_PROBE = 4
        const val REFUSED = 0
        const val ACCEPTED = 1
        const val BUSY = 2
        const val MAX_PENDING = 4
        const val HANDSHAKE_TIMEOUT_MS = 10_000
        const val PAIRING_TIMEOUT_MS = 150_000
    }
}

/** Lets the server close its link when it stops. */
object LinkBridgeHolder {
    @Volatile var wifi: LinkBridge? = null

    fun closeWifi() {
        wifi?.close()
        wifi = null
    }
}
