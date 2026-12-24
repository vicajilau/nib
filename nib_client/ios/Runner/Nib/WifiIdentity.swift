import CryptoKit
import Foundation
import Security

/// This device's TLS identity: a P-256 key in the Keychain and a self-signed certificate for it.
/// Computers recognise the device by the SHA-256 of that certificate, not by any name.
///
/// Security.framework can't make certificates, so `SelfSignedCertificate` writes the DER by hand
/// and the Keychain key signs it.
enum WifiIdentity {
  private static let keyTag = Data("dev.victorcarreras.nib.wifi.key".utf8)
  private static let label = "Nib Wi-Fi identity"
  private static let lock = NSLock()
  private static var cached: (identity: SecIdentity, der: Data)?

  /// The identity to present in the handshake, creating the key on first use.
  static func identity() throws -> SecIdentity {
    try load().identity
  }

  /// The device's certificate in DER.
  static func certificate() throws -> Data {
    try load().der
  }

  static func fingerprint() throws -> Data {
    fingerprint(of: try certificate())
  }

  static func fingerprint(of certificate: Data) -> Data {
    Data(SHA256.hash(data: certificate))
  }

  static func hex(_ bytes: Data) -> String {
    bytes.map { String(format: "%02x", $0) }.joined()
  }

  private static func load() throws -> (identity: SecIdentity, der: Data) {
    lock.lock()
    defer { lock.unlock() }
    if let cached { return cached }
    if let found = try find() {
      cached = found
      return found
    }
    // Half an identity (a key without its certificate, or the other way round) is useless.
    SecItemDelete([kSecClass: kSecClassKey, kSecAttrApplicationTag: keyTag] as CFDictionary)
    SecItemDelete([kSecClass: kSecClassCertificate, kSecAttrLabel: label] as CFDictionary)
    let created = try create()
    cached = created
    return created
  }

  private static func find() throws -> (identity: SecIdentity, der: Data)? {
    var item: CFTypeRef?
    let query: [CFString: Any] = [
      kSecClass: kSecClassIdentity, kSecAttrLabel: label, kSecReturnRef: true,
    ]
    guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let item else {
      return nil
    }
    let identity = item as! SecIdentity
    var certificate: SecCertificate?
    guard SecIdentityCopyCertificate(identity, &certificate) == errSecSuccess, let certificate else {
      return nil
    }
    return (identity, SecCertificateCopyData(certificate) as Data)
  }

  private static func create() throws -> (identity: SecIdentity, der: Data) {
    var error: Unmanaged<CFError>?
    let attributes: [CFString: Any] = [
      kSecAttrKeyType: kSecAttrKeyTypeECSECPrimeRandom,
      kSecAttrKeySizeInBits: 256,
      kSecPrivateKeyAttrs: [
        kSecAttrIsPermanent: true,
        kSecAttrApplicationTag: keyTag,
        kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
      ],
    ]
    guard let key = SecKeyCreateRandomKey(attributes as CFDictionary, &error),
      let publicKey = SecKeyCopyPublicKey(key),
      let point = SecKeyCopyExternalRepresentation(publicKey, &error) as Data?
    else {
      throw LinkError("couldn't create the key: \(String(describing: error?.takeRetainedValue()))")
    }
    let der = try SelfSignedCertificate.make(publicKey: point) { toBeSigned in
      var signError: Unmanaged<CFError>?
      guard
        let signature = SecKeyCreateSignature(
          key, .ecdsaSignatureMessageX962SHA256, toBeSigned as CFData, &signError) as Data?
      else {
        throw LinkError("couldn't sign the certificate")
      }
      return signature
    }
    guard let certificate = SecCertificateCreateWithData(nil, der as CFData) else {
      throw LinkError("the certificate is malformed")
    }
    let status = SecItemAdd(
      [kSecClass: kSecClassCertificate, kSecValueRef: certificate, kSecAttrLabel: label]
        as CFDictionary, nil)
    guard status == errSecSuccess, let found = try find() else {
      throw LinkError("couldn't store the certificate (\(status))")
    }
    return found
  }
}

/// A minimal X.509 v3 certificate: `CN=Nib`, valid from 1970 to 2100, ECDSA P-256 with SHA-256,
/// no extensions. The same shape the Android Keystore makes. Nobody checks names or dates; the
/// computer pins the SHA-256 of these bytes.
enum SelfSignedCertificate {
  /// `publicKey` is the uncompressed point (65 bytes). `sign` returns a DER ECDSA signature.
  static func make(publicKey: Data, sign: (Data) throws -> Data) throws -> Data {
    let algorithm = der(0x30, oid([0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02]))
    let commonName = der(0x30, der(0x31, der(0x30, oid([0x55, 0x04, 0x03]) + der(0x0C, Data("Nib".utf8)))))
    let validity = der(
      0x30, der(0x17, Data("700101000000Z".utf8)) + der(0x18, Data("21000101000000Z".utf8)))
    let keyInfo = der(
      0x30,
      der(
        0x30,
        oid([0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01])
          + oid([0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07]))
        + der(0x03, Data([0]) + publicKey))
    var serial = [UInt8](repeating: 0, count: 8)
    guard SecRandomCopyBytes(kSecRandomDefault, serial.count, &serial) == errSecSuccess else {
      throw LinkError("no randomness available")
    }
    serial[0] &= 0x7F  // positive
    serial[0] |= 0x40  // so the length never shrinks
    let toBeSigned = der(
      0x30,
      der(0xA0, der(0x02, Data([2])))  // version 3
        + der(0x02, Data(serial)) + algorithm + commonName + validity + commonName + keyInfo)
    let signature = try sign(toBeSigned)
    return der(0x30, toBeSigned + algorithm + der(0x03, Data([0]) + signature))
  }

  private static func oid(_ body: [UInt8]) -> Data { der(0x06, Data(body)) }

  /// One DER element.
  static func der(_ tag: UInt8, _ content: Data) -> Data {
    var length: [UInt8]
    if content.count < 0x80 {
      length = [UInt8(content.count)]
    } else if content.count <= 0xFF {
      length = [0x81, UInt8(content.count)]
    } else {
      length = [0x82, UInt8(content.count >> 8), UInt8(content.count & 0xFF)]
    }
    return Data([tag]) + Data(length) + content
  }
}
