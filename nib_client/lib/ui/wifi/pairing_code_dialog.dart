import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../../network/wifi_pairing.dart';
import 'wifi_style.dart';

/// Asks whether the computer shows the same code. Returns once the user answered.
abstract final class PairingCodeDialog {
  static Future<void> show(BuildContext context, WifiPairing wifi) {
    return showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (context) {
        final l10n = AppLocalizations.of(context)!;
        return ListenableBuilder(
          listenable: wifi,
          builder: (context, _) {
            final code = wifi.code;
            if (code == null) {
              // Pairing ended without this dialog being answered (it timed out, or the computer
              // gave up): take it down.
              WidgetsBinding.instance.addPostFrameCallback((_) {
                if (context.mounted &&
                    ModalRoute.of(context)?.isCurrent == true) {
                  Navigator.of(context).pop();
                }
              });
            }
            return AlertDialog(
              backgroundColor: WifiStyle.panel,
              title: Text(l10n.wifiCodeTitle, style: WifiStyle.title),
              content: Text(
                code == null ? '' : WifiPairing.formatCode(code),
                textAlign: TextAlign.center,
                style: const TextStyle(
                  color: Colors.white,
                  fontSize: 48,
                  fontWeight: FontWeight.bold,
                  letterSpacing: 6,
                ),
              ),
              actions: [
                TextButton(
                  onPressed: () {
                    wifi.confirm(false);
                    Navigator.of(context).pop();
                  },
                  child: Text(l10n.wifiCodeDiffer),
                ),
                FilledButton(
                  onPressed: () {
                    wifi.confirm(true);
                    Navigator.of(context).pop();
                  },
                  child: Text(l10n.wifiCodeMatch),
                ),
              ],
            );
          },
        );
      },
    );
  }
}
