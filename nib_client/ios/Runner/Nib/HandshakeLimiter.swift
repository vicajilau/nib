import Foundation

/// Caps how many connections may be in the middle of their handshake at once, so a peer that
/// stalls can't tie the device up. A slot is only held for the handshake and the first byte: once
/// a connection has said what it is for, it no longer counts.
final class HandshakeLimiter {
  private let max: Int
  private let lock = NSLock()
  private var count = 0

  init(_ max: Int) {
    self.max = max
  }

  var inProgress: Int {
    lock.lock()
    defer { lock.unlock() }
    return count
  }

  /// A slot, or `nil` if `max` handshakes are already in progress.
  func acquire() -> Ticket? {
    lock.lock()
    defer { lock.unlock() }
    if count >= max { return nil }
    count += 1
    return Ticket(limiter: self)
  }

  fileprivate func giveBack() {
    lock.lock()
    count -= 1
    lock.unlock()
  }

  final class Ticket {
    private let limiter: HandshakeLimiter
    private let lock = NSLock()
    private var released = false

    fileprivate init(limiter: HandshakeLimiter) {
      self.limiter = limiter
    }

    /// Gives the slot back. Calling it again does nothing.
    func release() {
      lock.lock()
      let first = !released
      released = true
      lock.unlock()
      if first { limiter.giveBack() }
    }
  }
}
