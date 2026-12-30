import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nib_client/ui/decoder/active_badge.dart';

void main() {
  testWidgets('a touch on the badge reaches the screen under it', (
    tester,
  ) async {
    var touches = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: Stack(
          children: [
            Positioned.fill(
              child: Listener(
                behavior: HitTestBehavior.opaque,
                onPointerDown: (_) => touches++,
                child: const SizedBox.expand(),
              ),
            ),
            const Positioned(
              top: 24,
              right: 24,
              child: ActiveBadge(icon: Icons.mic, label: 'Mic', open: false),
            ),
          ],
        ),
      ),
    );

    await tester.tap(find.byType(ActiveBadge), warnIfMissed: false);
    expect(touches, 1);
  });

  testWidgets('the badge still says what it is to a screen reader', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(
      const MaterialApp(
        home: ActiveBadge(icon: Icons.mic, label: 'Microphone on', open: true),
      ),
    );
    expect(find.bySemanticsLabel('Microphone on'), findsOneWidget);
    semantics.dispose();
  });
}
