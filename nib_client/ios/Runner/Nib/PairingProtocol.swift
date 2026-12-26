import CryptoKit
import Foundation

/// The device's half of pairing, matching the host's `pairing.rs` (read its header for the wire
/// format and for why it resists a machine in the middle). Messages are `[type][length][payload]`.
///
/// The device sends its commitment first, then reveals its nonce only after the computer has sent
/// its own, so neither side can tune a nonce after seeing the other's.
enum PairingProtocol {
  private static let commit: UInt8 = 0x10
  private static let nonce: UInt8 = 0x11
  private static let reveal: UInt8 = 0x12
  private static let confirmType: UInt8 = 0x13
  private static let nameType: UInt8 = 0x14
  private static let nonceLength = 16
  private static let maxName = 64

  private static func sha256(_ parts: Data...) -> Data {
    var hash = SHA256()
    parts.forEach { hash.update(data: $0) }
    return Data(hash.finalize())
  }

  /// What the device sends first: the hash of its nonce, which it cannot change afterwards.
  static func commitment(_ nonce: Data) -> Data {
    sha256(Data("nib-pair-commit".utf8), nonce)
  }

  /// The six digits both screens must show.
  static func code(pc: Data, tablet: Data, noncePc: Data, nonceTablet: Data) -> String {
    let d = [UInt8](sha256(Data("nib-pair-code".utf8), pc, tablet, noncePc, nonceTablet))
    let value =
      (UInt32(d[0]) << 24 | UInt32(d[1]) << 16 | UInt32(d[2]) << 8 | UInt32(d[3])) % 1_000_000
    return String(format: "%06d", value)
  }

  private static func send(_ out: ByteStream, _ type: UInt8, _ payload: Data) throws {
    try out.write(Data([type, UInt8(payload.count)]) + payload)
  }

  private static func receive(_ input: ByteStream, type: UInt8, length: Int) throws -> Data {
    let header = [UInt8](try input.readExactly(2))
    guard header[0] == type, Int(header[1]) == length else {
      throw LinkError("pairing protocol violation")
    }
    return try input.readExactly(length)
  }

  /// Steps 1 to 4. Returns the code to show the user.
  static func exchange(_ stream: ByteStream, pc: Data, tablet: Data) throws -> String {
    var bytes = [UInt8](repeating: 0, count: nonceLength)
    guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else {
      throw LinkError("no randomness available")
    }
    let nonceTablet = Data(bytes)
    try send(stream, commit, commitment(nonceTablet))
    let noncePc = try receive(stream, type: nonce, length: nonceLength)
    try send(stream, reveal, nonceTablet)
    return code(pc: pc, tablet: tablet, noncePc: noncePc, nonceTablet: nonceTablet)
  }

  /// Step 5. True only when the user here and the one at the computer both confirmed.
  static func confirm(_ stream: ByteStream, accepted: Bool) throws -> Bool {
    try send(stream, confirmType, Data([accepted ? 1 : 0]))
    let theirs = try receive(stream, type: confirmType, length: 1)[0]
    switch theirs {
    case 0: return false
    case 1: return accepted
    default: throw LinkError("pairing protocol violation")
    }
  }

  /// Step 7: the name the computer asks to be listed as. Display text from a peer that was just
  /// trusted, so it is cut, stripped of control characters and never empty.
  static func receiveName(_ stream: ByteStream) throws -> String {
    let header = [UInt8](try stream.readExactly(2))
    guard header[0] == nameType, Int(header[1]) <= maxName else {
      throw LinkError("pairing protocol violation")
    }
    let raw = try stream.readExactly(Int(header[1]))
    let text = String(decoding: raw, as: UTF8.self)
    let clean = String(String.UnicodeScalarView(text.unicodeScalars.filter {
      !CharacterSet.controlCharacters.contains($0)
    })).trimmingCharacters(in: .whitespaces)
    return clean.isEmpty ? "Computer" : clean
  }

  /// Step 6, sent only after both confirmed.
  static func sendName(_ stream: ByteStream, _ name: String) throws {
    var bytes = Array(name.utf8)
    if bytes.count > maxName {
      var end = maxName
      // Never cut a character in two: back up to the start of the one that straddles the limit.
      while end > 0 && (bytes[end] & 0xC0) == 0x80 { end -= 1 }
      bytes = Array(bytes[..<end])
    }
    try send(stream, nameType, Data(bytes))
  }
}
