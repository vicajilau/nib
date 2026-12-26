import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/input/keysym.dart';
import 'package:nib_client/network/input_socket_client.dart';
import 'package:nib_client/input/modifier_change.dart';
import 'package:nib_client/input/sticky_modifiers.dart';

void main() {
  group('Keysym.forCodePoint', () {
    test('ASCII and Latin-1 characters are their own keysyms', () {
      expect(Keysym.forCodePoint(0x61), 0x61); // a
      expect(Keysym.forCodePoint(0x20), 0x20); // space
      expect(Keysym.forCodePoint(0x7e), 0x7e); // ~
      expect(Keysym.forCodePoint(0xf1), 0xf1); // ñ
      expect(Keysym.forCodePoint(0xe9), 0xe9); // é
    });

    test('other characters are Unicode keysyms', () {
      expect(Keysym.forCodePoint(0x20ac), 0x010020ac); // €
      expect(Keysym.forCodePoint(0x4e2d), 0x01004e2d); // 中
      expect(Keysym.forCodePoint(0x1f600), 0x0101f600); // an emoji
    });

    test('Enter and Tab are the keys, not characters', () {
      expect(Keysym.forCodePoint(0x0a), Keysym.enter);
      expect(Keysym.forCodePoint(0x0d), Keysym.enter);
      expect(Keysym.forCodePoint(0x09), Keysym.tab);
    });

    test('what cannot be typed gives nothing', () {
      expect(Keysym.forCodePoint(0x00), isNull);
      expect(Keysym.forCodePoint(0x1b), isNull);
      expect(Keysym.forCodePoint(0x7f), isNull);
      expect(Keysym.forCodePoint(0x85), isNull);
      expect(Keysym.forCodePoint(0xd800), isNull);
      expect(Keysym.forCodePoint(0x110000), isNull);
    });
  });

  group('Keysym.forField', () {
    test('the field put back to just the Keysym.sentinel is nothing new', () {
      expect(Keysym.forField(Keysym.sentinel), isEmpty);
    });

    test('text after the Keysym.sentinel is typed in order', () {
      expect(Keysym.forField('${Keysym.sentinel}ho'), [0x68, 0x6f]);
      expect(Keysym.forField('${Keysym.sentinel}a\n'), [0x61, Keysym.enter]);
    });

    test('a deleted Keysym.sentinel is a backspace', () {
      expect(Keysym.forField(''), [Keysym.backSpace]);
    });

    test('a replaced Keysym.sentinel is a backspace and then the new text', () {
      expect(Keysym.forField('x'), [Keysym.backSpace, 0x78]);
    });

    test('an emoji is one key, not its two UTF-16 halves', () {
      expect(Keysym.forField('${Keysym.sentinel}\u{1F600}'), [0x0101f600]);
    });

    test('characters that cannot be typed are skipped', () {
      expect(Keysym.forField('${Keysym.sentinel}a\u0000b'), [0x61, 0x62]);
    });
  });

  group('StickyModifiers', () {
    test('a tapped modifier is held until released', () {
      final modifiers = StickyModifiers();
      expect(modifiers.toggle(Keysym.control), [
        const ModifierChange(Keysym.control, down: true),
      ]);
      expect(modifiers.isHeld(Keysym.control), isTrue);
      expect(modifiers.isEmpty, isFalse);
      expect(modifiers.release(), [
        const ModifierChange(Keysym.control, down: false),
      ]);
      expect(modifiers.isHeld(Keysym.control), isFalse);
      expect(modifiers.isEmpty, isTrue);
    });

    test('tapping a held modifier again lets it go', () {
      final modifiers = StickyModifiers()..toggle(Keysym.alt);
      expect(modifiers.toggle(Keysym.alt), [
        const ModifierChange(Keysym.alt, down: false),
      ]);
      expect(modifiers.isEmpty, isTrue);
      expect(modifiers.release(), isEmpty);
    });

    test('several can be held at once and are all released together', () {
      final modifiers = StickyModifiers()
        ..toggle(Keysym.control)
        ..toggle(Keysym.shift);
      expect(modifiers.release().map((change) => change.keysym).toSet(), {
        Keysym.control,
        Keysym.shift,
      });
      expect(modifiers.release(), isEmpty);
    });
  });

  group('the key packet', () {
    test('says whether the key was typed, pressed or released', () {
      expect(InputSocketClient.buildKeyPacket(Keysym.control)[1], 0x10);
      expect(
        InputSocketClient.buildKeyPacket(
          Keysym.control,
          eventType: InputSocketClient.keyDown,
        )[1],
        0x11,
      );
      expect(
        InputSocketClient.buildKeyPacket(
          Keysym.control,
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
