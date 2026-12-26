import 'dart:convert';

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../../network/device_name.dart';
import 'new_name.dart';
import 'wifi_style.dart';

/// Lets the person type the name this device is listed under. Names may repeat: the computer
/// tells devices apart by their id, so there is nothing to check against.
class RenameDialog extends StatefulWidget {
  const RenameDialog({super.key, required this.device});

  final DeviceName device;

  @override
  State<RenameDialog> createState() => _RenameDialogState();
}

class _RenameDialogState extends State<RenameDialog> {
  /// The longest a name can be, in bytes of UTF-8, as the computer cuts it there.
  static const _maxBytes = 64;

  late final TextEditingController _controller = TextEditingController(
    text: widget.device.name,
  );

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ListenableBuilder(
      listenable: _controller,
      builder: (context, _) {
        final text = _controller.text.trim();
        final tooLong = utf8.encode(text).length > _maxBytes;
        return AlertDialog(
          backgroundColor: WifiStyle.panel,
          title: Text(l10n.wifiRenameTitle, style: WifiStyle.title),
          content: SizedBox(
            width: WifiStyle.width,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(l10n.wifiRenameHint, style: WifiStyle.hint),
                const SizedBox(height: 16),
                TextField(
                  controller: _controller,
                  autofocus: true,
                  style: WifiStyle.body,
                  decoration: InputDecoration(
                    errorText: tooLong ? l10n.wifiNameTooLong : null,
                  ),
                  onSubmitted: (_) => _save(text, tooLong),
                ),
                if (_controller.text != widget.device.suggested)
                  TextButton(
                    onPressed: () =>
                        Navigator.of(context).pop(const NewName(null)),
                    child: Text(
                      l10n.wifiRenameSuggested(widget.device.suggested),
                    ),
                  ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: Text(l10n.wifiPairCancel),
            ),
            FilledButton(
              onPressed: text.isEmpty || tooLong
                  ? null
                  : () => _save(text, tooLong),
              child: Text(l10n.wifiRenameSave),
            ),
          ],
        );
      },
    );
  }

  void _save(String text, bool tooLong) {
    if (text.isEmpty || tooLong) return;
    // The suggestion itself is not a choice: leaving it as is keeps following the model.
    Navigator.of(
      context,
    ).pop(NewName(text == widget.device.suggested ? null : text));
  }
}
