import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../../network/paired_computer.dart';
import 'wifi_style.dart';

/// What a computer is called on screen: its name, or the start of its fingerprint if it has none.
String computerLabel(AppLocalizations l10n, PairedComputer computer) =>
    computer.name ??
    l10n.wifiComputerName(computer.fingerprint.substring(0, 8));

/// The computers this device trusts, each with a way to forget it.
class PairedComputers extends StatelessWidget {
  const PairedComputers({
    super.key,
    required this.computers,
    required this.onForget,
  });

  final List<PairedComputer> computers;

  /// Called when the person asks to forget one.
  final void Function(PairedComputer computer) onForget;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(l10n.wifiPairedComputers, style: WifiStyle.heading),
        const SizedBox(height: 8),
        if (computers.isEmpty)
          Text(l10n.wifiNoComputers, style: WifiStyle.empty)
        else
          for (final computer in computers)
            Row(
              children: [
                const Icon(Icons.computer, color: WifiStyle.accent),
                const SizedBox(width: 12),
                Expanded(
                  child: Text(
                    computerLabel(l10n, computer),
                    style: WifiStyle.body,
                  ),
                ),
                TextButton(
                  onPressed: () => onForget(computer),
                  child: Text(l10n.wifiForget),
                ),
              ],
            ),
      ],
    );
  }
}
