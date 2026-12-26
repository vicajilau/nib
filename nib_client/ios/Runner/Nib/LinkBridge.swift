import Foundation
import Network

/// The device end of Nib's link to the computer: the TLS connection over Wi-Fi.
///
/// The video and input sockets the rest of the app connects to are served here, on loopback
/// ports (6000 video, 6001 input, 6002 sound, 6003 microphone, 6004 clipboard). Each connection is carried across
/// the link to the computer, which opens the real connection on its side. The framing matches the
/// host's `mux/frame.rs`: `[kind u8][channel u32 LE][length u32 LE][payload]`.
///
/// Only one link can be up at a time, since they all serve the same ports.
final class LinkBridge {
  static let ports: [UInt16] = [6000, 6001, SpeakerPlayer.port, MicSender.port, ClipboardProtocol.port]

  private static let kindHello: UInt8 = 1
  private static let kindOpen: UInt8 = 2
  private static let kindData: UInt8 = 3
  private static let kindClose: UInt8 = 4
  private static let header = 9
  private static let chunk = 16 * 1024
  private static let maxPayload = 1 << 20

  private static let activeLock = NSLock()
  private static var active: LinkBridge?

  /// Whether a link is up, which leaves no room for another.
  static var isUp: Bool {
    activeLock.lock()
    defer { activeLock.unlock() }
    return active != nil
  }

  static func closeActive() {
    activeLock.lock()
    let bridge = active
    activeLock.unlock()
    bridge?.close()
  }

  private let link: BlockingConnection
  private let hello: String
  private let onClosed: () -> Void
  private let writeLock = NSLock()
  private let state = NSLock()
  private var channels: [UInt32: BlockingConnection] = [:]
  private var listeners: [NWListener] = []
  private var nextChannel: UInt32 = 1
  private var closed = false
  private let speaker = SpeakerPlayer()
  private let mic = MicSender()
  private let clipboard = ClipboardSync()

  init(link: BlockingConnection, hello: String, onClosed: @escaping () -> Void) {
    self.link = link
    self.hello = hello
    self.onClosed = onClosed
  }

  /// Starts serving the ports and talking to the host. False if another link is already up.
  func start() -> Bool {
    LinkBridge.activeLock.lock()
    if LinkBridge.active != nil {
      LinkBridge.activeLock.unlock()
      link.close()
      return false
    }
    LinkBridge.active = self
    LinkBridge.activeLock.unlock()
    nibThread("NibLinkReader") { [self] in run() }
    return true
  }

  func close() {
    state.lock()
    if closed {
      state.unlock()
      return
    }
    closed = true
    let open = Array(channels.values)
    channels.removeAll()
    let servers = listeners
    listeners.removeAll()
    state.unlock()
    speaker.stop()
    mic.stop()
    clipboard.stop()
    servers.forEach { $0.cancel() }
    open.forEach { $0.close() }
    link.close()
    LinkBridge.activeLock.lock()
    if LinkBridge.active === self { LinkBridge.active = nil }
    LinkBridge.activeLock.unlock()
    onClosed()
  }

  private var isClosed: Bool {
    state.lock()
    defer { state.unlock() }
    return closed
  }

  private func run() {
    Self.ports.forEach(listen)
    speaker.start()
    mic.start()
    clipboard.start()
    do {
      try send(Self.kindHello, 0, Data(hello.utf8))
      try readFrames()
    } catch {
      NSLog("NibLink: link closed: \(error)")
    }
    close()
  }

  /// Accepts the app's own connections to `port` and hands each one to the host.
  private func listen(_ port: UInt16) {
    let tcp = NWProtocolTCP.Options()
    tcp.noDelay = true
    let parameters = NWParameters(tls: nil, tcp: tcp)
    parameters.allowLocalEndpointReuse = true
    parameters.requiredLocalEndpoint = .hostPort(
      host: .ipv4(.loopback), port: NWEndpoint.Port(rawValue: port)!)
    guard let listener = try? NWListener(using: parameters) else {
      NSLog("NibLink: port \(port) can't be served over the link")
      return
    }
    listener.newConnectionHandler = { [weak self] connection in
      guard let self else { return connection.cancel() }
      let local = BlockingConnection(connection)
      nibThread("NibLinkPump-\(port)") { self.pump(local, port: port) }
    }
    listener.stateUpdateHandler = { state in
      if case .failed(let error) = state { NSLog("NibLink: port \(port) failed: \(error)") }
    }
    state.lock()
    listeners.append(listener)
    state.unlock()
    listener.start(queue: nibNetworkQueue)
  }

  /// Forwards what the app writes on one connection to the host.
  private func pump(_ local: BlockingConnection, port: UInt16) {
    do {
      try local.start(timeout: 5)
      state.lock()
      if closed {
        state.unlock()
        local.close()
        return
      }
      let channel = nextChannel
      nextChannel += 1
      channels[channel] = local
      state.unlock()
      try send(Self.kindOpen, channel, Data([UInt8(port & 0xFF), UInt8(port >> 8)]))
      while let data = try local.read(maxLength: Self.chunk - Self.header) {
        try send(Self.kindData, channel, data)
      }
      state.lock()
      let removed = channels.removeValue(forKey: channel) != nil
      state.unlock()
      if removed {
        try? send(Self.kindClose, channel, Data())
        local.close()
      }
    } catch {
      local.close()
    }
  }

  /// Reads frames from the host until the link drops.
  private func readFrames() throws {
    while !isClosed {
      let head = [UInt8](try link.readExactly(Self.header))
      let channel = UInt32(head[1]) | UInt32(head[2]) << 8 | UInt32(head[3]) << 16 | UInt32(head[4]) << 24
      let length = Int(UInt32(head[5]) | UInt32(head[6]) << 8 | UInt32(head[7]) << 16 | UInt32(head[8]) << 24)
      guard length <= Self.maxPayload else { throw LinkError("malformed frame") }
      handle(kind: head[0], channel: channel, payload: try link.readExactly(length))
    }
  }

  private func handle(kind: UInt8, channel: UInt32, payload: Data) {
    state.lock()
    let local = channels[channel]
    state.unlock()
    switch kind {
    case Self.kindData:
      guard let local else { return }
      // Waits for the local reader, which is what holds the host back when the app is slow.
      if (try? local.write(payload)) == nil {
        state.lock()
        let removed = channels.removeValue(forKey: channel) != nil
        state.unlock()
        if removed { try? send(Self.kindClose, channel, Data()) }
        local.close()
      }
    case Self.kindClose:
      state.lock()
      channels.removeValue(forKey: channel)
      state.unlock()
      local?.close()
    default:
      break
    }
  }

  private func send(_ kind: UInt8, _ channel: UInt32, _ payload: Data) throws {
    var frame = Data(capacity: Self.header + payload.count)
    frame.append(kind)
    withUnsafeBytes(of: channel.littleEndian) { frame.append(contentsOf: $0) }
    withUnsafeBytes(of: UInt32(payload.count).littleEndian) { frame.append(contentsOf: $0) }
    frame.append(payload)
    writeLock.lock()
    defer { writeLock.unlock() }
    try link.write(frame)
  }
}
