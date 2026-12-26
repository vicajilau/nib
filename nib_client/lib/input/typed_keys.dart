/// What the keyboard on the device amounts to on the computer: keysyms to type there.
///
/// A keysym names the character itself rather than a key on some layout, so what is typed here
/// comes out the same whatever layout the computer has. The host's `input_injector.rs` accepts
/// exactly what [keysymForCodePoint] produces.
library;

import 'package:flutter/services.dart';

const int keysymBackSpace = 0xff08;
const int keysymTab = 0xff09;
const int keysymReturn = 0xff0d;
const int keysymEscape = 0xff1b;
const int keysymDelete = 0xffff;
const int keysymHome = 0xff50;
const int keysymLeft = 0xff51;
const int keysymUp = 0xff52;
const int keysymRight = 0xff53;
const int keysymDown = 0xff54;
const int keysymPageUp = 0xff55;
const int keysymPageDown = 0xff56;
const int keysymEnd = 0xff57;
const int keysymShift = 0xffe1;
const int keysymControl = 0xffe3;
const int keysymAlt = 0xffe9;
const int keysymSuper = 0xffeb;

/// The character kept at the start of the hidden field the keyboard types into. Deleting it is
/// how a backspace is told apart from nothing at all, since an empty field gives no event.
const String sentinel = '\u200b';

/// The keysym that types [codePoint], or null for what can't be typed (a control character, a
/// surrogate, something past the end of Unicode).
int? keysymForCodePoint(int codePoint) {
  if (codePoint == 0x0a || codePoint == 0x0d) return keysymReturn;
  if (codePoint == 0x09) return keysymTab;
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

/// The keysyms for what the hidden field now holds. The field is put back to just [sentinel]
/// after every change, so anything past it is new text and a missing [sentinel] is a backspace
/// that ate it.
List<int> keysForField(String text) {
  final keys = <int>[];
  if (!text.contains(sentinel)) keys.add(keysymBackSpace);
  for (final codePoint in text.replaceAll(sentinel, '').runes) {
    final keysym = keysymForCodePoint(codePoint);
    if (keysym != null) keys.add(keysym);
  }
  return keys;
}

/// A modifier going down or up on the computer.
class ModifierChange {
  const ModifierChange(this.keysym, {required this.down});

  final int keysym;
  final bool down;

  @override
  bool operator ==(Object other) =>
      other is ModifierChange && other.keysym == keysym && other.down == down;

  @override
  int get hashCode => Object.hash(keysym, down);

  @override
  String toString() => 'ModifierChange(${down ? 'down' : 'up'} $keysym)';
}

/// Where the keys typed on the device go: the computer's end of the link.
abstract interface class KeySink {
  void sendKey(int keysym);
  void sendKeyDown(int keysym);
  void sendKeyUp(int keysym);
}

/// Modifiers tapped on the device and held on the computer until the key they go with has been
/// typed: tap Ctrl, then `c`, and Ctrl+C is what the computer gets. Tapping a held one again
/// lets it go without a key.
class StickyModifiers {
  final Set<int> _held = {};

  bool isHeld(int keysym) => _held.contains(keysym);

  bool get isEmpty => _held.isEmpty;

  /// Holds [keysym], or lets it go if it was held. Returns what to tell the computer.
  List<ModifierChange> toggle(int keysym) {
    final down = _held.add(keysym);
    if (!down) _held.remove(keysym);
    return [ModifierChange(keysym, down: down)];
  }

  /// Lets go of everything held, as after a key was typed or the keyboard was put away.
  List<ModifierChange> release() {
    final changes = [
      for (final keysym in _held) ModifierChange(keysym, down: false),
    ];
    _held.clear();
    return changes;
  }
}

/// The keysym for a key of a hardware keyboard that the text field doesn't take: the ones for
/// moving around, getting out and the function keys. Null for any other key.
int? keysymForSpecialKey(LogicalKeyboardKey key) => _specialKeys[key];

/// The keysym of a hardware modifier, kept held on the computer while it is held here. Shift is
/// left out: the characters it makes arrive already shifted.
int? keysymForModifier(LogicalKeyboardKey key) => _modifierKeys[key];

final Map<LogicalKeyboardKey, int> _specialKeys = {
  LogicalKeyboardKey.escape: keysymEscape,
  LogicalKeyboardKey.tab: keysymTab,
  LogicalKeyboardKey.delete: keysymDelete,
  LogicalKeyboardKey.home: keysymHome,
  LogicalKeyboardKey.end: keysymEnd,
  LogicalKeyboardKey.pageUp: keysymPageUp,
  LogicalKeyboardKey.pageDown: keysymPageDown,
  LogicalKeyboardKey.arrowLeft: keysymLeft,
  LogicalKeyboardKey.arrowUp: keysymUp,
  LogicalKeyboardKey.arrowRight: keysymRight,
  LogicalKeyboardKey.arrowDown: keysymDown,
  for (var i = 0; i < 12; i++) _functionKeys[i]: 0xffbe + i,
};

final List<LogicalKeyboardKey> _functionKeys = [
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

final Map<LogicalKeyboardKey, int> _modifierKeys = {
  LogicalKeyboardKey.controlLeft: keysymControl,
  LogicalKeyboardKey.controlRight: keysymControl,
  LogicalKeyboardKey.altLeft: keysymAlt,
  LogicalKeyboardKey.altRight: keysymAlt,
  LogicalKeyboardKey.metaLeft: keysymSuper,
  LogicalKeyboardKey.metaRight: keysymSuper,
};

/// The character a key makes by itself, lowercase, for a shortcut such as Ctrl+C. Null for a key
/// that isn't a single character.
int? shortcutCodePoint(LogicalKeyboardKey key) {
  final label = key.keyLabel;
  if (label.runes.length != 1) return null;
  return label.toLowerCase().runes.first;
}
