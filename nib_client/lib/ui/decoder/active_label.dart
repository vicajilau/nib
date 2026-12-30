import 'lingering.dart';

/// The label of something that can be on, such as the microphone or the camera: open for a few
/// seconds when it turns on, then folded into the bare icon, and gone when it turns off.
class ActiveLabel extends Lingering {
  ActiveLabel({this.shownFor = const Duration(seconds: 4)});

  /// How long the label stays open after the thing turns on.
  final Duration shownFor;

  bool _wasActive = false;

  /// Tells it whether the thing is on now. Only a change does anything, so it can be told on every
  /// update of the decoder.
  void follow(bool active) {
    if (active == _wasActive) return;
    _wasActive = active;
    if (active) {
      raise(shownFor);
    } else {
      clear();
    }
  }
}
