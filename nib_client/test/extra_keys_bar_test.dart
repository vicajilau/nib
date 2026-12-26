import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nib_client/input/typed_keys.dart';
import 'package:nib_client/ui/extra_keys_bar.dart';

void main() {
  Widget bar({
    required Set<int> held,
    required List<int> modifiers,
    required List<int> keys,
  }) {
    return MaterialApp(
      home: Scaffold(
        body: Align(
          alignment: Alignment.bottomCenter,
          child: ExtraKeysBar(
            isHeld: held.contains,
            onModifier: modifiers.add,
            onKey: keys.add,
          ),
        ),
      ),
    );
  }

  testWidgets('modifiers and keys are reported separately', (tester) async {
    final modifiers = <int>[];
    final keys = <int>[];
    await tester.pumpWidget(bar(held: {}, modifiers: modifiers, keys: keys));

    await tester.tap(find.text('Ctrl'));
    await tester.tap(find.text('Esc'));
    await tester.tap(find.text('\u2190'));
    // The bar scrolls, so the last keys are off screen on a narrow one.
    await tester.scrollUntilVisible(find.text('Del'), 200);
    await tester.tap(find.text('Del'));

    expect(modifiers, [keysymControl]);
    expect(keys, [keysymEscape, keysymLeft, keysymDelete]);
  });

  testWidgets('every modifier can be tapped', (tester) async {
    final modifiers = <int>[];
    await tester.pumpWidget(bar(held: {}, modifiers: modifiers, keys: []));

    for (final label in ['Ctrl', 'Alt', 'Shift', 'Super']) {
      await tester.tap(find.text(label));
    }

    expect(modifiers, [keysymControl, keysymAlt, keysymShift, keysymSuper]);
  });

  testWidgets('a held modifier looks held', (tester) async {
    Color colorOf(String label) {
      final material = tester.widget<Material>(
        find
            .ancestor(of: find.text(label), matching: find.byType(Material))
            .first,
      );
      return material.color!;
    }

    await tester.pumpWidget(
      bar(held: {keysymControl}, modifiers: [], keys: []),
    );

    expect(colorOf('Ctrl'), isNot(colorOf('Alt')));
  });
}
