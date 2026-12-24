import Foundation
import Network

/// Something that bytes can be read from and written to, one blocking call at a time.
protocol ByteStream: AnyObject {
  /// Exactly `count` bytes. Throws when the stream ends first.
  func readExactly(_ count: Int) throws -> Data
  func write(_ data: Data) throws
}

/// A failure of the link or of a conversation on it.
struct LinkError: Error, CustomStringConvertible {
  let description: String
  init(_ description: String) { self.description = description }
}

/// The queue that Network.framework calls back on. Nothing here ever blocks on it: callbacks only
/// hand a result to the thread that is waiting for it.
let nibNetworkQueue = DispatchQueue(label: "dev.victorcarreras.nib.network")

/// Runs `body` on a thread of its own. The link is written as straight-line code that waits for
/// the network, like the Android side, so every wait needs a thread it can block.
func nibThread(_ name: String, _ body: @escaping () -> Void) {
  let thread = Thread(block: body)
  thread.name = name
  thread.stackSize = 512 * 1024
  thread.start()
}

/// An `NWConnection` that is read and written by calls that wait for the result.
///
/// Network.framework is callback based; the rest of the app (pairing, the multiplexer, the
/// decoder) is a port of code that reads from a socket and waits. This is the one place where the
/// two meet. Never call it from `nibNetworkQueue`.
final class BlockingConnection: ByteStream {
  let connection: NWConnection
  private let lock = NSLock()
  private var closed = false

  /// How long a read may wait before the connection is dropped. `nil` waits for ever.
  var readTimeout: TimeInterval?

  init(_ connection: NWConnection) {
    self.connection = connection
  }

  /// A connection to a port on this device.
  static func loopback(port: UInt16) -> BlockingConnection {
    let tcp = NWProtocolTCP.Options()
    tcp.noDelay = true
    let parameters = NWParameters(tls: nil, tcp: tcp)
    let endpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: NWEndpoint.Port(rawValue: port)!)
    return BlockingConnection(NWConnection(to: endpoint, using: parameters))
  }

  /// Waits for the connection to be ready (for a server side one, for the TLS handshake to end).
  func start(timeout: TimeInterval) throws {
    let outcome = Outcome<Void>()
    connection.stateUpdateHandler = { [weak self] state in
      switch state {
      case .ready:
        outcome.finish(.success(()))
      case .waiting(let error):
        // Nothing is listening yet, or the network is down. The callers retry on their own.
        outcome.finish(.failure(LinkError("not reachable: \(error)")))
      case .failed(let error):
        self?.markClosed()
        outcome.finish(.failure(LinkError("failed: \(error)")))
      case .cancelled:
        self?.markClosed()
        outcome.finish(.failure(LinkError("cancelled")))
      default:
        break
      }
    }
    connection.start(queue: nibNetworkQueue)
    do {
      try outcome.wait(timeout: timeout)
    } catch {
      close()
      throw error
    }
  }

  /// Whatever has arrived, up to `maxLength` bytes, or `nil` once the other end closed.
  func read(maxLength: Int) throws -> Data? {
    try receive(minimum: 1, maximum: maxLength)
  }

  func readExactly(_ count: Int) throws -> Data {
    if count == 0 { return Data() }
    guard let data = try receive(minimum: count, maximum: count), data.count == count else {
      throw LinkError("the connection ended")
    }
    return data
  }

  private func receive(minimum: Int, maximum: Int) throws -> Data? {
    let outcome = Outcome<Data?>()
    connection.receive(minimumIncompleteLength: minimum, maximumLength: maximum) {
      data, _, isComplete, error in
      if let error {
        outcome.finish(.failure(LinkError("read failed: \(error)")))
      } else if let data, !data.isEmpty {
        outcome.finish(.success(data))
      } else if isComplete {
        outcome.finish(.success(nil))
      } else {
        outcome.finish(.success(Data()))
      }
    }
    do {
      let data = try outcome.wait(timeout: readTimeout)
      if data?.isEmpty == true { return try receive(minimum: minimum, maximum: maximum) }
      return data
    } catch {
      close()
      throw error
    }
  }

  func write(_ data: Data) throws {
    let outcome = Outcome<Void>()
    connection.send(content: data, completion: .contentProcessed { error in
      if let error {
        outcome.finish(.failure(LinkError("write failed: \(error)")))
      } else {
        outcome.finish(.success(()))
      }
    })
    do {
      try outcome.wait(timeout: nil)
    } catch {
      close()
      throw error
    }
  }

  /// Hands bytes to the connection without waiting for them to go out. For callers that must not
  /// block, and that lose nothing when a chunk is dropped because the connection is gone.
  func writeWithoutWaiting(_ data: Data) {
    connection.send(content: data, completion: .contentProcessed { _ in })
  }

  var isClosed: Bool {
    lock.lock()
    defer { lock.unlock() }
    return closed
  }

  private func markClosed() {
    lock.lock()
    closed = true
    lock.unlock()
  }

  func close() {
    markClosed()
    connection.cancel()
  }
}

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
