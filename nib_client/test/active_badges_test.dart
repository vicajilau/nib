import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nib_client/ui/decoder/active_badge.dart';
import 'package:nib_client/ui/decoder/active_badges.dart';

Widget screen({
  required bool docked,
  bool mic = true,
  bool camera = false,
  double dockedCenter = 300,
}) {
  return MaterialApp(
    home: Stack(
      children: [
        ActiveBadges(
          mic: mic,
          camera: camera,
          micOpen: false,
          cameraOpen: false,
          micLabel: 'Microphone on',
          cameraLabel: 'Camera on',
          docked: docked,
          dockedCenter: dockedCenter,
        ),
      ],
    ),
  );
}

void main() {
  const size = Size(800, 600);

  void sizeTheScreen(WidgetTester tester) {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  double opacity(WidgetTester tester) =>
      tester.widget<AnimatedOpacity>(find.byType(AnimatedOpacity)).opacity;

  testWidgets('a new badge is in the top right corner, in full', (
    tester,
  ) async {
    sizeTheScreen(tester);
    await tester.pumpWidget(screen(docked: false));

    final rect = tester.getRect(find.byType(ActiveBadge));
    expect(rect.top, 24);
    expect(rect.right, size.width - 24);
    expect(opacity(tester), 1);
  });

  testWidgets('after a while it flies to the tab, shrinks and fades out', (
    tester,
  ) async {
    sizeTheScreen(tester);
    await tester.pumpWidget(screen(docked: false));
    final before = tester.getRect(find.byType(ActiveBadge));

    await tester.pumpWidget(screen(docked: true));
    await tester.pumpAndSettle();
    final after = tester.getRect(find.byType(ActiveBadge));

    // It ends on the right edge, level with the middle of the tab.
    expect(after.right, closeTo(size.width, 0.5));
    expect(after.center.dy, closeTo(300, 6));
    expect(after.height, lessThan(before.height / 2));
    expect(opacity(tester), 0);
  });

  testWidgets('it does not take touches, in the corner or on the way', (
    tester,
  ) async {
    sizeTheScreen(tester);
    var touches = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: Stack(
          children: [
            Positioned.fill(
              child: Listener(
                behavior: HitTestBehavior.opaque,
                onPointerDown: (_) => touches++,
              ),
            ),
            const ActiveBadges(
              mic: true,
              camera: true,
              micOpen: false,
              cameraOpen: false,
              micLabel: 'Microphone on',
              cameraLabel: 'Camera on',
              docked: false,
              dockedCenter: 300,
            ),
          ],
        ),
      ),
    );
    await tester.tap(find.byType(ActiveBadge).first, warnIfMissed: false);
    expect(touches, 1);
  });

  testWidgets('docked, it is not read out: the tab says it', (tester) async {
    sizeTheScreen(tester);
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(screen(docked: false));
    expect(find.semantics.byLabel('Microphone on'), findsOneWidget);

    await tester.pumpWidget(screen(docked: true));
    await tester.pumpAndSettle();
    expect(find.semantics.byLabel('Microphone on'), findsNothing);
    semantics.dispose();
  });

  testWidgets('it comes back to the corner when the thing turns on again', (
    tester,
  ) async {
    sizeTheScreen(tester);
    await tester.pumpWidget(screen(docked: true));
    await tester.pumpAndSettle();
    await tester.pumpWidget(screen(docked: false));
    await tester.pumpAndSettle();

    final rect = tester.getRect(find.byType(ActiveBadge));
    expect(rect.top, 24);
    expect(rect.right, size.width - 24);
    expect(opacity(tester), 1);
  });

  testWidgets('both badges sit one above the other', (tester) async {
    sizeTheScreen(tester);
    await tester.pumpWidget(screen(docked: false, camera: true));

    final badges = find.byType(ActiveBadge);
    expect(badges, findsNWidgets(2));
    expect(
      tester.getRect(badges.at(0)).bottom,
      lessThan(tester.getRect(badges.at(1)).top),
    );
  });
}
