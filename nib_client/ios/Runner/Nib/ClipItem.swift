import Foundation

/// One kind of content of a copy.
struct ClipItem: Equatable {
  let mime: String
  let data: Data
}
