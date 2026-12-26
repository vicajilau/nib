import 'modifier_change.dart';

/// Modifiers tapped on the device and held on the computer until the key they go with has been
/// typed: tap Ctrl, then `c`, and Ctrl+C is what the computer gets. Tapping a held one again
/// lets it go without a key.
class StickyModifiers {
  final Set<int> _held = {};

  bool isHeld(int keysym) => _held.contains(keysym);

  bool get isEmpty => _held.isEmpty;

  /// Holds [keysym], or lets it go if it was held. Returns what to tell the computer.
  List<ModifierChange> toggle(int keysym) {
    final down = _held.add(keysym);
    if (!down) _held.remove(keysym);
    return [ModifierChange(keysym, down: down)];
  }

  /// Lets go of everything held, as after a key was typed or the keyboard was put away.
  List<ModifierChange> release() {
    final changes = [
      for (final keysym in _held) ModifierChange(keysym, down: false),
    ];
    _held.clear();
    return changes;
  }
}
