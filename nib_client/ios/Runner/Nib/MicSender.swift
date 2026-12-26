import AVFoundation
import Foundation

/// Sends what this device's microphone hears to the computer, when the person has made it a
/// microphone there.
///
/// It connects to the app's own loopback port, which the link carries to the computer. The
/// computer answers with a single byte when it is listening and closes the connection when it is
/// not, which is the usual case: nothing is recorded until it says so, and recording stops when it
/// closes the connection. What is sent is raw 16-bit mono samples at 48 kHz, matching the host's
/// `mic.rs`.
final class MicSender {
  static let port: UInt16 = 6003
  private static let rate = 48_000.0
  private static let listening: UInt8 = 1
  private static let retry: TimeInterval = 3

  /// Told whether the microphone is being sent to the computer.
  static var onActive: ((Bool) -> Void)?

  private let lock = NSLock()
  private var running = false
  private var connection: BlockingConnection?
  /// The permission is asked for once per link; asking again would only nag.
  private var asked = false

  func start() {
    lock.lock()
    if running {
      lock.unlock()
      return
    }
    running = true
    lock.unlock()
    nibThread("NibMic") { [self] in loop() }
  }

  func stop() {
    lock.lock()
    running = false
    let current = connection
    lock.unlock()
    current?.close()
  }

  private var isRunning: Bool {
    lock.lock()
    defer { lock.unlock() }
    return running
  }

  private func loop() {
    while isRunning {
      sendOnce()
      if !isRunning { break }
      Thread.sleep(forTimeInterval: Self.retry)
    }
  }

  private func sendOnce() {
    let link = BlockingConnection.loopback(port: Self.port)
    do { try link.start(timeout: 2) } catch {
      link.close()
      return
    }
    lock.lock()
    connection = link
    lock.unlock()
    defer {
      link.close()
      lock.lock()
      connection = nil
      lock.unlock()
    }
    do {
      // Closed without a word means the computer isn't listening.
      guard try link.readExactly(1)[0] == Self.listening else { return }
      switch Self.permission() {
      case .granted: break
      case .undetermined:
        if !asked {
          asked = true
          Self.requestPermission()
        }
        return
      case .denied: return
      }
      try record(into: link)
    } catch {
      NSLog("NibMic: connection ended: \(error)")
    }
  }

  /// Records until the computer closes the connection.
  private func record(into link: BlockingConnection) throws {
    try AudioSessions.activate(recording: true)
    let engine = AVAudioEngine()
    let input = engine.inputNode
    let inputFormat = input.outputFormat(forBus: 0)
    guard
      let target = AVAudioFormat(
        commonFormat: .pcmFormatInt16, sampleRate: Self.rate, channels: 1, interleaved: true),
      let converter = AVAudioConverter(from: inputFormat, to: target)
    else { throw LinkError("the microphone has no usable format") }
    input.installTap(onBus: 0, bufferSize: 1024, format: inputFormat) { buffer, _ in
      let capacity = AVAudioFrameCount(Double(buffer.frameLength) * Self.rate / inputFormat.sampleRate) + 16
      guard let out = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: capacity) else { return }
      var supplied = false
      var error: NSError?
      converter.convert(to: out, error: &error) { _, status in
        if supplied {
          status.pointee = .noDataNow
          return nil
        }
        supplied = true
        status.pointee = .haveData
        return buffer
      }
      guard error == nil, out.frameLength > 0, let samples = out.int16ChannelData else { return }
      link.writeWithoutWaiting(Data(bytes: samples[0], count: Int(out.frameLength) * 2))
    }
    try engine.start()
    MicSender.onActive?(true)
    defer {
      input.removeTap(onBus: 0)
      engine.stop()
      MicSender.onActive?(false)
    }
    // Nothing more comes from the computer: this returns when it closes the connection.
    while isRunning, try link.read(maxLength: 64) != nil {}
  }

  /// Whether the person has let the app use the microphone.
  private enum Permission {
    /// They have.
    case granted
    /// They have refused: only the Settings app can change that.
    case denied
    /// They have not been asked yet.
    case undetermined
  }

  private static func permission() -> Permission {
    if #available(iOS 17.0, *) {
      switch AVAudioApplication.shared.recordPermission {
      case .granted: return .granted
      case .denied: return .denied
      default: return .undetermined
      }
    }
    switch AVAudioSession.sharedInstance().recordPermission {
    case .granted: return .granted
    case .denied: return .denied
    default: return .undetermined
    }
  }

  private static func requestPermission() {
    if #available(iOS 17.0, *) {
      AVAudioApplication.requestRecordPermission { _ in }
    } else {
      AVAudioSession.sharedInstance().requestRecordPermission { _ in }
    }
  }
}
