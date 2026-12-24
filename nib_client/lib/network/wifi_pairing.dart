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

/// The name this device is listed under on the computer.
class DeviceName {
  const DeviceName({required this.name, required this.suggested});

  /// The name in use: the one the person chose, or the suggestion.
  final String name;

  /// The name the app suggests, e.g. the model of the device.
  final String suggested;
}

/// How a request to rename the device ended.
enum RenameResult { saved, empty, tooLong, failed }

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

  /// The name of this device, or null where it can't be changed (the native side then picks it).
  DeviceName? deviceName;

  /// How the last attempt ended, until the next one starts.
  PairingResult? result;

  /// The computer that was just paired, until the next attempt starts. Null if the attempt
  /// failed, or if it paired a computer that was already in the list.
  PairedComputer? justPaired;

  /// Whether a computer has been linked over Wi-Fi right now.
  bool linked = false;

  final _endings = StreamController<PairingResult>.broadcast();

  /// Each time an attempt ends, how it ended. Unlike [result] it is an event: whoever listens
  /// reacts once, and nothing is left behind to be found later by something that opens after.
  Stream<PairingResult> get endings => _endings.stream;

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
    try {
      final entry = await _channel.invokeMapMethod<String, dynamic>(
        'deviceName',
      );
      deviceName = entry == null
          ? null
          : DeviceName(
              name: entry['name'] as String,
              suggested: entry['suggested'] as String,
            );
    } on MissingPluginException {
      // This platform names the device itself.
      deviceName = null;
    } on Exception catch (e) {
      debugPrint('Device name unavailable: $e');
    }
    notifyListeners();
  }

  /// Gives the device a name, or with `null` goes back to the suggested one.
  Future<RenameResult> rename(String? name) async {
    try {
      final answer = await _channel.invokeMethod<String>('setDeviceName', {
        'name': name,
      });
      await refresh();
      return switch (answer) {
        'saved' => RenameResult.saved,
        'empty' => RenameResult.empty,
        'tooLong' => RenameResult.tooLong,
        _ => RenameResult.failed,
      };
    } on Exception catch (e) {
      debugPrint('Could not rename the device: $e');
      return RenameResult.failed;
    }
  }

  Future<void> startPairing() async {
    result = null;
    justPaired = null;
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
        final before = {for (final c in computers) c.fingerprint};
        result = (call.arguments as Map)['success'] == true
            ? PairingResult.paired
            : PairingResult.failed;
        await refresh();
        if (result == PairingResult.paired) {
          justPaired = computers
              .where((c) => !before.contains(c.fingerprint))
              .firstOrNull;
        }
        _endings.add(result!);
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
    _endings.close();
    super.dispose();
  }

  /// The digits as shown to the user: `123 456`.
  static String formatCode(String code) =>
      code.length == 6 ? '${code.substring(0, 3)} ${code.substring(3)}' : code;
}
