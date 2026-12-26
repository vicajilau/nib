import CryptoKit
import Foundation
import Security

/// A minimal X.509 v3 certificate: `CN=Nib`, valid from 1970 to 2100, ECDSA P-256 with SHA-256,
/// no extensions. The same shape the Android Keystore makes. Nobody checks names or dates; the
/// computer pins the SHA-256 of these bytes.
enum SelfSignedCertificate {
  /// The certificate in DER. `publicKey` is the uncompressed point (65 bytes). `sign` returns a DER ECDSA signature.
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
