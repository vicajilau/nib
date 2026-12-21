package dev.victorcarreras.nib

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.cert.X509Certificate
import java.security.spec.ECGenParameterSpec
import java.util.Date
import javax.net.ssl.KeyManager
import javax.net.ssl.KeyManagerFactory
import javax.security.auth.x500.X500Principal

/**
 * This device's TLS identity: a P-256 key that lives in the Android Keystore and can't be
 * exported, with the self-signed certificate the keystore made for it. Computers recognise the
 * device by the SHA-256 of that certificate, not by any name.
 */
object WifiIdentity {
    private const val ALIAS = "nib_wifi_identity"
    private const val KEYSTORE = "AndroidKeyStore"

    private fun keyStore(): KeyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }

    /** The device's certificate, creating the key on first use. */
    @Synchronized
    fun certificate(): X509Certificate {
        val store = keyStore()
        if (!store.containsAlias(ALIAS)) {
            val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_SIGN)
                .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256, KeyProperties.DIGEST_NONE)
                .setCertificateSubject(X500Principal("CN=Nib"))
                .setCertificateNotBefore(Date(0))
                .setCertificateNotAfter(Date(4_102_444_800_000L)) // 2100
                .build()
            KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, KEYSTORE)
                .apply { initialize(spec) }
                .generateKeyPair()
        }
        return store.getCertificate(ALIAS) as X509Certificate
    }

    fun fingerprint(): ByteArray = fingerprintOf(certificate())

    /** Key managers that present the certificate and sign with the keystore key. */
    fun keyManagers(): Array<KeyManager> {
        certificate()
        return KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm())
            .apply { init(keyStore(), null) }
            .keyManagers
    }

    fun fingerprintOf(cert: X509Certificate): ByteArray =
        MessageDigest.getInstance("SHA-256").digest(cert.encoded)

    fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }
}
