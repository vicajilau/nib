/// What the keyboard on the device amounts to on the computer: keysyms to type there.
///
/// A keysym names the character itself rather than a key on some layout, so what is typed here
/// comes out the same whatever layout the computer has. The host's `input_injector.rs` accepts
/// exactly what [keysymForCodePoint] produces.
library;

const int keysymBackSpace = 0xff08;
const int keysymTab = 0xff09;
const int keysymReturn = 0xff0d;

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
