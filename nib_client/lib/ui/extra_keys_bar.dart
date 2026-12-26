import 'package:material_ui/material_ui.dart';
import '../input/keysym.dart';

/// The keys the on-screen keyboard lacks, in a row above it: the modifiers, which stay held
/// until the key they go with has been typed, and the keys for moving around and getting out.
class ExtraKeysBar extends StatelessWidget {
  const ExtraKeysBar({
    super.key,
    required this.isHeld,
    required this.onModifier,
    required this.onKey,
  });

  /// Whether a modifier is held, to show it so.
  final bool Function(int keysym) isHeld;
  final void Function(int keysym) onModifier;
  final void Function(int keysym) onKey;

  @override
  Widget build(BuildContext context) {
    return Material(
      color: const Color(0xF22D2D2D),
      child: SizedBox(
        height: 48,
        child: ListView(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
          children: [
            _key('Esc', () => onKey(Keysym.escape)),
            _key('Tab', () => onKey(Keysym.tab)),
            _modifier('Ctrl', Keysym.control),
            _modifier('Alt', Keysym.alt),
            _modifier('Shift', Keysym.shift),
            _modifier('Super', Keysym.superKey),
            _key('\u2190', () => onKey(Keysym.left)),
            _key('\u2191', () => onKey(Keysym.up)),
            _key('\u2193', () => onKey(Keysym.down)),
            _key('\u2192', () => onKey(Keysym.right)),
            _key('Home', () => onKey(Keysym.home)),
            _key('End', () => onKey(Keysym.end)),
            _key('PgUp', () => onKey(Keysym.pageUp)),
            _key('PgDn', () => onKey(Keysym.pageDown)),
            _key('Del', () => onKey(Keysym.delete)),
          ],
        ),
      ),
    );
  }

  Widget _modifier(String label, int keysym) =>
      _key(label, () => onModifier(keysym), held: isHeld(keysym));

  Widget _key(String label, VoidCallback onPressed, {bool held = false}) {
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 3),
      child: Material(
        color: held ? const Color(0xFF3584E4) : const Color(0xFF444444),
        borderRadius: BorderRadius.circular(8),
        child: InkWell(
          borderRadius: BorderRadius.circular(8),
          onTap: onPressed,
          child: Container(
            constraints: const BoxConstraints(minWidth: 48),
            alignment: Alignment.center,
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: Text(
              label,
              style: const TextStyle(
                color: Colors.white,
                fontSize: 14,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
