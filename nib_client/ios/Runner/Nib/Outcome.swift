import Foundation
import Network

/// The result of one asynchronous call, waited for by one thread.
final class Outcome<T> {
  private let semaphore = DispatchSemaphore(value: 0)
  private let lock = NSLock()
  private var result: Result<T, LinkError>?

  /// Only the first result counts: a late callback after a timeout is ignored.
  func finish(_ value: Result<T, LinkError>) {
    lock.lock()
    let first = result == nil
    if first { result = value }
    lock.unlock()
    if first { semaphore.signal() }
  }

  func wait(timeout: TimeInterval?) throws -> T {
    if let timeout {
      if semaphore.wait(timeout: .now() + timeout) == .timedOut {
        finish(.failure(LinkError("timed out")))
      }
    } else {
      semaphore.wait()
    }
    lock.lock()
    defer { lock.unlock() }
    return try result!.get()
  }
}
