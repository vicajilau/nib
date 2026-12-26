import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:shared_preferences/shared_preferences.dart';

import '../../input/keysym.dart';
import '../../input/key_sink.dart';
import '../../input/modifier_change.dart';
import '../../input/sticky_modifiers.dart';

/// Typing on the device, for the computer: the hidden field the keyboard types into, the
/// modifiers tapped on the extra keys bar, and whether that bar shows.
///
/// The field only ever holds [Keysym.sentinel]: whatever is typed is sent to the computer and the field
/// put back, so there is nothing to keep in step.
class TypingController extends ChangeNotifier {
  TypingController(this._sink) {
    field.selection = const TextSelection.collapsed(offset: 1);
    field.addListener(_onTyped);
    focus.addListener(_onFocusChanged);
  }

  final KeySink _sink;

  final TextEditingController field = TextEditingController(
    text: Keysym.sentinel,
  );
  final FocusNode focus = FocusNode();
  bool _resetting = false;

  /// Modifiers tapped on the extra keys bar, held on the computer until the next key.
  final StickyModifiers _modifiers = StickyModifiers();

  bool _extraKeysShown = true;
  static const String _extraKeysKey = 'extra_keys_shown';

  /// Whether the extra keys bar shows above the keyboard. Kept between runs.
  bool get extraKeysShown => _extraKeysShown;

  bool isHeld(int keysym) => _modifiers.isHeld(keysym);

  void _onFocusChanged() {
    // Putting the keyboard away must not leave Ctrl held on the computer.
    if (!focus.hasFocus) releaseModifiers();
    notifyListeners();
  }

  /// Sends what was just typed to the computer and puts the field back to [Keysym.sentinel].
  void _onTyped() {
    if (_resetting) return;
    final text = field.text;
    if (text == Keysym.sentinel) return;
    final keys = Keysym.forField(text);
    _resetting = true;
    field.value = const TextEditingValue(
      text: Keysym.sentinel,
      selection: TextSelection.collapsed(offset: 1),
    );
    _resetting = false;
    keys.forEach(_sink.sendKey);
    releaseModifiers();
  }

  void _send(List<ModifierChange> changes) {
    for (final change in changes) {
      change.down
          ? _sink.sendKeyDown(change.keysym)
          : _sink.sendKeyUp(change.keysym);
    }
  }

  /// Lets go of the modifiers held on the computer.
  void releaseModifiers() {
    if (_modifiers.isEmpty) return;
    _send(_modifiers.release());
    notifyListeners();
  }

  /// Holds a modifier on the computer, or lets it go if it was held.
  void toggleModifier(int keysym) {
    _send(_modifiers.toggle(keysym));
    notifyListeners();
  }

  /// A key of the extra keys bar, typed with whatever modifiers are held.
  void typeKey(int keysym) {
    _sink.sendKey(keysym);
    releaseModifiers();
  }

  Future<void> loadExtraKeysShown() async {
    final prefs = await SharedPreferences.getInstance();
    final shown = prefs.getBool(_extraKeysKey) ?? true;
    if (shown != _extraKeysShown) {
      _extraKeysShown = shown;
      notifyListeners();
    }
  }

  Future<void> toggleExtraKeys() async {
    _extraKeysShown = !_extraKeysShown;
    notifyListeners();
    final prefs = await SharedPreferences.getInstance();
    await prefs.setBool(_extraKeysKey, _extraKeysShown);
  }

  /// Shows the keyboard to type on the computer, or hides it.
  void toggleKeyboard() {
    if (focus.hasFocus) {
      focus.unfocus();
      SystemChannels.textInput.invokeMethod<void>('TextInput.hide');
    } else {
      focus.requestFocus();
      SystemChannels.textInput.invokeMethod<void>('TextInput.show');
    }
  }

  @override
  void dispose() {
    field.dispose();
    focus.dispose();
    super.dispose();
  }
}
