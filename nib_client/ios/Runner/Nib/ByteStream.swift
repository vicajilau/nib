import Foundation
import Network

/// Something that bytes can be read from and written to, one blocking call at a time.
protocol ByteStream: AnyObject {
  /// Exactly `count` bytes. Throws when the stream ends first.
  func readExactly(_ count: Int) throws -> Data
  /// All of `data`. Throws when the stream can no longer be written to.
  func write(_ data: Data) throws
}
