import Flutter
import UIKit

/// Wires the native half of Nib to Flutter: the `decoder`, `wifi` and `app` method channels,
/// which are the same contract the Android `MainActivity` implements, and the app lifecycle.
final class NibBridge: NSObject, WifiServerListener {
  private static let projectUrl = "https://github.com/vicajilau/nib/"

  private let textures: FlutterTextureRegistry
  private let decoderChannel: FlutterMethodChannel
  private let wifiChannel: FlutterMethodChannel
  private let appChannel: FlutterMethodChannel
  private var decoder: VideoDecoder?
  private var server: WifiServer?
  private var wifiAvailable = false
  /// Answers the pairing question the user is looking at, if there is one.
  private var pairingDecision: ((Bool) -> Void)?

  init(registrar: FlutterBaseRegistrar) {
    textures = registrar.textures()
    let messenger = registrar.messenger()
    decoderChannel = FlutterMethodChannel(name: "dev.victorcarreras.nib/decoder", binaryMessenger: messenger)
    wifiChannel = FlutterMethodChannel(name: "dev.victorcarreras.nib/wifi", binaryMessenger: messenger)
    appChannel = FlutterMethodChannel(name: "dev.victorcarreras.nib/app", binaryMessenger: messenger)
    super.init()

    // A second display must not time out, whether it is streaming or waiting for the host.
    UIApplication.shared.isIdleTimerDisabled = true
    MicSender.onActive = { [weak self] active in
      DispatchQueue.main.async { self?.decoderChannel.invokeMethod("onMicChanged", arguments: ["active": active]) }
    }
    decoderChannel.setMethodCallHandler { [weak self] call, result in self?.decoder(call, result) }
    wifiChannel.setMethodCallHandler { [weak self] call, result in self?.wifi(call, result) }
    appChannel.setMethodCallHandler { [weak self] call, result in self?.app(call, result) }

    server = WifiServer(describe: { DeviceDescription.hello() }, listener: self)
    startServer()
    let center = NotificationCenter.default
    center.addObserver(self, selector: #selector(didBecomeActive), name: UIApplication.didBecomeActiveNotification, object: nil)
    center.addObserver(self, selector: #selector(willResignActive), name: UIApplication.willResignActiveNotification, object: nil)
    center.addObserver(self, selector: #selector(didEnterBackground), name: UIApplication.didEnterBackgroundNotification, object: nil)
  }

  // MARK: Lifecycle

  private func startServer() {
    do {
      try server?.start()
      wifiAvailable = true
    } catch {
      NSLog("Nib: Wi-Fi is unavailable: \(error)")
      wifiAvailable = false
    }
  }

  @objc private func didBecomeActive() {
    // iOS takes the listener away while the app is in the background; bring it back.
    if server?.isRunning == false { startServer() }
    server?.setAdvertising(true)
  }

  /// Off the network when the app isn't in front, and no pairing left open behind it.
  @objc private func willResignActive() {
    server?.closePairingWindow()
    server?.setAdvertising(false)
  }

  /// The system suspends sockets in the background, so the link is closed deliberately.
  @objc private func didEnterBackground() {
    server?.stop()
  }

  // MARK: WifiServerListener

  func onPairingCode(_ code: String, decide: @escaping (Bool) -> Void) {
    DispatchQueue.main.async {
      self.pairingDecision = decide
      self.wifiChannel.invokeMethod("onPairingCode", arguments: ["code": code])
    }
  }

  func onPairingEnded(success: Bool) {
    DispatchQueue.main.async {
      self.pairingDecision = nil
      self.wifiChannel.invokeMethod("onPairingEnded", arguments: ["success": success])
    }
  }

  func onPairedChanged() {
    DispatchQueue.main.async { self.wifiChannel.invokeMethod("onPairedChanged", arguments: nil) }
  }

  func onLinkChanged(connected: Bool) {
    DispatchQueue.main.async { self.wifiChannel.invokeMethod("onLinkChanged", arguments: ["connected": connected]) }
  }

  // MARK: Channels

  private func decoder(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    switch call.method {
    case "startDecoding":
      // The size Dart passes is for Android's codec; here the stream says how big it is.
      let port = (call.arguments as? [String: Any])?["port"] as? Int ?? 6000
      decoder?.stop()
      let next = VideoDecoder(
        textures: textures, port: UInt16(port),
        onConnected: { [weak self] in self?.decoderChannel.invokeMethod("onConnected", arguments: nil) },
        onDisconnected: { [weak self] in self?.decoderChannel.invokeMethod("onDisconnected", arguments: nil) })
      decoder = next
      result(next.start())
    case "stopDecoding":
      decoder?.stop()
      decoder = nil
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private func wifi(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    switch call.method {
    case "available":
      result(wifiAvailable)
    case "startPairing":
      server?.openPairingWindow()
      result(nil)
    case "cancelPairing":
      server?.closePairingWindow()
      result(nil)
    case "confirmPairing":
      let accepted = (call.arguments as? [String: Any])?["accepted"] as? Bool == true
      pairingDecision?(accepted)
      pairingDecision = nil
      result(nil)
    case "paired":
      result(
        (server?.pairedComputers() ?? []).map {
          ["fingerprint": $0.fingerprint, "name": $0.name as Any]
        })
    case "deviceName":
      result([
        "name": DeviceName.current(), "suggested": DeviceName.suggestion(),
        "custom": DeviceName.stored() != nil,
      ])
    case "setDeviceName":
      let name = (call.arguments as? [String: Any])?["name"] as? String
      switch DeviceName.save(name) {
      case .success: result("saved")
      case .failure(let failure): result(failure.rawValue)
      }
    case "forget":
      if let fingerprint = (call.arguments as? [String: Any])?["fingerprint"] as? String {
        server?.forget(fingerprint)
      }
      result(nil)
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private func app(_ call: FlutterMethodCall, _ result: @escaping FlutterResult) {
    switch call.method {
    case "info":
      // There is no installer to name: the App Store or TestFlight updates the app by itself.
      result([
        "version": Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as Any,
        "installer": NSNull(),
      ])
    case "openUrl":
      // Only this project's own addresses, whatever Dart asks for.
      guard let url = (call.arguments as? [String: Any])?["url"] as? String,
        url.hasPrefix(Self.projectUrl), let target = URL(string: url)
      else {
        result(FlutterError(code: "bad_url", message: "Not an address of the project", details: nil))
        return
      }
      UIApplication.shared.open(target) { opened in
        result(opened ? nil : FlutterError(code: "no_browser", message: "No app can open the address", details: nil))
      }
    default:
      result(FlutterMethodNotImplemented)
    }
  }
}
