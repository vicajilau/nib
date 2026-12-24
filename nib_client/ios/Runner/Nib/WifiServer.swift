import Foundation
import Network
import Security

protocol WifiServerListener: AnyObject {
  /// A computer is pairing: ask the user whether this code matches the one it shows.
  func onPairingCode(_ code: String, decide: @escaping (Bool) -> Void)
  func onPairingEnded(success: Bool)
  func onLinkChanged(connected: Bool)
  /// The list of paired computers changed without the user doing it here.
  func onPairedChanged()
}

/// Lets a computer reach this device over Wi-Fi, over TLS 1.3 with both ends authenticated by
/// certificate fingerprint. The computer connects to the device, so the computer never opens a
/// port.
///
/// A computer is accepted only if it was paired earlier, or while the user has opened the pairing
/// window, which admits one attempt and then closes. There is no unencrypted mode. This is the
/// counterpart of `WifiServer.kt`, with the same first byte and the same answers.
final class WifiServer {
  private enum Purpose: UInt8 { case stream = 1, pair = 2, forget = 3, probe = 4 }
  private enum Answer: UInt8 { case refused = 0, accepted = 1, busy = 2 }

  private static let maxPending = 4
  private static let handshakeTimeout: TimeInterval = 10
  private static let pairingTimeout: TimeInterval = 150
  private static let windowLength: TimeInterval = 120
  /// The port a computer reaches over the USB cable. The cable is a tunnel through `usbmuxd`, whose
  /// connections arrive on the device's own loopback interface, so nothing on a network can reach
  /// this port, and the computer knows it without having to discover it.
  static let cablePort: UInt16 = 6100

  private let describe: () -> String
  private weak var listener: WifiServerListener?
  private let trusted: TrustedComputers
  private let handshakes = HandshakeLimiter(maxPending)
  private let lock = NSLock()
  private var windowOpen = false
  private var advertising = false
  private var windowTimer: DispatchWorkItem?
  private var server: NWListener?
  private var cableServer: NWListener?
  /// Fixed for the app. Tests pass 0 to get a free one, because the app hosting them has already
  /// taken the real port.
  private let wantedCablePort: UInt16

  init(
    describe: @escaping () -> String, listener: WifiServerListener,
    trusted: TrustedComputers = TrustedComputers(), cablePort: UInt16 = WifiServer.cablePort
  ) {
    self.describe = describe
    self.listener = listener
    self.trusted = trusted
    self.wantedCablePort = cablePort
  }

  func pairedComputers() -> [Computer] { trusted.list() }

  func forget(_ fingerprint: String) { trusted.remove(fingerprint) }

  /// The port computers connect to, once the listener is ready.
  var port: UInt16? {
    lock.lock()
    defer { lock.unlock() }
    return server?.port?.rawValue
  }

  /// The port the USB cable listener is on, once it is ready.
  var cableListeningPort: UInt16? {
    lock.lock()
    defer { lock.unlock() }
    return cableServer?.port?.rawValue
  }

  /// Whether the server is up, as opposed to stopped or failed.
  var isRunning: Bool {
    lock.lock()
    defer { lock.unlock() }
    return server != nil
  }

  func start() throws {
    lock.lock()
    defer { lock.unlock() }
    if server != nil {
      // A cable listener that failed on its own, say with its port busy for a moment, gets
      // another try whenever the server is asked to start.
      if cableServer == nil, let identity = try? WifiIdentity.identity() {
        startCableListener(identity)
      }
      return
    }
    let identity = try WifiIdentity.identity()

    let listener = try NWListener(using: Self.parameters(identity))
    listener.newConnectionHandler = { [weak self] connection in self?.accept(connection) }
    listener.stateUpdateHandler = { [weak self, weak listener] state in
      switch state {
      case .ready:
        NSLog("NibWifi: listening on port \(listener?.port?.rawValue ?? 0)")
      case .failed(let error):
        NSLog("NibWifi: the listener failed: \(error)")
        self?.listenerStopped(listener)
      default:
        break
      }
    }
    server = listener
    listener.service = makeService()
    listener.start(queue: nibNetworkQueue)
    startCableListener(identity)
  }

  /// A second listener for the USB cable. The cable is a bonus: if it can't start, Wi-Fi goes on.
  /// Call with the lock held.
  private func startCableListener(_ identity: SecIdentity) {
    guard cableServer == nil else { return }
    do {
      let parameters = try Self.parameters(identity)
      parameters.requiredInterfaceType = .loopback
      // The app goes to the background and comes back, and the port must be there again at once.
      parameters.allowLocalEndpointReuse = true
      let cable = try NWListener(using: parameters, on: NWEndpoint.Port(rawValue: wantedCablePort)!)
      cable.newConnectionHandler = { [weak self] connection in self?.accept(connection) }
      cable.stateUpdateHandler = { [weak self, weak cable] state in
        switch state {
        case .ready:
          NSLog("NibWifi: listening for the USB cable on port \(cable?.port?.rawValue ?? 0)")
        case .failed(let error):
          NSLog("NibWifi: the USB cable listener failed: \(error)")
          self?.cableStopped(cable)
        default:
          break
        }
      }
      cableServer = cable
      cable.start(queue: nibNetworkQueue)
    } catch {
      NSLog("NibWifi: the USB cable listener could not start: \(error)")
    }
  }

  private func cableStopped(_ stopped: NWListener?) {
    lock.lock()
    if cableServer === stopped { cableServer = nil }
    lock.unlock()
  }

  /// TLS 1.3 with this device's identity, and the options of the connections it serves.
  private static func parameters(_ identity: SecIdentity) throws -> NWParameters {
    let tls = NWProtocolTLS.Options()
    let options = tls.securityProtocolOptions
    sec_protocol_options_set_min_tls_protocol_version(options, .TLSv13)
    sec_protocol_options_set_max_tls_protocol_version(options, .TLSv13)
    sec_protocol_options_set_local_identity(options, sec_identity_create(identity)!)
    sec_protocol_options_set_peer_authentication_required(options, true)
    // Lets any computer finish the handshake, which still proves it holds the key of the
    // certificate it presented. Whether to trust that certificate is decided right after, from
    // the first byte it sends, and answered with an explicit status: a computer that isn't
    // trusted gets a clear "no" instead of a connection that just breaks.
    sec_protocol_options_set_verify_block(
      options,
      { _, trust, complete in
        let chain = SecTrustCopyCertificateChain(sec_trust_copy_ref(trust).takeRetainedValue())
        complete(chain.map { CFArrayGetCount($0) == 1 } ?? false)
      }, nibNetworkQueue)

    let tcp = NWProtocolTCP.Options()
    tcp.noDelay = true
    // A Wi-Fi that drops silently would otherwise leave a dead stream looking alive.
    tcp.enableKeepalive = true
    tcp.keepaliveIdle = 5
    tcp.keepaliveInterval = 2
    tcp.keepaliveCount = 3
    return NWParameters(tls: tls, tcp: tcp)
  }

  func stop() {
    closePairingWindow()
    lock.lock()
    let listener = server
    server = nil
    let cable = cableServer
    cableServer = nil
    lock.unlock()
    listener?.cancel()
    cable?.cancel()
    LinkBridge.closeActive()
  }

  private func listenerStopped(_ stopped: NWListener?) {
    lock.lock()
    if server === stopped { server = nil }
    lock.unlock()
  }

  /// Lets one new computer pair during the next two minutes.
  func openPairingWindow() {
    lock.lock()
    windowOpen = true
    windowTimer?.cancel()
    let timer = DispatchWorkItem { [weak self] in self?.closePairingWindow() }
    windowTimer = timer
    lock.unlock()
    DispatchQueue.global().asyncAfter(deadline: .now() + Self.windowLength, execute: timer)
    refreshAdvertisement()
  }

  func closePairingWindow() {
    lock.lock()
    windowTimer?.cancel()
    let wasOpen = windowOpen
    windowOpen = false
    lock.unlock()
    if wasOpen { refreshAdvertisement() }
  }

  /// Announces this device on the local network, only while the app is in the foreground.
  func setAdvertising(_ enabled: Bool) {
    lock.lock()
    advertising = enabled
    lock.unlock()
    refreshAdvertisement()
  }

  private func refreshAdvertisement() {
    lock.lock()
    let listener = server
    let service = makeService()
    lock.unlock()
    listener?.service = service
  }

  /// Enough for a paired computer to recognise this device. The name is only shown while the user
  /// is pairing, so the network doesn't learn it otherwise. Call with the lock held.
  private func makeService() -> NWListener.Service? {
    guard advertising else { return nil }
    var record: [String: Data] = ["id": Data(DeviceDescription.id().utf8)]
    if windowOpen {
      record["pair"] = Data("1".utf8)
      record["name"] = Data(DeviceDescription.name().utf8)
    }
    return NWListener.Service(
      name: "Nib", type: "_nib._tcp", domain: nil, txtRecord: NetService.data(fromTXTRecord: record))
  }

  // MARK: Connections

  private func accept(_ connection: NWConnection) {
    // A stalled handshake must not tie the device up: a few at a time, the rest refused.
    guard let ticket = handshakes.acquire() else {
      connection.cancel()
      return
    }
    let link = BlockingConnection(connection)
    nibThread("NibWifiHandshake") { [self] in
      defer { ticket.release() }
      do {
        try handle(link, ticket: ticket)
      } catch {
        NSLog("NibWifi: connection ended: \(error)")
        link.close()
      }
    }
  }

  private func handle(_ link: BlockingConnection, ticket: HandshakeLimiter.Ticket) throws {
    try link.start(timeout: Self.handshakeTimeout)
    guard let peer = peerCertificate(link.connection) else { throw LinkError("no certificate") }
    let peerHex = WifiIdentity.hex(WifiIdentity.fingerprint(of: peer))
    link.readTimeout = Self.handshakeTimeout
    let first = try link.readExactly(1)[0]
    link.readTimeout = nil
    // The handshake is over and the connection has said what it is for, so it no longer counts
    // against the limit, however long a stream or a pairing then lasts.
    ticket.release()
    switch Purpose(rawValue: first) {
    case .stream: try stream(link, peerHex)
    case .pair: try pair(link, peer, peerHex)
    case .forget: try forgetPeer(link, peerHex)
    case .probe: try probe(link, peerHex)
    case nil: link.close()
    }
  }

  /// The single certificate the computer presented, in DER.
  private func peerCertificate(_ connection: NWConnection) -> Data? {
    guard
      let metadata = connection.metadata(definition: NWProtocolTLS.definition)
        as? NWProtocolTLS.Metadata
    else { return nil }
    var chain: [Data] = []
    sec_protocol_metadata_access_peer_certificate_chain(metadata.securityProtocolMetadata) {
      certificate in
      chain.append(SecCertificateCopyData(sec_certificate_copy_ref(certificate).takeRetainedValue()) as Data)
    }
    return chain.count == 1 ? chain[0] : nil
  }

  /// Tells the computer whether it may go on. Anything but accepted ends the connection.
  @discardableResult
  private func answer(_ link: BlockingConnection, _ status: Answer) throws -> Bool {
    try link.write(Data([status.rawValue]))
    if status != .accepted { link.close() }
    return status == .accepted
  }

  private func stream(_ link: BlockingConnection, _ peerHex: String) throws {
    guard trusted.contains(peerHex) else {
      try answer(link, .refused)
      return
    }
    if LinkBridge.isUp {
      try answer(link, .busy)
      return
    }
    try answer(link, .accepted)
    let bridge = LinkBridge(
      link: link, hello: describe(),
      onClosed: { [weak self] in self?.listener?.onLinkChanged(connected: false) })
    if bridge.start() { listener?.onLinkChanged(connected: true) }
  }

  /// The computer asks whether it is still paired with this device; nothing else happens.
  private func probe(_ link: BlockingConnection, _ peerHex: String) throws {
    try answer(link, trusted.contains(peerHex) ? .accepted : .refused)
    link.close()
  }

  /// A computer we trust says it forgot us, so forget it too. It can only name itself: the
  /// handshake already proved who is asking, and nobody else's entry is touched.
  private func forgetPeer(_ link: BlockingConnection, _ peerHex: String) throws {
    if trusted.contains(peerHex) {
      trusted.remove(peerHex)
      listener?.onPairedChanged()
      try answer(link, .accepted)
    } else {
      try answer(link, .refused)
    }
    link.close()
  }

  private func pair(_ link: BlockingConnection, _ peer: Data, _ peerHex: String) throws {
    // One attempt per window: whoever gets here first uses it up.
    lock.lock()
    let mine = windowOpen
    windowOpen = false
    windowTimer?.cancel()
    lock.unlock()
    guard mine else {
      try answer(link, .refused)
      return
    }
    refreshAdvertisement()
    var success = false
    defer {
      link.close()
      listener?.onPairingEnded(success: success)
    }
    try answer(link, .accepted)
    link.readTimeout = Self.pairingTimeout
    let code = try PairingProtocol.exchange(
      link, pc: WifiIdentity.fingerprint(of: peer), tablet: try WifiIdentity.fingerprint())
    let decision = Decision()
    listener?.onPairingCode(code) { decision.set($0) }
    let accepted = decision.wait(timeout: Self.pairingTimeout - 10)
    if try PairingProtocol.confirm(link, accepted: accepted) {
      try PairingProtocol.sendName(link, DeviceDescription.name())
      trusted.add(peerHex, name: try PairingProtocol.receiveName(link))
      success = true
    }
  }
}

/// The user's answer to the pairing question, waited for by the pairing thread.
private final class Decision {
  private let semaphore = DispatchSemaphore(value: 0)
  private let lock = NSLock()
  private var value: Bool?

  func set(_ answer: Bool) {
    lock.lock()
    let first = value == nil
    if first { value = answer }
    lock.unlock()
    if first { semaphore.signal() }
  }

  /// `false` when nobody answered in time.
  func wait(timeout: TimeInterval) -> Bool {
    _ = semaphore.wait(timeout: .now() + timeout)
    lock.lock()
    defer { lock.unlock() }
    return value ?? false
  }
}
