import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';

/// Shown for as long as the microphone is being sent to the computer: a red pill that folds
/// into the bare icon once [open] goes false.
class MicBadge extends StatelessWidget {
  const MicBadge({super.key, required this.open});

  final bool open;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Semantics(
      label: l10n.micActiveLabel,
      child: Container(
        padding: EdgeInsets.symmetric(horizontal: open ? 12 : 8, vertical: 8),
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
              const Icon(Icons.mic, color: Colors.white, size: 18),
              if (open) ...[
                const SizedBox(width: 6),
                Text(
                  l10n.micActiveLabel,
                  softWrap: false,
                  style: const TextStyle(color: Colors.white, fontSize: 13),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
