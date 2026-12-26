import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/input/typed_keys.dart';
import 'package:nib_client/network/input_socket_client.dart';
import 'package:nib_client/input/modifier_change.dart';
import 'package:nib_client/input/sticky_modifiers.dart';

void main() {
  group('keysymForCodePoint', () {
    test('ASCII and Latin-1 characters are their own keysyms', () {
      expect(keysymForCodePoint(0x61), 0x61); // a
      expect(keysymForCodePoint(0x20), 0x20); // space
      expect(keysymForCodePoint(0x7e), 0x7e); // ~
      expect(keysymForCodePoint(0xf1), 0xf1); // ñ
      expect(keysymForCodePoint(0xe9), 0xe9); // é
    });

    test('other characters are Unicode keysyms', () {
      expect(keysymForCodePoint(0x20ac), 0x010020ac); // €
      expect(keysymForCodePoint(0x4e2d), 0x01004e2d); // 中
      expect(keysymForCodePoint(0x1f600), 0x0101f600); // an emoji
    });

    test('Enter and Tab are the keys, not characters', () {
      expect(keysymForCodePoint(0x0a), keysymReturn);
      expect(keysymForCodePoint(0x0d), keysymReturn);
      expect(keysymForCodePoint(0x09), keysymTab);
    });

    test('what cannot be typed gives nothing', () {
      expect(keysymForCodePoint(0x00), isNull);
      expect(keysymForCodePoint(0x1b), isNull);
      expect(keysymForCodePoint(0x7f), isNull);
      expect(keysymForCodePoint(0x85), isNull);
      expect(keysymForCodePoint(0xd800), isNull);
      expect(keysymForCodePoint(0x110000), isNull);
    });
  });

  group('keysForField', () {
    test('the field put back to just the sentinel is nothing new', () {
      expect(keysForField(sentinel), isEmpty);
    });

    test('text after the sentinel is typed in order', () {
      expect(keysForField('${sentinel}ho'), [0x68, 0x6f]);
      expect(keysForField('${sentinel}a\n'), [0x61, keysymReturn]);
    });

    test('a deleted sentinel is a backspace', () {
      expect(keysForField(''), [keysymBackSpace]);
    });

    test('a replaced sentinel is a backspace and then the new text', () {
      expect(keysForField('x'), [keysymBackSpace, 0x78]);
    });

    test('an emoji is one key, not its two UTF-16 halves', () {
      expect(keysForField('$sentinel\u{1F600}'), [0x0101f600]);
    });

    test('characters that cannot be typed are skipped', () {
      expect(keysForField('${sentinel}a\u0000b'), [0x61, 0x62]);
    });
  });

  group('StickyModifiers', () {
    test('a tapped modifier is held until released', () {
      final modifiers = StickyModifiers();
      expect(modifiers.toggle(keysymControl), [
        const ModifierChange(keysymControl, down: true),
      ]);
      expect(modifiers.isHeld(keysymControl), isTrue);
      expect(modifiers.isEmpty, isFalse);
      expect(modifiers.release(), [
        const ModifierChange(keysymControl, down: false),
      ]);
      expect(modifiers.isHeld(keysymControl), isFalse);
      expect(modifiers.isEmpty, isTrue);
    });

    test('tapping a held modifier again lets it go', () {
      final modifiers = StickyModifiers()..toggle(keysymAlt);
      expect(modifiers.toggle(keysymAlt), [
        const ModifierChange(keysymAlt, down: false),
      ]);
      expect(modifiers.isEmpty, isTrue);
      expect(modifiers.release(), isEmpty);
    });

    test('several can be held at once and are all released together', () {
      final modifiers = StickyModifiers()
        ..toggle(keysymControl)
        ..toggle(keysymShift);
      expect(modifiers.release().map((change) => change.keysym).toSet(), {
        keysymControl,
        keysymShift,
      });
      expect(modifiers.release(), isEmpty);
    });
  });

  group('the key packet', () {
    test('says whether the key was typed, pressed or released', () {
      expect(InputSocketClient.buildKeyPacket(keysymControl)[1], 0x10);
      expect(
        InputSocketClient.buildKeyPacket(
          keysymControl,
          eventType: InputSocketClient.keyDown,
        )[1],
        0x11,
      );
      expect(
        InputSocketClient.buildKeyPacket(
          keysymControl,
          eventType: InputSocketClient.keyUp,
        )[1],
        0x12,
      );
    });

    test('holds the keysym as a whole number the host reads back', () {
      final pkt = InputSocketClient.buildKeyPacket(0x0101f600);
      expect(pkt.length, 20);
      expect(pkt[0], 0x53);
      expect(pkt[1], 0x10);
      expect(pkt.sublist(4, 8), [0x00, 0xf6, 0x01, 0x01]);
      expect(pkt.sublist(8), everyElement(0));
    });
  });
}
