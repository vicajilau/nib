/// What the native side knows about the installed app.
class InstalledApp {
  const InstalledApp(this.version, this.installer);

  /// The version name, e.g. `0.1.1`.
  final String version;

  /// The package that installed the app, or null when it was installed by hand.
  final String? installer;
}
