import 'dart:async';

import 'package:flutter/foundation.dart';

/// Something that is shown for a while and then goes away by itself: the keyboard buttons after a
/// touch, the microphone's label when it turns on.
class Lingering extends ChangeNotifier {
  Timer? _timer;
  bool _on = false;

  /// Whether it is showing.
  bool get on => _on;

  /// Shows it, for [duration] from now. If [hold] says so when the time is up, it stays another
  /// [duration] instead of going.
  void raise(Duration duration, {bool Function()? hold}) {
    _timer?.cancel();
    _set(true);
    _timer = Timer(duration, () {
      if (hold != null && hold()) {
        raise(duration, hold: hold);
      } else {
        _set(false);
      }
    });
  }

  /// Takes it away at once.
  void clear() {
    _timer?.cancel();
    _set(false);
  }

  void _set(bool value) {
    if (_on == value) return;
    _on = value;
    notifyListeners();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }
}
