import Network
import XCTest

@testable import Runner

/// The native side of Nib: the pairing protocol (with the vectors the Kotlin and Rust tests use),
/// the handshake limiter, the sound helpers, the H.264 parsing, the identity and the trust list.
final class PairingProtocolTests: XCTestCase {
  private func filled(_ value: UInt8, _ length: Int) -> Data { Data(repeating: value, count: length) }

  /// A stream that reads from a script and records what is written.
  private final class Script: ByteStream {
    var input: Data
    var output = Data()
    init(_ input: [UInt8] = []) { self.input = Data(input) }
    func readExactly(_ count: Int) throws -> Data {
      guard input.count >= count else { throw LinkError("the connection ended") }
      defer { input = Data(input.dropFirst(count)) }
      return Data(input.prefix(count))
    }
    func write(_ data: Data) throws { output.append(data) }
  }

  func testTheCodeMatchesTheHostsTestVector() {
    // The same inputs as the host's `code_has_a_fixed_known_value` and the Kotlin test.
    let code = PairingProtocol.code(
      pc: filled(1, 32), tablet: filled(2, 32), noncePc: filled(3, 16), nonceTablet: filled(4, 16))
    XCTAssertEqual(code, "108806")
  }

  func testTheCodeDependsOnEveryInput() {
    func code(_ a: UInt8, _ b: UInt8, _ c: UInt8, _ d: UInt8) -> String {
      PairingProtocol.code(pc: filled(a, 32), tablet: filled(b, 32), noncePc: filled(c, 16), nonceTablet: filled(d, 16))
    }
    let base = code(1, 2, 3, 4)
    XCTAssertNotEqual(base, code(9, 2, 3, 4))
    XCTAssertNotEqual(base, code(1, 9, 3, 4))
    XCTAssertNotEqual(base, code(1, 2, 9, 4))
    XCTAssertNotEqual(base, code(1, 2, 3, 9))
  }

  func testTheCodeHasSixDigitsEvenWhenSmall() {
    for i in 0..<200 {
      let code = PairingProtocol.code(
        pc: filled(UInt8(i), 32), tablet: filled(2, 32), noncePc: filled(3, 16), nonceTablet: filled(4, 16))
      XCTAssertEqual(code.count, 6)
      XCTAssertTrue(code.allSatisfy { $0.isNumber })
    }
  }

  func testTheCommitmentIsTheHashOfTheNonce() {
    // SHA-256("nib-pair-commit" + 16 bytes of 0x01), computed independently in Python.
    XCTAssertEqual(
      WifiIdentity.hex(PairingProtocol.commitment(filled(1, 16))),
      "3d201f32ea71190a3b79ffa0b3eb71f8d235cf90d10fa2b4d36739c923af14a7")
  }

  func testTheExchangeSendsTheCommitmentBeforeItAsksForTheOtherNonce() throws {
    let noncePc = filled(7, 16)
    let stream = Script([0x11, 16] + [UInt8](noncePc))
    let code = try PairingProtocol.exchange(stream, pc: filled(1, 32), tablet: filled(2, 32))
    let out = [UInt8](stream.output)
    XCTAssertEqual(out[0], 0x10)
    XCTAssertEqual(out[1], 32)
    let commit = Data(out[2..<34])
    XCTAssertEqual(out[34], 0x12)
    let nonceTablet = Data(out[36..<52])
    XCTAssertEqual(PairingProtocol.commitment(nonceTablet), commit)
    XCTAssertEqual(
      PairingProtocol.code(pc: filled(1, 32), tablet: filled(2, 32), noncePc: noncePc, nonceTablet: nonceTablet),
      code)
  }

  func testAWrongMessageIsAProtocolViolation() {
    let wrong = Script([0x12, 16] + [UInt8](repeating: 0, count: 16))
    XCTAssertThrowsError(try PairingProtocol.exchange(wrong, pc: filled(1, 32), tablet: filled(2, 32)))
  }

  func testPairingNeedsBothUsersToConfirm() throws {
    func run(_ mine: Bool, _ theirs: UInt8) throws -> Bool {
      try PairingProtocol.confirm(Script([0x13, 1, theirs]), accepted: mine)
    }
    XCTAssertTrue(try run(true, 1))
    XCTAssertFalse(try run(true, 0))
    XCTAssertFalse(try run(false, 1))
    XCTAssertFalse(try run(false, 0))
    XCTAssertThrowsError(try run(true, 7))
  }

  private func named(_ bytes: [UInt8]) -> Script { Script([0x14, UInt8(bytes.count)] + bytes) }

  func testTheComputersNameIsReadAndCleaned() throws {
    XCTAssertEqual(try PairingProtocol.receiveName(named(Array("Study PC".utf8))), "Study PC")
    XCTAssertEqual(try PairingProtocol.receiveName(named(Array("PC\n\u{1b}[31m".utf8))), "PC[31m")
    XCTAssertEqual(try PairingProtocol.receiveName(named(Array("   ".utf8))), "Computer")
  }

  func testANameThatIsTooLongOrOutOfPlaceIsAViolation() {
    XCTAssertThrowsError(try PairingProtocol.receiveName(Script([0x14, 65] + [UInt8](repeating: 120, count: 65))))
    XCTAssertThrowsError(try PairingProtocol.receiveName(Script([0x13, 1, 1])))
  }

  func testTheNameWeSendIsCutOnACharacterBoundary() throws {
    let stream = Script()
    try PairingProtocol.sendName(stream, String(repeating: "é", count: 40))  // 80 bytes
    let out = [UInt8](stream.output)
    XCTAssertEqual(out[0], 0x14)
    XCTAssertEqual(Int(out[1]), 64)
    XCTAssertNotNil(String(data: stream.output.dropFirst(2), encoding: .utf8))
  }
}

final class HandshakeLimiterTests: XCTestCase {
  func testRefusesOnlyWhileTheLimitIsReached() {
    let limiter = HandshakeLimiter(2)
    let first = limiter.acquire()
    XCTAssertNotNil(first)
    XCTAssertNotNil(limiter.acquire())
    XCTAssertNil(limiter.acquire())
    XCTAssertEqual(limiter.inProgress, 2)
    first?.release()
    XCTAssertNotNil(limiter.acquire())
  }

  func testManyConnectionsInSequenceNeverUseUpTheSlots() {
    let limiter = HandshakeLimiter(4)
    for i in 0..<100 {
      let ticket = limiter.acquire()
      XCTAssertNotNil(ticket, "connection \(i) was refused")
      ticket?.release()
    }
    XCTAssertEqual(limiter.inProgress, 0)
  }

  func testReleasingTwiceGivesBackOnlyOneSlot() {
    let limiter = HandshakeLimiter(1)
    let ticket = limiter.acquire()!
    ticket.release()
    ticket.release()
    XCTAssertNotNil(limiter.acquire())
    XCTAssertNil(limiter.acquire())
  }
}

final class SpeakerPlayerTests: XCTestCase {
  func testOnlyWholeFramesAreHandedToTheOutput() {
    XCTAssertEqual(SpeakerPlayer.wholeFrames(3), 0)
    XCTAssertEqual(SpeakerPlayer.wholeFrames(4), 4)
    XCTAssertEqual(SpeakerPlayer.wholeFrames(7), 4)
    XCTAssertEqual(SpeakerPlayer.wholeFrames(16385), 16384)
  }

  func testAShortWaitIsLeftAlone() {
    XCTAssertEqual(SpeakerPlayer.backlogToSkip(0), 0)
    XCTAssertEqual(SpeakerPlayer.backlogToSkip(SpeakerPlayer.maxBacklogBytes), 0)
  }

  func testALongWaitIsCutDownToWhatIsKeptInWholeFrames() {
    let waiting = SpeakerPlayer.maxBacklogBytes + 3 * 4 + 2
    let skip = SpeakerPlayer.backlogToSkip(waiting)
    XCTAssertEqual(skip % SpeakerPlayer.frameBytes, 0)
    XCTAssertGreaterThanOrEqual(waiting - skip, SpeakerPlayer.keepBytes)
    XCTAssertLessThan(waiting - skip, SpeakerPlayer.keepBytes + SpeakerPlayer.frameBytes)
  }

  func testTheKeptSoundIsAFortiethOfASecondAndTheLimitAFifth() {
    XCTAssertEqual(SpeakerPlayer.keepBytes, 7680)
    XCTAssertEqual(SpeakerPlayer.maxBacklogBytes, 38400)
  }
}

final class AnnexBTests: XCTestCase {
  func testUnitsAreSplitAtStartCodesOfBothLengths() {
    let data = Data([0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 4, 5, 6])
    let units = AnnexB.nalUnits(data)
    XCTAssertEqual(units, [Data([0x67, 1, 2]), Data([0x68, 3]), Data([0x65, 4, 5, 6])])
    XCTAssertEqual(units.map { AnnexB.type(of: $0) }, [7, 8, 5])
  }

  func testNothingButNoiseGivesNoUnits() {
    XCTAssertTrue(AnnexB.nalUnits(Data([1, 2, 3])).isEmpty)
    XCTAssertTrue(AnnexB.nalUnits(Data()).isEmpty)
  }

  func testLengthPrefixingUsesFourBigEndianBytes() {
    XCTAssertEqual(
      AnnexB.lengthPrefixed([Data([0x65, 1]), Data([0x41])]),
      Data([0, 0, 0, 2, 0x65, 1, 0, 0, 0, 1, 0x41]))
  }
}

final class IdentityTests: XCTestCase {
  func testTheCertificateIsAValidOneThatKeepsItsFingerprint() throws {
    let der = try WifiIdentity.certificate()
    XCTAssertNotNil(SecCertificateCreateWithData(nil, der as CFData))
    XCTAssertEqual(try WifiIdentity.fingerprint().count, 32)
    XCTAssertEqual(DeviceDescription.id().count, 16)
    XCTAssertEqual(try WifiIdentity.certificate(), der)
    _ = try WifiIdentity.identity()
  }

  func testTheCertificateWeBuildParsesAndNamesNib() throws {
    let der = try SelfSignedCertificate.make(publicKey: Data([4] + [UInt8](repeating: 1, count: 64))) { _ in
      Data([0x30, 0x06, 0x02, 0x01, 1, 0x02, 0x01, 2])
    }
    let certificate = try XCTUnwrap(SecCertificateCreateWithData(nil, der as CFData))
    XCTAssertEqual(SecCertificateCopySubjectSummary(certificate) as String?, "Nib")
  }

  func testTheHelloHasTheKeysTheHostReads() {
    let hello = DeviceDescription.hello()
    for key in ["name=", "tablet=", "width=", "height=", "id="] {
      XCTAssertTrue(hello.contains(key), key)
    }
    XCTAssertTrue(hello.hasSuffix("\n"))
  }
}

final class TrustedComputersTests: XCTestCase {
  private func store() -> TrustedComputers {
    let name = "nib_test_\(UUID().uuidString)"
    return TrustedComputers(defaults: UserDefaults(suiteName: name)!)
  }

  func testAComputerIsRemembered_NamedAndForgotten() {
    let trusted = store()
    trusted.add("aa", name: "Study PC")
    trusted.add("bb", name: nil)
    XCTAssertEqual(trusted.list(), [Computer(fingerprint: "aa", name: "Study PC"), Computer(fingerprint: "bb", name: nil)])
    XCTAssertTrue(trusted.contains("aa"))
    trusted.add("aa", name: "Office|\nPC")
    XCTAssertEqual(trusted.list().first?.name, "OfficePC")
    trusted.remove("aa")
    XCTAssertFalse(trusted.contains("aa"))
    XCTAssertTrue(trusted.contains("bb"))
  }
}

/// The server against a real TLS 1.3 client, which here is the device's own identity playing the
/// computer: the handshake, the peer certificate and the one-byte answers.
final class WifiServerTests: XCTestCase {
  private final class Quiet: WifiServerListener {
    func onPairingCode(_ code: String, decide: @escaping (Bool) -> Void) {}
    func onPairingEnded(success: Bool) {}
    func onLinkChanged(connected: Bool) {}
    func onPairedChanged() {}
  }

  /// The port a listener of `server` is on, once it is ready. A loaded runner can take long to get
  /// one ready, and one that failed is only tried again when the server is asked to start, as the
  /// app does when it comes to the front, so the server is asked again every second.
  private func listeningPort(of server: WifiServer, cable: Bool) throws -> UInt16 {
    let deadline = Date().addingTimeInterval(40)
    var lastTry = Date()
    while Date() < deadline {
      if let port = cable ? server.cableListeningPort : server.port, port != 0 { return port }
      if Date().timeIntervalSince(lastTry) >= 1 {
        try? server.start()
        lastTry = Date()
      }
      Thread.sleep(forTimeInterval: 0.1)
    }
    XCTFail("the \(cable ? "USB cable" : "Wi-Fi") listener was not ready after 40 seconds")
    throw XCTestError(.failureWhileWaiting)
  }

  /// Connects as a computer and sends one purpose byte, and returns the answer.
  /// A listener that was just started may not be ready yet, and a loaded runner can be slow to
  /// finish a handshake, so a connection that doesn't get through is tried again for a while.
  private func ask(port: UInt16, purpose: UInt8) throws -> UInt8 {
    let deadline = Date().addingTimeInterval(40)
    while true {
      do {
        return try askOnce(port: port, purpose: purpose)
      } catch let error as LinkError {
        if Date() >= deadline { throw error }
        Thread.sleep(forTimeInterval: 0.3)
      }
    }
  }

  private func askOnce(port: UInt16, purpose: UInt8) throws -> UInt8 {
    let tls = NWProtocolTLS.Options()
    let options = tls.securityProtocolOptions
    sec_protocol_options_set_min_tls_protocol_version(options, .TLSv13)
    sec_protocol_options_set_local_identity(options, sec_identity_create(try WifiIdentity.identity())!)
    sec_protocol_options_set_verify_block(options, { _, _, complete in complete(true) }, nibNetworkQueue)
    let link = BlockingConnection(
      NWConnection(
        host: "127.0.0.1", port: NWEndpoint.Port(rawValue: port)!,
        using: NWParameters(tls: tls, tcp: NWProtocolTCP.Options())))
    try link.start(timeout: 5)
    defer { link.close() }
    try link.write(Data([purpose]))
    link.readTimeout = 5
    return try link.readExactly(1)[0]
  }

  func testAProbeIsAnsweredByWhetherTheComputerIsTrusted() throws {
    let trusted = TrustedComputers(defaults: UserDefaults(suiteName: "nib_test_\(UUID().uuidString)")!)
    let server = WifiServer(describe: { "" }, listener: Quiet(), trusted: trusted)
    try server.start()
    defer { server.stop() }
    let target = try listeningPort(of: server, cable: false)

    XCTAssertEqual(try ask(port: target, purpose: 4), 0, "an unknown computer is refused")
    trusted.add(WifiIdentity.hex(try WifiIdentity.fingerprint()), name: "Self")
    XCTAssertEqual(try ask(port: target, purpose: 4), 1, "a paired computer is accepted")
    XCTAssertEqual(try ask(port: target, purpose: 2), 0, "pairing needs an open window")
  }

  func testTheUsbCablePortAnswersLikeTheWifiOne() throws {
    let trusted = TrustedComputers(defaults: UserDefaults(suiteName: "nib_test_\(UUID().uuidString)")!)
    let server = WifiServer(
      describe: { "" }, listener: Quiet(), trusted: trusted, cablePort: 0)
    try server.start()
    defer { server.stop() }
    // The cable listener is only reached from the device's own loopback interface, which is
    // where this test connects from, as `usbmuxd` does. The real port is already taken by the
    // app that hosts the tests, so this one asks for any free port.
    let target = try listeningPort(of: server, cable: true)

    XCTAssertEqual(try ask(port: target, purpose: 4), 0, "an unknown computer is refused")
    trusted.add(WifiIdentity.hex(try WifiIdentity.fingerprint()), name: "Self")
    XCTAssertEqual(try ask(port: target, purpose: 4), 1, "a paired computer is accepted")
  }
}

final class DeviceNameTests: XCTestCase {
  private func store() -> UserDefaults { UserDefaults(suiteName: "nib_test_\(UUID().uuidString)")! }

  func testTheSuggestionIsNeverEmpty() {
    XCTAssertFalse(DeviceName.suggestion().isEmpty)
  }

  func testANameIsCleanedAndMustFit() {
    XCTAssertEqual(try? DeviceName.check("  Study\n iPad ").get(), "Study iPad")
    XCTAssertEqual(DeviceName.check("  \t ").failureValue, .empty)
    XCTAssertEqual(DeviceName.check(String(repeating: "é", count: 33)).failureValue, .tooLong)
    XCTAssertNil(DeviceName.check(String(repeating: "é", count: 32)).failureValue)
  }

  func testAChosenNameIsKeptAndDevicesMayShareOne() {
    let defaults = store()
    XCTAssertNil(DeviceName.save("  Office iPad ", defaults: defaults).failureValue)
    XCTAssertEqual(defaults.string(forKey: "device_name"), "Office iPad")
    // Saving the same name again changes nothing and is not an error.
    XCTAssertNil(DeviceName.save("Office iPad", defaults: defaults).failureValue)
    XCTAssertEqual(defaults.string(forKey: "device_name"), "Office iPad")
  }

  func testForgettingTheChosenNameGoesBackToTheSuggestion() {
    let defaults = store()
    DeviceName.save("Office iPad", defaults: defaults)
    DeviceName.save(nil, defaults: defaults)
    XCTAssertNil(defaults.string(forKey: "device_name"))
  }

  func testARefusedNameKeepsTheOldOne() {
    let defaults = store()
    DeviceName.save("Office iPad", defaults: defaults)
    DeviceName.save("", defaults: defaults)
    DeviceName.save(String(repeating: "x", count: 65), defaults: defaults)
    XCTAssertEqual(defaults.string(forKey: "device_name"), "Office iPad")
  }
}

private extension Result {
  var failureValue: Failure? {
    if case .failure(let failure) = self { return failure }
    return nil
  }
}

/// The clipboard port's messages, with the same cases as the host's and the Kotlin tests.
final class ClipboardProtocolTests: XCTestCase {
  private final class Script: ByteStream {
    var input: Data
    init(_ input: Data) { self.input = input }
    func readExactly(_ count: Int) throws -> Data {
      guard input.count >= count else { throw LinkError("the connection ended") }
      defer { input = Data(input.dropFirst(count)) }
      return Data(input.prefix(count))
    }
    func write(_ data: Data) throws {}
  }

  private let png = Data([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3])

  private func text(_ s: String) -> ClipItem { ClipItem(mime: ClipboardProtocol.text, data: Data(s.utf8)) }

  private func raw(_ mime: String, _ data: Data) -> Data {
    var body = Data([1, UInt8(mime.count)])
    body.append(Data(mime.utf8))
    body.append(contentsOf: withUnsafeBytes(of: UInt32(data.count).bigEndian) { Array($0) })
    body.append(data)
    var message = Data()
    message.append(contentsOf: withUnsafeBytes(of: UInt32(body.count).bigEndian) { Array($0) })
    message.append(body)
    return message
  }

  func testACopyComesOutAsItWentIn() throws {
    let clip = Clip(items: [
      text("hello, wörld"), ClipItem(mime: ClipboardProtocol.html, data: Data("<b>hi</b>".utf8)),
      ClipItem(mime: ClipboardProtocol.png, data: png),
    ])
    XCTAssertEqual(try ClipboardProtocol.decode(from: Script(try ClipboardProtocol.encode(clip))), clip)
  }

  func testWhatIsNotWhatItSaysIsRefused() {
    XCTAssertThrowsError(try ClipboardProtocol.decode(from: Script(raw(ClipboardProtocol.text, Data([0xff, 0xfe])))))
    XCTAssertThrowsError(try ClipboardProtocol.decode(from: Script(raw(ClipboardProtocol.png, Data("GIF89a".utf8)))))
    XCTAssertThrowsError(try ClipboardProtocol.decode(from: Script(raw("application/x-evil", Data("x".utf8)))))
  }

  func testOversizedOrRepeatedItemsAreRefused() throws {
    let big = Clip(items: [ClipItem(mime: ClipboardProtocol.text, data: Data(count: ClipboardProtocol.maxClip + 1))])
    XCTAssertThrowsError(try ClipboardProtocol.encode(big))
    let twice = Clip(items: [text("a"), text("b")])
    XCTAssertThrowsError(try ClipboardProtocol.decode(from: Script(try ClipboardProtocol.encode(twice))))
  }
}

/// The vectors in `test-vectors/protocol.txt`, which the host and the Android client check too, so
/// that all of them keep reading and writing the same bytes.
final class SharedVectorsTests: XCTestCase {
  private final class Script: ByteStream {
    var input: Data
    init(_ input: Data) { self.input = input }
    func readExactly(_ count: Int) throws -> Data {
      guard input.count >= count else { throw LinkError("the connection ended") }
      defer { input = Data(input.dropFirst(count)) }
      return Data(input.prefix(count))
    }
    func write(_ data: Data) throws {}
  }

  private func of(_ kind: String) throws -> [[String]] {
    let file = URL(fileURLWithPath: #filePath)
      .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
      .appendingPathComponent("test-vectors/protocol.txt")
    let found = try String(contentsOf: file, encoding: .utf8)
      .split(separator: "\n", omittingEmptySubsequences: true)
      .filter { !$0.hasPrefix("#") }
      .map { $0.split(separator: "\t", omittingEmptySubsequences: false).map(String.init) }
      .filter { $0[0] == kind }
      .map { Array($0.dropFirst()) }
    XCTAssertFalse(found.isEmpty, "no `\(kind)` vectors")
    return found
  }

  private func unhex(_ text: String) -> Data {
    var data = Data()
    var index = text.startIndex
    while index < text.endIndex {
      let next = text.index(index, offsetBy: 2)
      data.append(UInt8(text[index..<next], radix: 16)!)
      index = next
    }
    return data
  }

  func testTheCommitmentsAreTheSame() throws {
    for v in try of("commitment") {
      XCTAssertEqual(WifiIdentity.hex(PairingProtocol.commitment(unhex(v[0]))), v[1])
    }
  }

  func testThePairingCodesAreTheSame() throws {
    for v in try of("pairing-code") {
      XCTAssertEqual(
        PairingProtocol.code(pc: unhex(v[0]), tablet: unhex(v[1]), noncePc: unhex(v[2]), nonceTablet: unhex(v[3])),
        v[4])
    }
  }

  func testTheCopiesReadAsTheirItemsAndWriteBackTheSameBytes() throws {
    for v in try of("clipboard-ok") {
      let wire = unhex(v[0])
      let items = v[1].components(separatedBy: "|").map { (item: String) -> ClipItem in
        let at = item.range(of: "=", options: .backwards)!
        return ClipItem(mime: String(item[..<at.lowerBound]), data: unhex(String(item[at.upperBound...])))
      }
      let clip = try ClipboardProtocol.decode(from: Script(wire))
      XCTAssertEqual(clip, Clip(items: items), v[1])
      XCTAssertEqual(try ClipboardProtocol.encode(clip), wire, v[1])
    }
  }

  func testTheCopiesThatMustBeRefusedAre() throws {
    for v in try of("clipboard-bad") {
      XCTAssertThrowsError(try ClipboardProtocol.decode(from: Script(unhex(v[0]))), v[1])
    }
  }
}
