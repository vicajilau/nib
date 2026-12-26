/// A newer version of the app, and where to get it.
class AvailableUpdate {
  const AvailableUpdate(this.version, this.url);

  /// The version, without a leading `v`, e.g. `0.1.2`.
  final String version;

  /// A GitHub address to open in the browser: the app itself, or the release page.
  final String url;
}
