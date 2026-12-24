import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:flutter/services.dart';

/// A newer version of the app, and where to get it.
class AvailableUpdate {
  const AvailableUpdate(this.version, this.url);

  /// The version, without a leading `v`, e.g. `0.1.2`.
  final String version;

  /// A GitHub address to open in the browser: the app itself, or the release page.
  final String url;
}

/// What the native side knows about the installed app.
class InstalledApp {
  const InstalledApp(this.version, this.installer);

  /// The version name, e.g. `0.1.1`.
  final String version;

  /// The package that installed the app, or null when it was installed by hand.
  final String? installer;
}

/// Tells people about a newer release of the app.
///
/// The app is installed by hand from the releases page, so nothing else would tell them. A store
/// or an updater (F-Droid, Droid-ify, Obtainium, Google Play) does that by itself, so for those
/// installs nothing is checked and nothing is shown. When it does check, it asks GitHub once for
/// the latest release and sends nothing else.
class UpdateChecker {
  UpdateChecker({
    this.channel = const MethodChannel('dev.victorcarreras.nib/app'),
    Future<String> Function(Uri url)? fetch,
  }) : _fetch = fetch ?? _fetchFromGitHub;

  /// The latest release of the project, as the GitHub API describes it.
  static final Uri latestRelease = Uri.parse(
    'https://api.github.com/repos/vicajilau/nib/releases/latest',
  );

  /// Installers that keep the app up to date by themselves.
  static const Set<String> managedInstallers = {
    'com.android.vending',
    'org.fdroid.fdroid',
    'org.fdroid.basic',
    'com.looker.droidify',
    'com.machiav3lli.fdroid',
    'dev.imranr.obtainium',
    'dev.imranr.obtainium.fdroid',
  };

  final MethodChannel channel;
  final Future<String> Function(Uri url) _fetch;

  /// Whether [version] is newer than [current], comparing their dotted numbers. A leading `v` and
  /// anything after a `-` or `+` are ignored; versions that cannot be read are never newer.
  static bool isNewer(String version, String current) {
    final latest = _numbers(version);
    final installed = _numbers(current);
    if (latest == null || installed == null) return false;
    for (var i = 0; i < 3; i++) {
      final a = i < latest.length ? latest[i] : 0;
      final b = i < installed.length ? installed[i] : 0;
      if (a != b) return a > b;
    }
    return false;
  }

  static List<int>? _numbers(String version) {
    var text = version.trim();
    if (text.startsWith('v')) text = text.substring(1);
    text = text.split(RegExp('[-+]')).first;
    final parts = text.split('.');
    if (parts.isEmpty || parts.length > 4) return null;
    final numbers = <int>[];
    for (final part in parts) {
      final number = int.tryParse(part);
      if (number == null || number < 0) return null;
      numbers.add(number);
    }
    return numbers;
  }

  /// Picks the address to offer: the app attached to the release if there is one, which makes the
  /// download a single tap, or else the release page. Only addresses of this project are used.
  static String? pickUrl(Map<String, dynamic> release) {
    const project = 'https://github.com/vicajilau/nib/';
    final assets = release['assets'];
    if (assets is List) {
      for (final asset in assets) {
        if (asset is Map) {
          final url = asset['browser_download_url'];
          if (url is String &&
              url.startsWith(project) &&
              url.endsWith('.apk')) {
            return url;
          }
        }
      }
    }
    final page = release['html_url'];
    return page is String && page.startsWith(project) ? page : null;
  }

  /// The newer release, or null when the app is up to date, was installed by something that
  /// updates it, or the check failed for any reason.
  Future<AvailableUpdate?> check() async {
    // On iOS the App Store or TestFlight keeps the app up to date, and a release asset from
    // GitHub could not be installed anyway.
    if (Platform.isIOS) return null;
    try {
      final info = await channel.invokeMapMethod<String, String?>('info');
      final version = info?['version'];
      if (version == null) return null;
      final installer = info?['installer'];
      if (installer != null && managedInstallers.contains(installer)) {
        return null;
      }
      final release = jsonDecode(await _fetch(latestRelease));
      if (release is! Map<String, dynamic>) return null;
      final tag = release['tag_name'];
      if (tag is! String || !isNewer(tag, version)) return null;
      final url = pickUrl(release);
      if (url == null) return null;
      return AvailableUpdate(tag.startsWith('v') ? tag.substring(1) : tag, url);
    } catch (_) {
      // No network, no answer or an unexpected one: no notice is better than a wrong one.
      return null;
    }
  }

  /// Opens [update] in the browser.
  Future<void> open(AvailableUpdate update) =>
      channel.invokeMethod<void>('openUrl', {'url': update.url});

  static Future<String> _fetchFromGitHub(Uri url) async {
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 5)
      ..userAgent = 'Nib';
    try {
      final request = await client
          .getUrl(url)
          .timeout(const Duration(seconds: 5));
      request.headers.set('Accept', 'application/vnd.github+json');
      final response = await request.close().timeout(
        const Duration(seconds: 10),
      );
      if (response.statusCode != 200) {
        throw HttpException('GitHub answered ${response.statusCode}');
      }
      return await response
          .transform(utf8.decoder)
          .join()
          .timeout(const Duration(seconds: 10));
    } finally {
      client.close(force: true);
    }
  }
}
