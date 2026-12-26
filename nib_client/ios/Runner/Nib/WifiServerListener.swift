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
