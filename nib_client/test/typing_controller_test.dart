import 'package:fake_async/fake_async.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/input/keysym.dart';
import 'package:nib_client/ui/decoder/lingering.dart';
import 'package:nib_client/ui/decoder/typing_controller.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:nib_client/input/key_sink.dart';

class _Sink implements KeySink {
  final List<String> sent = [];
  @override
  void sendKey(int keysym) => sent.add('key $keysym');
  @override
  void sendKeyDown(int keysym) => sent.add('down $keysym');
  @override
  void sendKeyUp(int keysym) => sent.add('up $keysym');
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('TypingController', () {
    late _Sink sink;
    late TypingController typing;

    setUp(() {
      SharedPreferences.setMockInitialValues({});
      sink = _Sink();
      typing = TypingController(sink);
    });
    tearDown(() => typing.dispose());

    void type(String added) {
      // What the keyboard does: it adds to the Keysym.sentinel in the field.
      typing.field.value = TextEditingValue(
        text: Keysym.sentinel + added,
        selection: TextSelection.collapsed(offset: 1 + added.length),
      );
    }

    test('what is typed goes to the computer and the field is put back', () {
      type('a');
      expect(sink.sent, ['key ${'a'.codeUnitAt(0)}']);
      expect(typing.field.text, Keysym.sentinel);
    });

    test('a held modifier is let go after the next key', () {
      typing.toggleModifier(Keysym.control);
      expect(typing.isHeld(Keysym.control), isTrue);
      type('c');
      expect(sink.sent, [
        'down ${Keysym.control}',
        'key ${'c'.codeUnitAt(0)}',
        'up ${Keysym.control}',
      ]);
      expect(typing.isHeld(Keysym.control), isFalse);
    });

    test('a modifier tapped twice is let go', () {
      typing.toggleModifier(Keysym.control);
      typing.toggleModifier(Keysym.control);
      expect(sink.sent, ['down ${Keysym.control}', 'up ${Keysym.control}']);
      expect(typing.isHeld(Keysym.control), isFalse);
    });

    test('a key of the extra keys bar is typed with what is held', () {
      typing.toggleModifier(Keysym.alt);
      typing.typeKey(Keysym.tab);
      expect(sink.sent, [
        'down ${Keysym.alt}',
        'key ${Keysym.tab}',
        'up ${Keysym.alt}',
      ]);
    });

    test(
      'the extra keys show unless they were put away, and that is kept',
      () async {
        expect(typing.extraKeysShown, isTrue);
        await typing.toggleExtraKeys();
        expect(typing.extraKeysShown, isFalse);
        final prefs = await SharedPreferences.getInstance();
        expect(prefs.getBool('extra_keys_shown'), isFalse);

        final next = TypingController(_Sink());
        await next.loadExtraKeysShown();
        expect(next.extraKeysShown, isFalse);
        next.dispose();
      },
    );

    test('it says when anything changes', () {
      var changes = 0;
      typing.addListener(() => changes++);
      typing.toggleModifier(Keysym.shift);
      expect(changes, 1);
    });
  });

  group('Lingering', () {
    test('it goes away after its time', () {
      fakeAsync((time) {
        final shown = Lingering()..raise(const Duration(seconds: 3));
        expect(shown.on, isTrue);
        time.elapse(const Duration(seconds: 2));
        expect(shown.on, isTrue);
        time.elapse(const Duration(seconds: 1));
        expect(shown.on, isFalse);
        shown.dispose();
      });
    });

    test('raising it again starts the time over', () {
      fakeAsync((time) {
        final shown = Lingering()..raise(const Duration(seconds: 3));
        time.elapse(const Duration(seconds: 2));
        shown.raise(const Duration(seconds: 3));
        time.elapse(const Duration(seconds: 2));
        expect(shown.on, isTrue);
        time.elapse(const Duration(seconds: 1));
        expect(shown.on, isFalse);
        shown.dispose();
      });
    });

    test('it stays while it is held, and goes once it is not', () {
      fakeAsync((time) {
        var held = true;
        final shown = Lingering()
          ..raise(const Duration(seconds: 3), hold: () => held);
        time.elapse(const Duration(seconds: 10));
        expect(shown.on, isTrue);
        held = false;
        time.elapse(const Duration(seconds: 3));
        expect(shown.on, isFalse);
        shown.dispose();
      });
    });

    test('it can be taken away at once, and says so', () {
      final shown = Lingering()..raise(const Duration(seconds: 3));
      var changes = 0;
      shown.addListener(() => changes++);
      shown.clear();
      expect(shown.on, isFalse);
      expect(changes, 1);
      shown.clear();
      expect(changes, 1);
      shown.dispose();
    });
  });
}
