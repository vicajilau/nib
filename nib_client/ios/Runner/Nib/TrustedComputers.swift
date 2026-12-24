import Foundation

/// A computer this device has been paired with.
struct Computer: Equatable {
  let fingerprint: String
  let name: String?
}

/// The computers this device has been paired with, by certificate fingerprint. A computer that
/// isn't in this list can't start a stream; forgetting one takes effect on its next connection.
///
/// Each entry is `fingerprint|name`, the same as on Android. An entry with no name is just the
/// fingerprint.
final class TrustedComputers {
  private static let key = "paired"
  private static let separator: Character = "|"

  private let defaults: UserDefaults
  private let lock = NSLock()

  init(defaults: UserDefaults = UserDefaults(suiteName: "nib_wifi") ?? .standard) {
    self.defaults = defaults
  }

  func list() -> [Computer] {
    lock.lock()
    defer { lock.unlock() }
    return entries().map(Self.parse).sorted { $0.fingerprint < $1.fingerprint }
  }

  func contains(_ fingerprint: String) -> Bool {
    list().contains { $0.fingerprint == fingerprint }
  }

  /// Trusts a computer, or updates the name of one already trusted.
  func add(_ fingerprint: String, name: String?) {
    lock.lock()
    defer { lock.unlock() }
    var kept = entries().filter { Self.parse($0).fingerprint != fingerprint }
    let clean = name.map {
      String(String.UnicodeScalarView($0.unicodeScalars.filter {
        $0 != "|" && !CharacterSet.controlCharacters.contains($0)
      })).trimmingCharacters(in: .whitespaces)
    }.map { String($0.prefix(64)) }
    kept.append(clean.map { $0.isEmpty ? fingerprint : "\(fingerprint)|\($0)" } ?? fingerprint)
    defaults.set(kept, forKey: Self.key)
  }

  func remove(_ fingerprint: String) {
    lock.lock()
    defer { lock.unlock() }
    defaults.set(entries().filter { Self.parse($0).fingerprint != fingerprint }, forKey: Self.key)
  }

  private func entries() -> [String] {
    defaults.stringArray(forKey: Self.key) ?? []
  }

  private static func parse(_ entry: String) -> Computer {
    guard let at = entry.firstIndex(of: separator) else { return Computer(fingerprint: entry, name: nil) }
    let name = String(entry[entry.index(after: at)...])
    return Computer(fingerprint: String(entry[..<at]), name: name.isEmpty ? nil : name)
  }
}
