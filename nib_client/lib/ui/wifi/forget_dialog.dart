import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';

/// Asks whether to forget a paired computer; it would have to be paired again to be used.
abstract final class ForgetDialog {
  static Future<bool> confirm(BuildContext context, String name) async {
    final l10n = AppLocalizations.of(context)!;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.wifiForgetTitle(name)),
        content: Text(l10n.wifiForgetBody),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: Text(l10n.wifiPairCancel),
          ),
          TextButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: Text(l10n.wifiForget),
          ),
        ],
      ),
    );
    return confirmed ?? false;
  }
}
