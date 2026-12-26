import Foundation

/// A computer this device has been paired with.
struct Computer: Equatable {
  let fingerprint: String
  let name: String?
}
