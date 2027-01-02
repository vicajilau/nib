import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import '../network/input_socket_client.dart';
import 'mouse_gestures.dart';

/// Forwards touch and stylus contacts to the host as they happen. Gestures are recognized
/// by the desktop, which sees a real multitouch screen.
class StylusInputHandler {
  /// Reference to the underlying socket client for transmitting binary packets.
  final InputSocketClient inputSocket;

  /// Maps each Flutter pointer id (which grows forever) to the lowest free finger slot.
  final Map<int, int> _slots = {};

  /// Creates a new `StylusInputHandler` with the specified [inputSocket].
  StylusInputHandler(this.inputSocket) {
    _gestures = MouseGestures(
      touch: _sendTouch,
      click: (x, y) => _clickAt(1, x, y),
      rightClick: (x, y) => _clickAt(3, x, y),
      // The pen's tip is the left button, which is how the computer already takes a drag.
      dragStart: (x, y) => inputSocket.sendStylusEvent('DOWN', x, y, 1),
      dragMove: (x, y) => inputSocket.sendStylusEvent('MOVE', x, y, 1),
      dragEnd: (x, y) => inputSocket.sendStylusEvent('UP', x, y, 0),
      scroll: inputSocket.sendScroll,
    );
  }

  /// The pointer goes to the finger first, and then the button is pressed and released there.
  void _clickAt(int button, double x, double y) {
    inputSocket.sendStylusEvent('MOVE', x, y, 0);
    inputSocket.sendMouseButton(button, down: true);
    inputSocket.sendMouseButton(button, down: false);
  }

  late final MouseGestures _gestures;
  bool _mouseGestures = false;

  /// Whether a long press is a right click and two fingers turn the wheel. Off, every finger is
  /// sent as touch the moment it lands.
  bool get mouseGestures => _mouseGestures;
  set mouseGestures(bool on) {
    if (on == _mouseGestures) return;
    _mouseGestures = on;
    _gestures.cancel();
  }

  /// A finger or the stylus touched the screen.
  void handlePointerDown(PointerDownEvent event, Rect videoBounds) =>
      _forward('DOWN', event, videoBounds);

  /// A contact moved.
  void handlePointerMove(PointerMoveEvent event, Rect videoBounds) =>
      _forward('MOVE', event, videoBounds);

  /// A contact lifted.
  void handlePointerUp(PointerUpEvent event, Rect videoBounds) =>
      _forward('UP', event, videoBounds);

  /// The system took the contact away (palm rejection, system gesture): release it.
  void handlePointerCancel(PointerCancelEvent event, Rect videoBounds) =>
      _forward('UP', event, videoBounds);

  /// A stylus moving above the screen moves the desktop cursor.
  void handlePointerHover(PointerHoverEvent event, Rect videoBounds) {
    if (_isStylus(event)) _forward('MOVE', event, videoBounds);
  }

  bool _isStylus(PointerEvent event) =>
      event.kind == PointerDeviceKind.stylus ||
      event.kind == PointerDeviceKind.invertedStylus;

  void _forward(String action, PointerEvent event, Rect videoBounds) {
    if (videoBounds.width <= 0 || videoBounds.height <= 0) return;

    final double x =
        ((event.localPosition.dx - videoBounds.left) / videoBounds.width).clamp(
          0.0,
          1.0,
        );
    final double y =
        ((event.localPosition.dy - videoBounds.top) / videoBounds.height).clamp(
          0.0,
          1.0,
        );

    if (_isStylus(event)) {
      inputSocket.sendStylusEvent(
        action,
        x,
        y,
        event.pressure.clamp(0.0, 1.0),
        tiltX: event.tilt,
      );
      return;
    }

    if (_mouseGestures) {
      switch (action) {
        case 'DOWN':
          _gestures.down(event.pointer, event.localPosition, x, y);
        case 'MOVE':
          _gestures.move(event.pointer, event.localPosition, x, y);
        default:
          _gestures.up(event.pointer, x, y);
      }
      return;
    }
    _sendTouch(action, event.pointer, x, y);
  }

  /// Sends a finger as touch, in the lowest slot that is free while it is down.
  void _sendTouch(String action, int pointer, double x, double y) {
    if (action == 'DOWN') {
      var slot = 0;
      while (_slots.containsValue(slot)) {
        slot++;
      }
      _slots[pointer] = slot;
    }
    final int? slot = action == 'UP' ? _slots.remove(pointer) : _slots[pointer];
    if (slot != null) inputSocket.sendTouchEvent(action, x, y, slot);
  }
}
