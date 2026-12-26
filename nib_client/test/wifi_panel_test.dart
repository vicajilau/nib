import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nib_client/l10n/app_localizations.dart';
import 'package:nib_client/network/wifi_pairing.dart';
import 'package:nib_client/ui/wifi_panel.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const channel = MethodChannel('test/wifi-panel');

  setUp(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          switch (call.method) {
            case 'available':
              return true;
            case 'paired':
              return [
                {'fingerprint': 'a' * 64, 'name': 'Study PC'},
                {'fingerprint': 'b' * 64, 'name': null},
              ];
          }
          return null;
        });
  });

  Future<(WifiPairing, ValueNotifier<bool>)> open(WidgetTester tester) async {
    final wifi = WifiPairing(channel: channel);
    await wifi.refresh();
    final streaming = ValueNotifier(false);
    await tester.pumpWidget(
      MaterialApp(
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        locale: const Locale('en'),
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () =>
                WifiPanel.show(context, wifi, streaming: streaming),
            child: const Text('open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('open'));
    await tester.pumpAndSettle();
    return (wifi, streaming);
  }

  testWidgets('lists paired computers by name, or by fingerprint if unnamed', (
    tester,
  ) async {
    await open(tester);
    expect(find.text('Study PC'), findsOneWidget);
    expect(find.text('Computer bbbbbbbb'), findsOneWidget);
  });

  testWidgets('stays open while nothing is streaming', (tester) async {
    await open(tester);
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Connect over Wi-Fi'), findsOneWidget);
  });

  testWidgets('closes itself when a stream starts', (tester) async {
    final (_, streaming) = await open(tester);
    expect(find.text('Connect over Wi-Fi'), findsOneWidget);
    streaming.value = true;
    await tester.pumpAndSettle();
    expect(find.text('Connect over Wi-Fi'), findsNothing);
  });

  Future<void> pairingEnds(bool success) {
    return TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .handlePlatformMessage(
          channel.name,
          channel.codec.encodeMethodCall(
            MethodCall('onPairingEnded', {'success': success}),
          ),
          (_) {},
        );
  }

  testWidgets('closes itself once a computer is paired', (tester) async {
    await open(tester);
    expect(find.text('Connect over Wi-Fi'), findsOneWidget);
    await tester.runAsync(() => pairingEnds(true));
    await tester.pumpAndSettle();
    expect(find.text('Connect over Wi-Fi'), findsNothing);
  });

  testWidgets('a failed pairing is said in the panel, which stays open', (
    tester,
  ) async {
    await open(tester);
    await tester.runAsync(() => pairingEnds(false));
    await tester.pumpAndSettle();
    expect(find.text('Connect over Wi-Fi'), findsOneWidget);
    expect(find.text('Pairing was not completed'), findsOneWidget);

    // Trying again clears it.
    await tester.tap(find.text('Pair a computer'));
    await tester.pump();
    expect(find.text('Pairing was not completed'), findsNothing);

    // Leave no pairing window open behind the test.
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
  });

  testWidgets('the Close button still closes it', (tester) async {
    await open(tester);
    await tester.tap(find.text('Close'));
    await tester.pumpAndSettle();
    expect(find.text('Connect over Wi-Fi'), findsNothing);
  });

  testWidgets('forgetting asks first and only forgets once confirmed', (
    tester,
  ) async {
    final forgotten = <String>[];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          if (call.method == 'available') return true;
          if (call.method == 'paired') {
            return [
              {'fingerprint': 'a' * 64, 'name': 'Study PC'},
            ];
          }
          if (call.method == 'forget') forgotten.add('x');
          return null;
        });
    await open(tester);

    await tester.tap(find.text('Forget'));
    await tester.pumpAndSettle();
    expect(find.text('Forget Study PC?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(forgotten, isEmpty);

    await tester.tap(find.text('Forget'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Forget').last);
    await tester.pumpAndSettle();
    expect(forgotten, hasLength(1));
  });
}
