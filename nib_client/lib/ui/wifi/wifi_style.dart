import 'package:material_ui/material_ui.dart';

/// The look of the Wi-Fi dialogs: dark, like the rest of the app, with the same blue as the
/// icons beside each line.
abstract final class WifiStyle {
  static const Color panel = Color(0xFF2D2D2D);
  static const Color accent = Color(0xFF3584E4);
  static const Color error = Color(0xFFFF7B63);

  /// What a dialog is titled with.
  static const TextStyle title = TextStyle(color: Colors.white);

  /// The names and answers in a dialog.
  static const TextStyle body = TextStyle(color: Colors.white);

  /// Explanations, which come second to what is asked.
  static const TextStyle hint = TextStyle(color: Colors.white70);

  /// What is said when there is nothing to list.
  static const TextStyle empty = TextStyle(color: Colors.white54);

  /// The heading of a part of a dialog.
  static const TextStyle heading = TextStyle(
    color: Colors.white,
    fontWeight: FontWeight.bold,
  );

  /// How wide the dialogs are.
  static const double width = 420;
}
