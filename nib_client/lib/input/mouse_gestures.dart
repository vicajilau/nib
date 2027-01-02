import 'dart:async';

import 'package:flutter/services.dart';

/// What the touch screen does when it is asked to act like a mouse: a tap is a click (so two
/// are a double click), a long press that is let go is a right click and one that is dragged
/// selects (the button is held while the finger moves), and two fingers moving together turn the
/// wheel. A finger that drags is touch, as it always is, only that it is held back until it is
/// known which of these it is.
///
/// The cost is that a finger is not sent to the computer the moment it lands: a tap goes when the
/// finger lifts, and a drag when it has moved a few millimetres. With the gestures off none of
/// this runs.
class MouseGestures {
  MouseGestures({
    required this.touch,
    required this.click,
    required this.rightClick,
    required this.dragStart,
    required this.dragMove,
    required this.dragEnd,
    required this.scroll,
    this.longPress = const Duration(milliseconds: 500),
    this.slop = 18,
  });

  /// Sends a contact as touch, as it would go without the gestures: the action (`DOWN`, `MOVE`
  /// or `UP`), the pointer and where, from 0 to 1 on each side.
  final void Function(String action, int pointer, double x, double y) touch;

  /// Clicks the left button where the finger tapped, from 0 to 1 on each side. A tap is a click, so
  /// that two quick taps are a double click, which selects a word, and three a line, as with a
  /// mouse: the computer counts the clicks of one device, which touch taps would not give it.
  final void Function(double x, double y) click;

  /// Right-clicks where the finger is, from 0 to 1 on each side.
  final void Function(double x, double y) rightClick;

  /// A press that was held and then dragged: the left button goes down where the finger landed,
  /// follows it, and comes up where it lifts, which is what selects text.
  final void Function(double x, double y) dragStart;
  final void Function(double x, double y) dragMove;
  final void Function(double x, double y) dragEnd;

  /// Turns the wheel by this many pixels, positive going down.
  final void Function(double dx, double dy) scroll;

  /// How long a finger has to stay still to be a long press.
  final Duration longPress;

  /// How far a finger can move, in pixels, and still be still.
  final double slop;

  final Map<int, _Finger> _held = {};
  final Set<int> _down = {};
  _Mode _mode = _Mode.idle;
  Timer? _timer;
  Offset _centre = Offset.zero;
  double _lastX = 0;
  double _lastY = 0;

  /// A finger landed at [at] (pixels), which is ([x], [y]) of the picture.
  void down(int pointer, Offset at, double x, double y) {
    _down.add(pointer);
    switch (_mode) {
      case _Mode.idle:
        _held[pointer] = _Finger(at, x, y);
        _mode = _Mode.undecided;
        _timer = Timer(longPress, () => _pressed(pointer));
      case _Mode.undecided:
        // A second finger: this is the wheel, not a press.
        _timer?.cancel();
        _held[pointer] = _Finger(at, x, y);
        _mode = _Mode.wheel;
        _centre = _middle();
      case _Mode.moving:
        touch('DOWN', pointer, x, y);
      case _Mode.wheel:
      case _Mode.pressed:
      case _Mode.selecting:
      case _Mode.spent:
        break;
    }
  }

  /// A finger moved to [at] (pixels), which is ([x], [y]) of the picture.
  void move(int pointer, Offset at, double x, double y) {
    _lastX = x;
    _lastY = y;
    switch (_mode) {
      case _Mode.undecided:
        final finger = _held[pointer];
        if (finger == null || (at - finger.start).distance <= slop) return;
        // It is a drag: the finger is sent from where it landed, and from now on as it is.
        _timer?.cancel();
        _held.remove(pointer);
        _mode = _Mode.moving;
        touch('DOWN', pointer, finger.x, finger.y);
        touch('MOVE', pointer, x, y);
      case _Mode.wheel:
        final finger = _held[pointer];
        if (finger == null) return;
        finger.at = at;
        final now = _middle();
        final step = now - _centre;
        _centre = now;
        // The content follows the fingers, so the wheel goes the other way.
        if (step != Offset.zero) scroll(-step.dx, -step.dy);
      case _Mode.moving:
        if (!_held.containsKey(pointer)) touch('MOVE', pointer, x, y);
      case _Mode.pressed:
        final finger = _held[pointer];
        if (finger == null || (at - finger.start).distance <= slop) return;
        // It is held and dragged: the button goes down where the finger landed.
        _mode = _Mode.selecting;
        dragStart(finger.x, finger.y);
        dragMove(x, y);
      case _Mode.selecting:
        dragMove(x, y);
      case _Mode.idle:
      case _Mode.spent:
        break;
    }
  }

  /// A finger lifted, or the system took it away.
  void up(int pointer, double x, double y) {
    _down.remove(pointer);
    switch (_mode) {
      case _Mode.undecided:
        // A tap: it is a click, sent now.
        _timer?.cancel();
        final finger = _held.remove(pointer);
        if (finger != null) click(finger.x, finger.y);
      case _Mode.moving:
        touch('UP', pointer, x, y);
      case _Mode.pressed:
        // Held and let go without moving: the right click.
        final finger = _held[pointer];
        if (finger != null) rightClick(finger.x, finger.y);
      case _Mode.selecting:
        dragEnd(x, y);
      case _Mode.wheel:
        _held.remove(pointer);
        // What is left of the two fingers is no longer a gesture.
        _mode = _Mode.spent;
      case _Mode.idle:
      case _Mode.spent:
        break;
    }
    if (_down.isEmpty) _reset();
  }

  /// Forgets everything held, for when the gestures are turned off.
  void cancel() {
    for (final pointer in _down.toList()) {
      if (_mode == _Mode.moving) touch('UP', pointer, 0, 0);
    }
    if (_mode == _Mode.selecting) dragEnd(_lastX, _lastY);
    _down.clear();
    _reset();
  }

  void _pressed(int pointer) {
    final finger = _held[pointer];
    if (_mode != _Mode.undecided || finger == null) return;
    _mode = _Mode.pressed;
    HapticFeedback.mediumImpact();
  }

  Offset _middle() {
    var sum = Offset.zero;
    for (final finger in _held.values) {
      sum += finger.at;
    }
    return sum / _held.length.toDouble();
  }

  void _reset() {
    _timer?.cancel();
    _held.clear();
    _mode = _Mode.idle;
  }
}

/// Where in a gesture the fingers are.
enum _Mode {
  /// Nothing on the screen.
  idle,

  /// One finger, held back until it moves or lifts or has stayed long enough.
  undecided,

  /// Plain touch: what is on the screen is sent as it happens.
  moving,

  /// Two fingers turning the wheel.
  wheel,

  /// One finger held long enough: let go it is a right click, moved it is a selection.
  pressed,

  /// The held finger is moving with the left button down.
  selecting,

  /// A gesture that is over (a wheel with a finger lifted): the rest of the fingers do nothing
  /// until all are up.
  spent,
}

class _Finger {
  _Finger(this.start, this.x, this.y) : at = start;

  final Offset start;
  final double x;
  final double y;
  Offset at;
}
