/// The name this device is listed under on the computer.
class DeviceName {
  const DeviceName({required this.name, required this.suggested});

  /// The name in use: the one the person chose, or the suggestion.
  final String name;

  /// The name the app suggests, e.g. the model of the device.
  final String suggested;
}
