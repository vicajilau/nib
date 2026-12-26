import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../../network/device_name.dart';
import 'wifi_style.dart';

/// The name this device is listed under on the computer, with a way to change it.
class ThisDevice extends StatelessWidget {
  const ThisDevice({super.key, required this.device, required this.onRename});

  final DeviceName device;
  final VoidCallback onRename;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(l10n.wifiThisDevice, style: WifiStyle.heading),
        const SizedBox(height: 8),
        Row(
          children: [
            const Icon(Icons.tablet_mac, color: WifiStyle.accent),
            const SizedBox(width: 12),
            Expanded(child: Text(device.name, style: WifiStyle.body)),
            TextButton(onPressed: onRename, child: Text(l10n.wifiRename)),
          ],
        ),
      ],
    );
  }
}
