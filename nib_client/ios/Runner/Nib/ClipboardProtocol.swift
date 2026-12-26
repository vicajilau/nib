import Foundation

/// The messages of the clipboard port, matching the host's `clipboard.rs` and the Android side:
/// a 4-byte big-endian length of the rest, a count of items, and for each item the length of its
/// type and the type, then the 4-byte length of its data and the data. What arrives is checked
/// before anything is done with it: only the kinds that are shared, each being what it says,
/// within the limit.
enum ClipboardProtocol {
  /// The loopback port the computer's clipboard is reached on.
  static let port: UInt16 = 6004

  /// What the computer says when it is sharing its clipboard.
  static let syncing: UInt8 = 1

  /// Plain text, always UTF-8.
  static let text = "text/plain;charset=utf-8"
  /// Formatted text.
  static let html = "text/html"
  /// An image.
  static let png = "image/png"

  /// The most that is shared in one copy, all its items together.
  static let maxClip = 16 * 1024 * 1024
  private static let maxItems = 4
  private static let allowed: Set<String> = [text, html, png]
  private static let pngHeader: [UInt8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]

  /// Whether `data` is what `mime` says it is, and a kind that is shared at all.
  static func isValid(mime: String, data: Data) -> Bool {
    switch mime {
    case text, html: return String(data: data, encoding: .utf8) != nil
    case png: return data.count >= pngHeader.count && Array(data.prefix(pngHeader.count)) == pngHeader
    default: return false
    }
  }

  /// The message that carries `clip`. Throws when it holds more than is shared.
  static func encode(_ clip: Clip) throws -> Data {
    guard !clip.items.isEmpty, clip.items.count <= maxItems, clip.size <= maxClip else {
      throw LinkError("a copy that can't be shared")
    }
    var body = Data([UInt8(clip.items.count)])
    for item in clip.items {
      guard allowed.contains(item.mime), let mime = item.mime.data(using: .ascii) else {
        throw LinkError("a kind that isn't shared: \(item.mime)")
      }
      body.append(UInt8(mime.count))
      body.append(mime)
      body.append(bigEndian(UInt32(item.data.count)))
      body.append(item.data)
    }
    var message = bigEndian(UInt32(body.count))
    message.append(body)
    return message
  }

  /// Reads one message from `stream`, and throws when it is not a clip that can be trusted.
  static func decode(from stream: ByteStream) throws -> Clip {
    let length = Int(try readInt(stream))
    guard length <= maxClip + 1024 else { throw LinkError("a copy that is too large") }
    var body = try stream.readExactly(length)
    func take(_ count: Int) throws -> Data {
      guard body.count >= count else { throw LinkError("a message that ends too soon") }
      defer { body = Data(body.dropFirst(count)) }
      return Data(body.prefix(count))
    }
    let count = Int(try take(1)[0])
    guard count > 0, count <= maxItems else { throw LinkError("a bad item count") }
    var items: [ClipItem] = []
    for _ in 0..<count {
      let mimeLength = Int(try take(1)[0])
      guard let mime = String(data: try take(mimeLength), encoding: .ascii) else {
        throw LinkError("a bad kind")
      }
      let size = Int(try readInt(Data(try take(4))))
      let data = try take(size)
      guard allowed.contains(mime), isValid(mime: mime, data: data), !items.contains(where: { $0.mime == mime })
      else { throw LinkError("a bad item: \(mime)") }
      items.append(ClipItem(mime: mime, data: data))
    }
    let clip = Clip(items: items)
    guard clip.size <= maxClip else { throw LinkError("a copy that is too large") }
    return clip
  }

  private static func bigEndian(_ value: UInt32) -> Data {
    Data([UInt8(value >> 24 & 0xff), UInt8(value >> 16 & 0xff), UInt8(value >> 8 & 0xff), UInt8(value & 0xff)])
  }

  private static func readInt(_ stream: ByteStream) throws -> UInt32 {
    readInt(try stream.readExactly(4))
  }

  private static func readInt(_ data: Data) -> UInt32 {
    data.prefix(4).reduce(0) { $0 << 8 | UInt32($1) }
  }
}
