import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../../network/wifi_pairing.dart';
import 'wifi_style.dart';

/// The part of the Wi-Fi dialog that pairs a computer: a button to start, the wait while the
/// computer is being found with a way to give up, and what to say if the last try failed.
class PairControl extends StatelessWidget {
  const PairControl({
    super.key,
    required this.wifi,
    required this.failed,
    required this.onStart,
  });

  final WifiPairing wifi;

  /// Whether the last attempt made from the dialog failed.
  final bool failed;

  /// Called when the person starts pairing.
  final VoidCallback onStart;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (wifi.waiting)
          Row(
            children: [
              const SizedBox(
                width: 18,
                height: 18,
                child: CircularProgressIndicator(strokeWidth: 2),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Text(l10n.wifiWaitingForComputer, style: WifiStyle.body),
              ),
              TextButton(
                onPressed: wifi.cancelPairing,
                child: Text(l10n.wifiPairCancel),
              ),
            ],
          )
        else
          FilledButton.icon(
            onPressed: onStart,
            icon: const Icon(Icons.wifi),
            label: Text(l10n.wifiPairStart),
          ),
        if (failed && !wifi.waiting) ...[
          const SizedBox(height: 12),
          Row(
            children: [
              const Icon(Icons.error_outline, color: WifiStyle.error, size: 20),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  l10n.wifiPairFailed,
                  style: const TextStyle(color: WifiStyle.error),
                ),
              ),
            ],
          ),
        ],
      ],
    );
  }
}
