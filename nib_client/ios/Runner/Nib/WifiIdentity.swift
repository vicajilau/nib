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

  /// The SHA-256 of the device's certificate: what computers know it by.
  static func fingerprint() throws -> Data {
    fingerprint(of: try certificate())
  }

  /// The SHA-256 of any certificate in DER.
  static func fingerprint(of certificate: Data) -> Data {
    Data(SHA256.hash(data: certificate))
  }

  /// `bytes` as lowercase hexadecimal, as fingerprints are shown.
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
