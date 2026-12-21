import 'dart:convert';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/update/update_checker.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('isNewer', () {
    test('compares each number, not the text', () {
      expect(UpdateChecker.isNewer('0.1.2', '0.1.1'), isTrue);
      expect(UpdateChecker.isNewer('0.10.0', '0.9.9'), isTrue);
      expect(UpdateChecker.isNewer('1.0.0', '0.99.99'), isTrue);
      expect(UpdateChecker.isNewer('0.1.1', '0.1.1'), isFalse);
      expect(UpdateChecker.isNewer('0.1.0', '0.1.1'), isFalse);
    });

    test('ignores a leading v, a build number and a suffix', () {
      expect(UpdateChecker.isNewer('v0.2.0', '0.1.1+2'), isTrue);
      expect(UpdateChecker.isNewer('v0.1.1', '0.1.1+2'), isFalse);
      expect(UpdateChecker.isNewer('0.2.0-rc1', '0.1.1'), isTrue);
    });

    test('a missing number counts as zero', () {
      expect(UpdateChecker.isNewer('0.2', '0.1.9'), isTrue);
      expect(UpdateChecker.isNewer('0.1', '0.1.0'), isFalse);
    });

    test('a version that cannot be read is never newer', () {
      expect(UpdateChecker.isNewer('latest', '0.1.1'), isFalse);
      expect(UpdateChecker.isNewer('', '0.1.1'), isFalse);
      expect(UpdateChecker.isNewer('0.2.0', 'nonsense'), isFalse);
    });
  });

  group('pickUrl', () {
    const app =
        'https://github.com/vicajilau/nib/releases/download/v0.2.0/nib-0.2.0.apk';
    const page = 'https://github.com/vicajilau/nib/releases/tag/v0.2.0';

    test('prefers the app attached to the release', () {
      expect(
        UpdateChecker.pickUrl({
          'html_url': page,
          'assets': [
            {
              'browser_download_url':
                  'https://github.com/vicajilau/nib/releases/download/v0.2.0/nib.deb',
            },
            {'browser_download_url': app},
          ],
        }),
        app,
      );
    });

    test('falls back to the release page', () {
      expect(UpdateChecker.pickUrl({'html_url': page, 'assets': []}), page);
    });

    test('never offers an address outside the project', () {
      expect(
        UpdateChecker.pickUrl({
          'html_url': 'https://evil.example/nib',
          'assets': [
            {'browser_download_url': 'https://evil.example/nib.apk'},
          ],
        }),
        isNull,
      );
    });
  });

  group('check', () {
    const channelName = 'dev.victorcarreras.nib/app';

    void answerInfo(String version, String? installer) {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(const MethodChannel(channelName), (
            call,
          ) async {
            if (call.method == 'info') {
              return {'version': version, 'installer': installer};
            }
            return null;
          });
    }

    String release(String tag) => jsonEncode({
      'tag_name': tag,
      'html_url': 'https://github.com/vicajilau/nib/releases/tag/$tag',
      'assets': [],
    });

    tearDown(() {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(const MethodChannel(channelName), null);
    });

    test('reports a newer release', () async {
      answerInfo('0.1.1', null);
      final update = await UpdateChecker(
        fetch: (_) async => release('v0.2.0'),
      ).check();
      expect(update?.version, '0.2.0');
      expect(
        update?.url,
        'https://github.com/vicajilau/nib/releases/tag/v0.2.0',
      );
    });

    test('says nothing when up to date', () async {
      answerInfo('0.2.0', null);
      expect(
        await UpdateChecker(fetch: (_) async => release('v0.2.0')).check(),
        isNull,
      );
    });

    test('does not even ask when a store or updater handles updates', () async {
      for (final installer in UpdateChecker.managedInstallers) {
        answerInfo('0.1.1', installer);
        var asked = false;
        final update = await UpdateChecker(
          fetch: (_) async {
            asked = true;
            return release('v0.2.0');
          },
        ).check();
        expect(update, isNull, reason: installer);
        expect(asked, isFalse, reason: installer);
      }
    });

    test('still asks when installed by the system package installer', () async {
      answerInfo('0.1.1', 'com.google.android.packageinstaller');
      final update = await UpdateChecker(
        fetch: (_) async => release('v0.2.0'),
      ).check();
      expect(update?.version, '0.2.0');
    });

    test(
      'says nothing when there is no network or the answer is odd',
      () async {
        answerInfo('0.1.1', null);
        expect(
          await UpdateChecker(
            fetch: (_) async => throw const SocketLikeError(),
          ).check(),
          isNull,
        );
        expect(
          await UpdateChecker(fetch: (_) async => 'not json').check(),
          isNull,
        );
        expect(await UpdateChecker(fetch: (_) async => '[]').check(), isNull);
        expect(
          await UpdateChecker(fetch: (_) async => '{"tag_name": 5}').check(),
          isNull,
        );
      },
    );
  });
}

class SocketLikeError implements Exception {
  const SocketLikeError();
}
