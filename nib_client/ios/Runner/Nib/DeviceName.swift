import Network
import UIKit

/// The name this device is listed under on the computer.
///
/// iOS only gives apps a generic name ("iPad"), so the app suggests the concrete model and lets
/// the person choose another. A chosen name is kept and never replaced by the suggestion.
enum DeviceName {
  /// Why a name the person typed cannot be kept.
  enum Failure: String, Error {
    /// Nothing is left of it once the spaces around it are taken off.
    case empty
    /// It takes more bytes than the computer accepts for a name.
    case tooLong
  }

  private static let key = "device_name"
  private static let maxBytes = 64

  private static var defaults: UserDefaults { UserDefaults(suiteName: "nib_wifi") ?? .standard }

  /// The name the person chose, if they did.
  static func stored() -> String? { defaults.string(forKey: key) }

  /// What the computer lists: the chosen name, or else the suggestion.
  static func current() -> String { stored() ?? suggestion() }

  /// The concrete model, e.g. "iPad Pro 11-inch (M5)", or the generic name when it is a model
  /// this app doesn't know yet.
  static func suggestion() -> String {
    var info = utsname()
    uname(&info)
    var identifier = withUnsafeBytes(of: &info.machine) {
      String(cString: $0.bindMemory(to: CChar.self).baseAddress!)
    }
    // A simulator reports the Mac's architecture; it says which device it plays in the environment.
    if let simulated = ProcessInfo.processInfo.environment["SIMULATOR_MODEL_IDENTIFIER"] {
      identifier = simulated
    }
    return models[identifier] ?? DeviceDescription.onMain { UIDevice.current.model }
  }

  /// Cuts a typed name down to what can be shown: no control characters, no padding.
  static func clean(_ raw: String) -> String {
    String(String.UnicodeScalarView(raw.unicodeScalars.filter {
      !CharacterSet.controlCharacters.contains($0)
    })).trimmingCharacters(in: .whitespaces)
  }

  /// Whether `name` could be used, apart from whether someone else already has it.
  static func check(_ raw: String) -> Result<String, Failure> {
    let name = clean(raw)
    if name.isEmpty { return .failure(.empty) }
    if name.utf8.count > maxBytes { return .failure(.tooLong) }
    return .success(name)
  }

  /// Keeps a chosen name, or forgets it (`nil`) to go back to the suggestion. Two devices with
  /// the same name are fine: the computer tells them apart by the end of their id, as it does for
  /// Android devices, so nothing is compared with other devices. A refused name changes nothing.
  @discardableResult
  static func save(_ raw: String?, defaults: UserDefaults? = nil) -> Result<Void, Failure> {
    let store = defaults ?? Self.defaults
    guard let raw else {
      store.removeObject(forKey: key)
      return .success(())
    }
    switch check(raw) {
    case .failure(let failure):
      return .failure(failure)
    case .success(let name):
      store.set(name, forKey: key)
      return .success(())
    }
  }

  /// Hardware identifiers of the models known today. Anything else keeps the generic name, which
  /// the person can change.
  private static let models: [String: String] = [
    "iPhone14,4": "iPhone 13 mini", "iPhone14,5": "iPhone 13", "iPhone14,2": "iPhone 13 Pro",
    "iPhone14,3": "iPhone 13 Pro Max", "iPhone14,7": "iPhone 14", "iPhone14,8": "iPhone 14 Plus",
    "iPhone15,2": "iPhone 14 Pro", "iPhone15,3": "iPhone 14 Pro Max", "iPhone15,4": "iPhone 15",
    "iPhone15,5": "iPhone 15 Plus", "iPhone16,1": "iPhone 15 Pro", "iPhone16,2": "iPhone 15 Pro Max",
    "iPhone17,3": "iPhone 16", "iPhone17,4": "iPhone 16 Plus", "iPhone17,1": "iPhone 16 Pro",
    "iPhone17,2": "iPhone 16 Pro Max", "iPhone17,5": "iPhone 16e",
    "iPhone18,1": "iPhone 17 Pro", "iPhone18,2": "iPhone 17 Pro Max", "iPhone18,3": "iPhone 17",
    "iPhone18,4": "iPhone Air", "iPhone18,5": "iPhone 17e",
    "iPad13,18": "iPad (10th generation)", "iPad13,19": "iPad (10th generation)",
    "iPad13,1": "iPad Air (4th generation)", "iPad13,2": "iPad Air (4th generation)",
    "iPad13,16": "iPad Air (5th generation)", "iPad13,17": "iPad Air (5th generation)",
    "iPad14,1": "iPad mini (6th generation)", "iPad14,2": "iPad mini (6th generation)",
    "iPad13,4": "iPad Pro 11-inch (3rd generation)", "iPad13,5": "iPad Pro 11-inch (3rd generation)",
    "iPad13,6": "iPad Pro 11-inch (3rd generation)", "iPad13,7": "iPad Pro 11-inch (3rd generation)",
    "iPad13,8": "iPad Pro 12.9-inch (5th generation)", "iPad13,9": "iPad Pro 12.9-inch (5th generation)",
    "iPad13,10": "iPad Pro 12.9-inch (5th generation)", "iPad13,11": "iPad Pro 12.9-inch (5th generation)",
    "iPad14,3": "iPad Pro 11-inch (4th generation)", "iPad14,4": "iPad Pro 11-inch (4th generation)",
    "iPad14,5": "iPad Pro 12.9-inch (6th generation)", "iPad14,6": "iPad Pro 12.9-inch (6th generation)",
    "iPad14,8": "iPad Air 11-inch (M2)", "iPad14,9": "iPad Air 11-inch (M2)",
    "iPad14,10": "iPad Air 13-inch (M2)", "iPad14,11": "iPad Air 13-inch (M2)",
    "iPad15,3": "iPad Air 11-inch (M3)", "iPad15,4": "iPad Air 11-inch (M3)",
    "iPad15,5": "iPad Air 13-inch (M3)", "iPad15,6": "iPad Air 13-inch (M3)",
    "iPad15,7": "iPad (A16)", "iPad15,8": "iPad (A16)",
    "iPad16,8": "iPad Air 11-inch (M4)", "iPad16,9": "iPad Air 11-inch (M4)",
    "iPad16,10": "iPad Air 13-inch (M4)", "iPad16,11": "iPad Air 13-inch (M4)",
    "iPad17,1": "iPad Pro 11-inch (M5)", "iPad17,2": "iPad Pro 11-inch (M5)",
    "iPad17,3": "iPad Pro 13-inch (M5)", "iPad17,4": "iPad Pro 13-inch (M5)",
    "iPad16,1": "iPad mini (A17 Pro)", "iPad16,2": "iPad mini (A17 Pro)",
    "iPad16,3": "iPad Pro 11-inch (M4)", "iPad16,4": "iPad Pro 11-inch (M4)",
    "iPad16,5": "iPad Pro 13-inch (M4)", "iPad16,6": "iPad Pro 13-inch (M4)",
  ]
}
