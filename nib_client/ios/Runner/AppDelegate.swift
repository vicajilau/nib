import Flutter
import UIKit

/// Application delegate registering the Flutter engine and its plugins on launch.
@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  /// The native half of Nib: the channels, the Wi-Fi server and the decoder.
  private var nib: NibBridge?

  /// Forwards standard app launch handling to the Flutter engine.
  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  /// Registers all Flutter plugins once the
  /// implicit Flutter engine has been created.
  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    nib = NibBridge(registrar: engineBridge.applicationRegistrar)
  }
}
