import Foundation
import Network
import Security

/// What the Wi-Fi server tells the app: pairing progress, the link, and the paired list.
protocol WifiServerListener: AnyObject {
  /// A computer is pairing: ask the user whether this code matches the one it shows.
  func onPairingCode(_ code: String, decide: @escaping (Bool) -> Void)
  /// The pairing attempt finished, whether the computer is now trusted or not.
  func onPairingEnded(success: Bool)
  /// A computer connected to stream, or the connection it had ended.
  func onLinkChanged(connected: Bool)
  /// The list of paired computers changed without the user doing it here.
  func onPairedChanged()
}
