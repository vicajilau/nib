# iOS / iPadOS client: plan

Status: the Flutter side (Dart) is shared and already works. What is missing is the native
half that `nib_client/android/.../kotlin/dev/victorcarreras/nib/` provides on Android. Nothing in
`Runner/` besides the Flutter template exists yet.

The host (Rust) needs no change: it already reaches a device over Wi-Fi, discovers it with
mDNS and pairs with it. The iOS app has to speak the same protocol as the Android one.

## What iOS cannot do

- **USB.** Android's accessory mode has no iOS counterpart for a third-party app, so the first
  version is **Wi-Fi only**. (Talking to an iPhone over the cable through `usbmuxd` is possible
  from the computer, but it is a separate project.)

## What to build, and its Android counterpart

| Piece | Android | iOS |
|---|---|---|
| Identity | `WifiIdentity.kt`: P-256 key in the Keystore + self-signed certificate; the SHA-256 of the certificate is the device's identity, and the first 16 hex digits are its `id` | Key in the Keychain (or Secure Enclave) and a self-signed X.509 certificate. Security.framework cannot create one, so use `swift-certificates` or build the DER by hand |
| Server | `WifiServer.kt`: TLS 1.3 server socket, client certificate required, any single certificate let through the handshake and judged right after by fingerprint; one pairing attempt per open window (120 s) | `NWListener` with TLS 1.3 only, `sec_protocol_options_set_peer_authentication_required`, a verify block that keeps the peer certificate. Same first byte (purpose: 1 stream, 2 pair, 3 forget, 4 probe) and same answers (1 accepted, 0 refused, 2 busy) |
| Discovery | NSD, service `_nib._tcp`, TXT `id`, `pair=1` while the window is open, `name` | `NWListener.service` with a TXT record. Needs `NSLocalNetworkUsageDescription` and `NSBonjourServices = [_nib._tcp]` in `Info.plist` |
| Pairing | `PairingProtocol.kt` (commit, nonce, reveal, six-digit code, confirm, names) | Port it byte for byte; the host's `pairing.rs` is the reference |
| Trust list | `TrustedComputers.kt` | Keychain or `UserDefaults`, entries `fingerprint\|name` |
| Link | `LinkBridge.kt`: the multiplexer; serves 127.0.0.1:6000 (video), 6001 (input), 6002 (sound), 6003 (microphone) to the Dart and native code | Same ports and framing, because `lib/network/input_socket_client.dart` connects to 127.0.0.1:6001 on both platforms. Reference: `src/daemon/mux.rs` |
| Hello | `DeviceDescription.kt`: `name`, `tablet`, `width`, `height`, `id` | `UIDevice`/`UIScreen` (native pixels), `UIDevice.userInterfaceIdiom == .pad` |
| Decoder | `MainActivity.kt`: reads length-prefixed H.264 from 6000, `MediaCodec` to a Flutter texture | `VTDecompressionSession`, Annex B to AVCC with the SPS/PPS, output `CVPixelBuffer` through a `FlutterTexture` (`copyPixelBuffer`). Channel `dev.victorcarreras.nib/decoder`: `startDecoding`, `stopDecoding`; calls back `onConnected`, `onDisconnected`, `onMicChanged` |
| Sound | `SpeakerPlayer.kt`, `MicSender.kt` | `AVAudioEngine`; needs `NSMicrophoneUsageDescription` |
| App channel | `info`, `openUrl` | `info` (version; no installer), `openUrl` limited to the project's addresses |
| Screen | `FLAG_KEEP_SCREEN_ON` | `UIApplication.shared.isIdleTimerDisabled = true` |

The channels `dev.victorcarreras.nib/decoder`, `/wifi` (`available`, `startPairing`,
`cancelPairing`, `confirmPairing`, `paired`, `forget`; calls back `onPairingCode`,
`onPairingEnded`, `onPairedChanged`, `onLinkChanged`) and `/app` are the contract. The Dart
files only need changing if something in them assumes Android.

## Order

1. Decoder on its own: a Swift client of 127.0.0.1:6000 fed by a test file, showing in the
   Flutter texture.
2. Identity, TLS listener and Bonjour: the computer lists the device as waiting to be paired.
3. Pairing, with the host's tests as the reference and XCTest vectors shared with the Kotlin
   ones (`PairingProtocolTest`).
4. The multiplexer and the hello: a real stream.
5. Input (already Dart), then sound, then the microphone.
6. CI: `flutter build ios --no-codesign` on a macOS runner, and the XCTest target.
7. README and website: say iOS works, and how to install it.

## What it needs

- A Mac with Xcode 15 or later, and an iPhone or iPad on iOS 15 or later (the simulator has no
  local network in the way a device does, and cannot show the real decoder).
- An Apple ID to sign for the person's own device. Distribution beyond that (TestFlight, the
  App Store) needs a paid developer account and is a decision for later.
