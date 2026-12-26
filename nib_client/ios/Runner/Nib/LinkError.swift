import Foundation
import Network

/// A failure of the link or of a conversation on it.
struct LinkError: Error, CustomStringConvertible {
  let description: String
  init(_ description: String) { self.description = description }
}
