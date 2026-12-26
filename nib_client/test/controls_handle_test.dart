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
}
