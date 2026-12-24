import UIKit

/// What the app tells the computer about this device.
enum DeviceDescription {
  /// The name the computer lists: the one the person chose, or the model.
  static func name() -> String {
    DeviceName.current()
  }

  /// The start of the Wi-Fi fingerprint, as announced on the network. It lets the computer see
  /// that two entries are one device; it is not what makes a device trusted.
  static func id() -> String {
    ((try? WifiIdentity.hex(WifiIdentity.fingerprint())) ?? "").prefix(16).description
  }

  /// The hello frame: `key=value` lines read by the host's `parse_hello`. The size is in native
  /// pixels and always landscape, because that is what the host streams.
  static func hello() -> String {
    let (tablet, width, height) = onMain { () -> (Bool, Int, Int) in
      let native = UIScreen.main.nativeBounds.size
      return (
        UIDevice.current.userInterfaceIdiom == .pad,
        Int(max(native.width, native.height)), Int(min(native.width, native.height))
      )
    }
    return "name=\(name())\ntablet=\(tablet ? 1 : 0)\nwidth=\(width)\nheight=\(height)\nid=\(id())\n"
  }

  /// UIKit is only to be asked from the main thread; the link asks from its own.
  static func onMain<T>(_ body: () -> T) -> T {
    Thread.isMainThread ? body() : DispatchQueue.main.sync(execute: body)
  }
}
