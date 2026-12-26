import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/network/wifi_pairing.dart';
import 'package:nib_client/network/paired_computer.dart';
import 'package:nib_client/network/pairing_result.dart';
import 'package:nib_client/network/rename_result.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  const channel = MethodChannel('test/wifi');
  final calls = <MethodCall>[];
  var available = true;
  Map<String, Object?>? deviceName;
  var renameAnswer = 'saved';
  var paired = <Map<String, String?>>[
    {'fingerprint': 'a' * 64, 'name': 'Study PC'},
  ];

  setUp(() {
    calls.clear();
    available = true;
    deviceName = null;
    renameAnswer = 'saved';
    paired = [
      {'fingerprint': 'a' * 64, 'name': 'Study PC'},
    ];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          calls.add(call);
          switch (call.method) {
            case 'available':
              return available;
            case 'paired':
              return paired;
            case 'deviceName':
              return deviceName;
            case 'setDeviceName':
              return renameAnswer;
          }
          return null;
        });
  });

  /// Delivers a call from the native side, as the platform would.
  Future<void> fromNative(String method, Map<String, Object?> arguments) {
    return TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .handlePlatformMessage(
          channel.name,
          channel.codec.encodeMethodCall(MethodCall(method, arguments)),
          (_) {},
        );
  }

  test('refresh reads availability and the trusted computers', () async {
    final wifi = WifiPairing(channel: channel);
    await wifi.refresh();
    expect(wifi.available, isTrue);
    expect(wifi.computers, [PairedComputer('a' * 64, 'Study PC')]);
  });

  test('a device without Wi-Fi support says so', () async {
    available = false;
    final wifi = WifiPairing(channel: channel);
    await wifi.refresh();
    expect(wifi.available, isFalse);
  });

  test('refresh survives a platform without the channel', () async {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
    final wifi = WifiPairing(channel: channel);
    await wifi.refresh();
    expect(wifi.available, isFalse);
  });

  test(
    'pairing opens the window, shows the code and reports the result',
    () async {
      final wifi = WifiPairing(channel: channel);
      await wifi.startPairing();
      expect(wifi.waiting, isTrue);
      expect(calls.last.method, 'startPairing');

      await fromNative('onPairingCode', {'code': '108806'});
      expect(wifi.code, '108806');

      paired = [
        {'fingerprint': 'a' * 64, 'name': 'Study PC'},
        {'fingerprint': 'b' * 64, 'name': null},
      ];
      await fromNative('onPairingEnded', {'success': true});
      expect(wifi.waiting, isFalse);
      expect(wifi.code, isNull);
      expect(wifi.result, PairingResult.paired);
      expect(wifi.computers.length, 2);
      expect(wifi.computers.last.name, isNull);
    },
  );

  test(
    'the computer that was just paired is told apart from the others',
    () async {
      final wifi = WifiPairing(channel: channel);
      await wifi.refresh();
      final ended = <PairingResult>[];
      wifi.endings.listen(ended.add);

      paired = [
        {'fingerprint': 'a' * 64, 'name': 'Study PC'},
        {'fingerprint': 'c' * 64, 'name': 'Laptop'},
      ];
      await fromNative('onPairingEnded', {'success': true});
      await Future<void>.delayed(Duration.zero);
      expect(wifi.justPaired, PairedComputer('c' * 64, 'Laptop'));
      expect(ended, [PairingResult.paired]);

      await wifi.startPairing();
      expect(wifi.justPaired, isNull, reason: 'a new attempt starts clean');
    },
  );

  test('pairing again a computer already listed names no new one', () async {
    final wifi = WifiPairing(channel: channel);
    await wifi.refresh();
    await fromNative('onPairingEnded', {'success': true});
    expect(wifi.result, PairingResult.paired);
    expect(wifi.justPaired, isNull);
  });

  test('a failed pairing names nobody and is announced once', () async {
    final wifi = WifiPairing(channel: channel);
    final ended = <PairingResult>[];
    wifi.endings.listen(ended.add);
    await fromNative('onPairingEnded', {'success': false});
    await Future<void>.delayed(Duration.zero);
    expect(wifi.justPaired, isNull);
    expect(ended, [PairingResult.failed]);
  });

  test('the list is reloaded when a computer asks to be forgotten', () async {
    final wifi = WifiPairing(channel: channel);
    await wifi.refresh();
    expect(wifi.computers.length, 1);
    paired = [];
    await fromNative('onPairedChanged', {});
    expect(wifi.computers, isEmpty);
  });

  test('a failed pairing is reported as failed', () async {
    final wifi = WifiPairing(channel: channel);
    await wifi.startPairing();
    await fromNative('onPairingEnded', {'success': false});
    expect(wifi.result, PairingResult.failed);
  });

  test('the answer is sent to the device', () async {
    final wifi = WifiPairing(channel: channel);
    await wifi.confirm(true);
    expect(calls.last.method, 'confirmPairing');
    expect(calls.last.arguments, {'accepted': true});
    await wifi.confirm(false);
    expect(calls.last.arguments, {'accepted': false});
  });

  test('forgetting a computer asks the device and reloads the list', () async {
    final wifi = WifiPairing(channel: channel);
    paired = [];
    await wifi.forget('a' * 64);
    expect(
      calls.map((c) => c.method),
      containsAllInOrder(['forget', 'paired']),
    );
    expect(calls.firstWhere((c) => c.method == 'forget').arguments, {
      'fingerprint': 'a' * 64,
    });
    expect(wifi.computers, isEmpty);
  });

  test('cancelling closes the window', () async {
    final wifi = WifiPairing(channel: channel);
    await wifi.startPairing();
    await wifi.cancelPairing();
    expect(wifi.waiting, isFalse);
    expect(calls.last.method, 'cancelPairing');
  });

  test('the code is shown in two groups of three', () {
    expect(WifiPairing.formatCode('108806'), '108 806');
    expect(WifiPairing.formatCode('12'), '12');
  });

  test(
    'the device name is read when the platform lets it be changed',
    () async {
      deviceName = {
        'name': 'Office iPad',
        'suggested': 'iPad Pro 11-inch (M5)',
      };
      final wifi = WifiPairing(channel: channel);
      await wifi.refresh();
      expect(wifi.deviceName?.name, 'Office iPad');
      expect(wifi.deviceName?.suggested, 'iPad Pro 11-inch (M5)');
      wifi.dispose();
    },
  );

  test(
    'a platform that names the device itself has no name to change',
    () async {
      final wifi = WifiPairing(channel: channel);
      await wifi.refresh();
      expect(wifi.deviceName, isNull);
      wifi.dispose();
    },
  );

  test(
    'renaming sends the name, or null for the suggestion, and says how it went',
    () async {
      final wifi = WifiPairing(channel: channel);
      expect(await wifi.rename('Kitchen'), RenameResult.saved);
      expect(calls.lastWhere((c) => c.method == 'setDeviceName').arguments, {
        'name': 'Kitchen',
      });
      await wifi.rename(null);
      expect(calls.lastWhere((c) => c.method == 'setDeviceName').arguments, {
        'name': null,
      });
      renameAnswer = 'tooLong';
      expect(await wifi.rename('x'), RenameResult.tooLong);
      renameAnswer = 'empty';
      expect(await wifi.rename(''), RenameResult.empty);
      wifi.dispose();
    },
  );
}
