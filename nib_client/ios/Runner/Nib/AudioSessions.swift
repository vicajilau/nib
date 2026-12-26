import AVFoundation
import Foundation

/// The one audio session of the app, which listening and recording share.
enum AudioSessions {
  private static let lock = NSLock()

  /// Makes the session active, for recording as well as playing when `recording` is set. Once it
  /// can record, a later call that only plays does not take that away.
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
