import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';

/// What shows instead of the picture while no stream is on screen: a spinner (or, just after
/// pairing, the confirmation) with a line saying the device waits for the computer, and the
/// button for the Wi-Fi panel when Wi-Fi is available.
class WaitingView extends StatelessWidget {
  const WaitingView({
    super.key,
    required this.pairedNotice,
    required this.wifiAvailable,
    required this.onOpenWifi,
  });

  /// Who was just paired (empty if the computer has no name to show), or null for none.
  final String? pairedNotice;
  final bool wifiAvailable;
  final VoidCallback onOpenWifi;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (pairedNotice != null)
            _PairedNotice(name: pairedNotice!)
          else
            const CircularProgressIndicator(color: Color(0xFF3584E4)),
          const SizedBox(height: 16),
          Text(
            l10n.waitingForHost,
            style: const TextStyle(color: Colors.white70, fontSize: 16),
          ),
          if (wifiAvailable) ...[
            const SizedBox(height: 24),
            OutlinedButton.icon(
              onPressed: onOpenWifi,
              icon: const Icon(Icons.wifi),
              label: Text(l10n.wifiButton),
            ),
          ],
        ],
      ),
    );
  }
}

/// The confirmation shown where the spinner was once a computer has been paired.
class _PairedNotice extends StatelessWidget {
  const _PairedNotice({required this.name});

  /// The computer's name, or empty when there is none to show.
  final String name;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        const Icon(Icons.check_circle, color: Color(0xFF33D17A), size: 56),
        const SizedBox(height: 12),
        Text(
          name.isEmpty ? l10n.wifiPaired : l10n.wifiPairedWith(name),
          textAlign: TextAlign.center,
          style: const TextStyle(
            color: Colors.white,
            fontSize: 20,
            fontWeight: FontWeight.bold,
          ),
        ),
        const SizedBox(height: 4),
        Text(
          l10n.wifiPairedNext,
          textAlign: TextAlign.center,
          style: const TextStyle(color: Colors.white70, fontSize: 15),
        ),
      ],
    );
  }
}
