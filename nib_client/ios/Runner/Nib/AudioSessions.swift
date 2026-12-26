import AVFoundation
import Foundation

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
