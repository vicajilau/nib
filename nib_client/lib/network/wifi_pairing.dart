import 'dart:async';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// A computer that is trusted for streaming.
class PairedComputer {
  const PairedComputer(this.fingerprint, this.name);

  /// SHA-256 of its certificate, in hex.
  final String fingerprint;

  /// The name it gave when pairing; computers paired by older versions have none.
  final String? name;

  @override
  bool operator ==(Object other) =>
      other is PairedComputer &&
      other.fingerprint == fingerprint &&
      other.name == name;

  @override
  int get hashCode => Object.hash(fingerprint, name);
}

/// How the last pairing attempt ended.
enum PairingResult { paired, failed }

/// Drives pairing a computer over Wi-Fi through the native side.
///
/// The native side owns the keys and the trust list; this only asks it to open the pairing
/// window, relays the six digits the user has to compare with the computer's screen, and lists
/// the computers that are trusted.
class WifiPairing extends ChangeNotifier {
  WifiPairing({MethodChannel? channel})
    : _channel = channel ?? const MethodChannel('dev.victorcarreras.nib/wifi') {
    _channel.setMethodCallHandler(_handleCall);
  }

  /// The native side closes the pairing window after this long.
  static const Duration windowLength = Duration(seconds: 120);

  final MethodChannel _channel;
  Timer? _windowTimer;

  /// Whether this device can do Wi-Fi at all (it needs Android 10 for TLS 1.3).
  bool available = false;

  /// Whether the pairing window is open and waiting for a computer.
  bool waiting = false;

  /// The digits to compare with the computer's screen, while a computer is pairing.
  String? code;

  /// The computers that are trusted.
  List<PairedComputer> computers = const [];

  /// How the last attempt ended, until the next one starts.
  PairingResult? result;

  /// Whether a computer has been linked over Wi-Fi right now.
  bool linked = false;

  Future<void> refresh() async {
    try {
      available = await _channel.invokeMethod<bool>('available') ?? false;
      final list = await _channel.invokeMethod<List<dynamic>>('paired');
      computers = [
        for (final entry in list ?? const [])
          PairedComputer(
            (entry as Map)['fingerprint'] as String,
            entry['name'] as String?,
          ),
      ];
    } on Exception catch (e) {
      debugPrint('Wi-Fi state unavailable: $e');
    }
    notifyListeners();
  }

  Future<void> startPairing() async {
    result = null;
    waiting = true;
    _windowTimer?.cancel();
    _windowTimer = Timer(windowLength, () {
      waiting = false;
      notifyListeners();
    });
    notifyListeners();
    await _channel.invokeMethod('startPairing');
  }

  Future<void> cancelPairing() async {
    _windowTimer?.cancel();
    waiting = false;
    code = null;
    notifyListeners();
    await _channel.invokeMethod('cancelPairing');
  }

  /// The user's answer to "does the computer show this code?".
  Future<void> confirm(bool accepted) async {
    await _channel.invokeMethod('confirmPairing', {'accepted': accepted});
  }

  Future<void> forget(String fingerprint) async {
    await _channel.invokeMethod('forget', {'fingerprint': fingerprint});
    await refresh();
  }

  Future<dynamic> _handleCall(MethodCall call) async {
    switch (call.method) {
      case 'onPairingCode':
        code = (call.arguments as Map)['code'] as String?;
        notifyListeners();
      case 'onPairingEnded':
        _windowTimer?.cancel();
        waiting = false;
        code = null;
        result = (call.arguments as Map)['success'] == true
            ? PairingResult.paired
            : PairingResult.failed;
        await refresh();
      case 'onPairedChanged':
        // A computer told this device to forget it.
        await refresh();
      case 'onLinkChanged':
        linked = (call.arguments as Map)['connected'] == true;
        notifyListeners();
      default:
        debugPrint('Unknown method from the Wi-Fi channel: ${call.method}');
    }
  }

  @override
  void dispose() {
    _windowTimer?.cancel();
    _channel.setMethodCallHandler(null);
    super.dispose();
  }

  /// The digits as shown to the user: `123 456`.
  static String formatCode(String code) =>
      code.length == 6 ? '${code.substring(0, 3)} ${code.substring(3)}' : code;
}
