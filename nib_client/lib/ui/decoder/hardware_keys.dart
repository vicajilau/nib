import 'package:flutter/services.dart';

import '../../input/keysym.dart';
import '../../network/input_socket_client.dart';

/// Passes the keys of a hardware keyboard on to the computer: the ones the hidden text field
/// doesn't take, the shortcuts, and the modifiers, which stay held there while they are down.
class HardwareKeys {
  HardwareKeys({
    required this.socket,
    required this.isConnected,
    required this.isTypingFieldFocused,
  });

  final InputSocketClient socket;

  /// Whether a stream is on screen; keys are only passed on while it is.
  final bool Function() isConnected;

  /// Whether the on-screen keyboard's field is taking the text.
  final bool Function() isTypingFieldFocused;

  /// Modifiers of a hardware keyboard that are down, and so held on the computer.
  final Set<int> _held = {};

  /// Passes on the keys of a hardware keyboard that the text field doesn't take, and the
  /// shortcuts. Returns whether the key was dealt with.
  bool onKey(KeyEvent event) {
    if (!isConnected()) return false;
    final key = event.logicalKey;

    final modifier = Keysym.forModifier(key);
    if (modifier != null) {
      if (event is KeyDownEvent && _held.add(modifier)) {
        socket.sendKeyDown(modifier);
      } else if (event is KeyUpEvent && _held.remove(modifier)) {
        socket.sendKeyUp(modifier);
      }
      return false;
    }
    if (event is KeyUpEvent) return false;

    final keysym = _keysymFor(event);
    if (keysym == null) return false;

    final shift =
        HardwareKeyboard.instance.isShiftPressed &&
        (Keysym.forSpecialKey(key) != null || _held.isNotEmpty);
    if (shift) socket.sendKeyDown(Keysym.shift);
    socket.sendKey(keysym);
    if (shift) socket.sendKeyUp(Keysym.shift);
    return true;
  }

  int? _keysymFor(KeyEvent event) {
    final key = event.logicalKey;
    int? keysym = Keysym.forSpecialKey(key);
    if (keysym == null && _held.isNotEmpty) {
      // A shortcut: the letter is what the key is, not what it would have typed.
      final codePoint = Keysym.shortcutCodePoint(key);
      if (codePoint != null) keysym = Keysym.forCodePoint(codePoint);
    }
    if (keysym == null && !isTypingFieldFocused()) {
      // Typing without the on-screen keyboard: nothing else is taking the text.
      if (key == LogicalKeyboardKey.enter) {
        keysym = Keysym.enter;
      } else if (key == LogicalKeyboardKey.backspace) {
        keysym = Keysym.backSpace;
      } else {
        final character = event.character;
        if (character != null && character.runes.length == 1) {
          keysym = Keysym.forCodePoint(character.runes.first);
        }
      }
    }
    return keysym;
  }

  /// Lets go of the modifiers still held on the computer.
  void releaseAll() {
    for (final keysym in _held) {
      socket.sendKeyUp(keysym);
    }
    _held.clear();
  }
}
