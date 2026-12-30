import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nib_client/l10n/app_localizations.dart';
import 'package:nib_client/ui/decoder/controls_handle.dart';

void main() {
  testWidgets(
    'touching the tab, even beside the drawn part of it, brings up the controls',
    (tester) async {
      var taps = 0;
      await tester.pumpWidget(
        MaterialApp(
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: Align(
            alignment: Alignment.centerRight,
            child: ControlsHandle(onTap: () => taps++),
          ),
        ),
      );

      await tester.tap(find.byType(ControlsHandle));
      expect(taps, 1);

      // The drawn tab is 16 wide; the part that takes touches is wider.
      final box = tester.getRect(find.byType(ControlsHandle));
      await tester.tapAt(Offset(box.right - 30, box.center.dy));
      expect(taps, 2);
    },
  );

  testWidgets('a screen reader is told what the tab is for', (tester) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(
      MaterialApp(
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Align(
          alignment: Alignment.centerRight,
          child: ControlsHandle(onTap: () {}),
        ),
      ),
    );

    expect(find.bySemanticsLabel('Show controls'), findsOneWidget);
    semantics.dispose();
  });

  Widget handle({bool mic = false, bool camera = false}) => MaterialApp(
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    home: Align(
      alignment: Alignment.centerRight,
      child: ControlsHandle(onTap: () {}, mic: mic, camera: camera),
    ),
  );

  testWidgets('the tab shows an icon for the microphone and the camera', (
    tester,
  ) async {
    await tester.pumpWidget(handle());
    expect(find.byIcon(Icons.mic), findsNothing);
    expect(find.byIcon(Icons.videocam), findsNothing);
    final plain = tester.getSize(find.byType(ControlsHandle)).height;

    await tester.pumpWidget(handle(mic: true));
    expect(find.byIcon(Icons.mic), findsOneWidget);
    expect(find.byIcon(Icons.videocam), findsNothing);

    await tester.pumpWidget(handle(mic: true, camera: true));
    expect(find.byIcon(Icons.mic), findsOneWidget);
    expect(find.byIcon(Icons.videocam), findsOneWidget);
    // It grows to make room, so that the arrow is still where it was.
    expect(
      tester.getSize(find.byType(ControlsHandle)).height,
      plain + 2 * ControlsHandle.indicatorHeight,
    );
  });

  testWidgets('a screen reader hears what is on along with what the tab is', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(handle(mic: true, camera: true));
    final l10n = AppLocalizations.of(
      tester.element(find.byType(ControlsHandle)),
    )!;
    expect(
      find.semantics.byLabel(
        '${l10n.controlsTooltip}, ${l10n.micActiveLabel}, ${l10n.cameraActiveLabel}',
      ),
      findsOneWidget,
    );
    semantics.dispose();
  });
}
