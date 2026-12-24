import AVFoundation
import Foundation

/// Plays the computer's sound on this device, when the computer offers it.
///
/// The sound arrives on the app's own loopback port, which the link carries from the computer:
/// raw 16-bit stereo samples at 48 kHz, matching the host's `audio.rs`. The computer only has
/// something to serve while the person has made this device a speaker, so a refused or closed
/// connection is normal and is tried again a little later.
final class SpeakerPlayer {
  static let port: UInt16 = 6002
  static let rate = 48_000
  static let frameBytes = 4
  private static let readBytes = 16 * 1024
  private static let retry: TimeInterval = 3

  /// More than this waiting means the device has fallen behind; 200 ms of sound.
  static let maxBacklogBytes = rate * frameBytes / 5
  /// What is kept when catching up; 40 ms of sound.
  static let keepBytes = rate * frameBytes / 25

  /// How many of `bytes` make whole frames.
  static func wholeFrames(_ bytes: Int) -> Int { bytes - bytes % frameBytes }

  /// How much of `waiting` to throw away, always a whole number of frames.
  static func backlogToSkip(_ waiting: Int) -> Int {
    waiting > maxBacklogBytes ? wholeFrames(waiting - keepBytes) : 0
  }

  private let lock = NSLock()
  private var running = false
  private var connection: BlockingConnection?

  func start() {
    lock.lock()
    if running {
      lock.unlock()
      return
    }
    running = true
    lock.unlock()
    nibThread("NibSpeaker") { [self] in loop() }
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
      playOnce()
      if !isRunning { break }
      Thread.sleep(forTimeInterval: Self.retry)
    }
  }

  private func playOnce() {
    let link = BlockingConnection.loopback(port: Self.port)
    do { try link.start(timeout: 2) } catch {
      link.close()
      return
    }
    lock.lock()
    connection = link
    lock.unlock()
    let output = SpeakerOutput()
    defer {
      output.stop()
      link.close()
      lock.lock()
      connection = nil
      lock.unlock()
    }
    var carried = Data()
    do {
      while isRunning, let data = try link.read(maxLength: Self.readBytes) {
        carried.append(data)
        // The output takes whole frames; what is left of a split one waits for the rest.
        let whole = Self.wholeFrames(carried.count)
        if whole == 0 { continue }
        let samples = carried.prefix(whole)
        carried = Data(carried.dropFirst(whole))
        try output.play(Data(samples))
      }
    } catch {
      NSLog("NibSpeaker: connection ended: \(error)")
    }
  }
}

/// The audio engine behind `SpeakerPlayer`.
private final class SpeakerOutput {
  private let engine = AVAudioEngine()
  private let player = AVAudioPlayerNode()
  private let format = AVAudioFormat(
    standardFormatWithSampleRate: Double(SpeakerPlayer.rate), channels: 2)!
  private let lock = NSLock()
  private var queuedBytes = 0
  private var started = false

  func play(_ samples: Data) throws {
    if !started {
      try AudioSessions.activate(recording: false)
      engine.attach(player)
      engine.connect(player, to: engine.mainMixerNode, format: format)
      try engine.start()
      player.play()
      started = true
    } else if !engine.isRunning {
      try engine.start()
      player.play()
    }
    lock.lock()
    let behind = SpeakerPlayer.backlogToSkip(queuedBytes + samples.count) > 0
    lock.unlock()
    if behind {
      // Caught up by dropping what is queued, so the sound doesn't lag further and further.
      player.reset()
      player.play()
      lock.lock()
      queuedBytes = 0
      lock.unlock()
    }

    let frames = samples.count / SpeakerPlayer.frameBytes
    guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(frames))
    else { return }
    buffer.frameLength = AVAudioFrameCount(frames)
    let left = buffer.floatChannelData![0]
    let right = buffer.floatChannelData![1]
    samples.withUnsafeBytes { raw in
      let pcm = raw.bindMemory(to: Int16.self)
      for i in 0..<frames {
        left[i] = Float(Int16(littleEndian: pcm[2 * i])) / 32768
        right[i] = Float(Int16(littleEndian: pcm[2 * i + 1])) / 32768
      }
    }
    let bytes = samples.count
    lock.lock()
    queuedBytes += bytes
    lock.unlock()
    player.scheduleBuffer(buffer) { [weak self] in
      guard let self else { return }
      self.lock.lock()
      self.queuedBytes = max(0, self.queuedBytes - bytes)
      self.lock.unlock()
    }
  }

  func stop() {
    if started {
      player.stop()
      engine.stop()
    }
  }
}

/// The one audio session of the app, which listening and recording share.
enum AudioSessions {
  private static let lock = NSLock()

  static func activate(recording: Bool) throws {
    lock.lock()
    defer { lock.unlock() }
    let session = AVAudioSession.sharedInstance()
    if recording {
      try session.setCategory(.playAndRecord, mode: .default, options: [.defaultToSpeaker])
    } else if session.category != .playAndRecord {
      try session.setCategory(.playback, mode: .default)
    }
    try session.setActive(true)
  }
}
