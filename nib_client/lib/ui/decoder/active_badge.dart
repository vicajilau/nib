import 'package:material_ui/material_ui.dart';

/// Shown for as long as something of the device is being sent to the computer, the microphone or
/// the camera: a red pill that folds into the bare icon once [open] goes false.
///
/// It only shows. A touch on it belongs to the computer's screen under it, which may have a button
/// there, so the badge lets touches through instead of taking them.
class ActiveBadge extends StatelessWidget {
  const ActiveBadge({
    super.key,
    required this.icon,
    required this.label,
    required this.open,
  });

  final IconData icon;
  final String label;
  final bool open;

  @override
  Widget build(BuildContext context) {
    return Semantics(
      label: label,
      child: ExcludeSemantics(
        child: IgnorePointer(
          child: Container(
            padding: EdgeInsets.symmetric(
              horizontal: open ? 12 : 8,
              vertical: 8,
            ),
            decoration: BoxDecoration(
              color: const Color(0xE6C01C28),
              borderRadius: BorderRadius.circular(20),
            ),
            child: AnimatedSize(
              duration: const Duration(milliseconds: 300),
              curve: Curves.easeInOut,
              alignment: Alignment.centerLeft,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Icon(icon, color: Colors.white, size: 18),
                  if (open) ...[
                    const SizedBox(width: 6),
                    Text(
                      label,
                      softWrap: false,
                      style: const TextStyle(color: Colors.white, fontSize: 13),
                    ),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
