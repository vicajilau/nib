import Foundation

/// What one copy holds.
struct Clip: Equatable {
  let items: [ClipItem]

  var size: Int { items.reduce(0) { $0 + $1.data.count } }

  func data(of mime: String) -> Data? { items.first { $0.mime == mime }?.data }
}
