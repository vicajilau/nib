/// What the keyboard on the device amounts to on the computer: keysyms to type there.
///
/// A keysym names the character itself rather than a key on some layout, so what is typed here
/// comes out the same whatever layout the computer has. The host's `input_injector.rs` accepts
/// exactly what [Keysym.forCodePoint] produces.
library;

import 'package:flutter/services.dart';

/// The keysyms the keyboard of the device types on the computer, and the way to find them.
abstract final class Keysym {
  static const int backSpace = 0xff08;
  static const int tab = 0xff09;
  static const int enter = 0xff0d;
  static const int escape = 0xff1b;
  static const int delete = 0xffff;
  static const int home = 0xff50;
  static const int left = 0xff51;
  static const int up = 0xff52;
  static const int right = 0xff53;
  static const int down = 0xff54;
  static const int pageUp = 0xff55;
  static const int pageDown = 0xff56;
  static const int end = 0xff57;
  static const int shift = 0xffe1;
  static const int control = 0xffe3;
  static const int alt = 0xffe9;
  static const int superKey = 0xffeb;

  /// The character kept at the start of the hidden field the keyboard types into. Deleting it is
  /// how a backspace is told apart from nothing at all, since an empty field gives no event.
  static const String sentinel = '\u200b';

  /// The keysym that types [codePoint], or null for what can't be typed (a control character, a
  /// surrogate, something past the end of Unicode).
  static int? forCodePoint(int codePoint) {
    if (codePoint == 0x0a || codePoint == 0x0d) return Keysym.enter;
    if (codePoint == 0x09) return Keysym.tab;
    // Latin-1 characters are numbered as themselves.
    if ((codePoint >= 0x20 && codePoint <= 0x7e) ||
        (codePoint >= 0xa0 && codePoint <= 0xff)) {
      return codePoint;
    }
    final isSurrogate = codePoint >= 0xd800 && codePoint <= 0xdfff;
    if (codePoint > 0xff && codePoint <= 0x10ffff && !isSurrogate) {
      return 0x01000000 + codePoint;
    }
    return null;
  }

  /// The keysyms for what the hidden field now holds. The field is put back to just [Keysym.sentinel]
  /// after every change, so anything past it is new text and a missing [Keysym.sentinel] is a backspace
  /// that ate it.
  static List<int> forField(String text) {
    final keys = <int>[];
    if (!text.contains(Keysym.sentinel)) keys.add(Keysym.backSpace);
    for (final codePoint in text.replaceAll(Keysym.sentinel, '').runes) {
      final keysym = Keysym.forCodePoint(codePoint);
      if (keysym != null) keys.add(keysym);
    }
    return keys;
  }

  /// The keysym for a key of a hardware keyboard that the text field doesn't take: the ones for
  /// moving around, getting out and the function keys. Null for any other key.
  static int? forSpecialKey(LogicalKeyboardKey key) => _specialKeys[key];

  /// The keysym of a hardware modifier, kept held on the computer while it is held here. Shift is
  /// left out: the characters it makes arrive already shifted.
  static int? forModifier(LogicalKeyboardKey key) => _modifierKeys[key];

  static final Map<LogicalKeyboardKey, int> _specialKeys = {
    LogicalKeyboardKey.escape: Keysym.escape,
    LogicalKeyboardKey.tab: Keysym.tab,
    LogicalKeyboardKey.delete: Keysym.delete,
    LogicalKeyboardKey.home: Keysym.home,
    LogicalKeyboardKey.end: Keysym.end,
    LogicalKeyboardKey.pageUp: Keysym.pageUp,
    LogicalKeyboardKey.pageDown: Keysym.pageDown,
    LogicalKeyboardKey.arrowLeft: Keysym.left,
    LogicalKeyboardKey.arrowUp: Keysym.up,
    LogicalKeyboardKey.arrowRight: Keysym.right,
    LogicalKeyboardKey.arrowDown: Keysym.down,
    for (var i = 0; i < 12; i++) _functionKeys[i]: 0xffbe + i,
  };

  static final List<LogicalKeyboardKey> _functionKeys = [
    LogicalKeyboardKey.f1,
    LogicalKeyboardKey.f2,
    LogicalKeyboardKey.f3,
    LogicalKeyboardKey.f4,
    LogicalKeyboardKey.f5,
    LogicalKeyboardKey.f6,
    LogicalKeyboardKey.f7,
    LogicalKeyboardKey.f8,
    LogicalKeyboardKey.f9,
    LogicalKeyboardKey.f10,
    LogicalKeyboardKey.f11,
    LogicalKeyboardKey.f12,
  ];

  static final Map<LogicalKeyboardKey, int> _modifierKeys = {
    LogicalKeyboardKey.controlLeft: Keysym.control,
    LogicalKeyboardKey.controlRight: Keysym.control,
    LogicalKeyboardKey.altLeft: Keysym.alt,
    LogicalKeyboardKey.altRight: Keysym.alt,
    LogicalKeyboardKey.metaLeft: Keysym.superKey,
    LogicalKeyboardKey.metaRight: Keysym.superKey,
  };

  /// The character a key makes by itself, lowercase, for a shortcut such as Ctrl+C. Null for a key
  /// that isn't a single character.
  static int? shortcutCodePoint(LogicalKeyboardKey key) {
    final label = key.keyLabel;
    if (label.runes.length != 1) return null;
    return label.toLowerCase().runes.first;
  }
}
