import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../../update/available_update.dart';

/// Tells people a newer app exists, while the device waits for the computer.
class UpdateBanner extends StatelessWidget {
  const UpdateBanner({super.key, required this.update, required this.onTap});

  final AvailableUpdate update;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SafeArea(
      child: Material(
        color: const Color(0xFF1C3D6E),
        child: InkWell(
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                const Icon(Icons.system_update, color: Colors.white, size: 20),
                const SizedBox(width: 12),
                Flexible(
                  child: Text(
                    l10n.updateAvailable(update.version),
                    style: const TextStyle(
                      color: Colors.white,
                      fontSize: 14,
                      fontWeight: FontWeight.w500,
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                const Icon(Icons.open_in_new, color: Colors.white70, size: 18),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
