import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import '../l10n/app_localizations.dart';
import '../network/wifi_pairing.dart';
import '../network/device_name.dart';
import '../network/pairing_result.dart';

const Color _panelColor = Color(0xFF2D2D2D);
const Color _accent = Color(0xFF3584E4);

/// Dialog to pair a computer over Wi-Fi and to forget the ones already paired. It closes itself
/// once [streaming] turns true: a stream has started, so there is nothing left to set up.
Future<void> showWifiPanel(
  BuildContext context,
  WifiPairing wifi, {
  required ValueListenable<bool> streaming,
}) {
  return showDialog<void>(
    context: context,
    builder: (context) => _WifiPanel(wifi: wifi, streaming: streaming),
  );
}

class _WifiPanel extends StatefulWidget {
  const _WifiPanel({required this.wifi, required this.streaming});

  final WifiPairing wifi;
  final ValueListenable<bool> streaming;

  @override
  State<_WifiPanel> createState() => _WifiPanelState();
}

class _WifiPanelState extends State<_WifiPanel> {
  StreamSubscription<PairingResult>? _endings;

  /// Whether the last attempt made from here failed; said in the panel itself, where the
  /// person is looking, until they try again.
  bool _failed = false;

  WifiPairing get wifi => widget.wifi;
  ValueListenable<bool> get streaming => widget.streaming;

  @override
  void initState() {
    super.initState();
    _endings = wifi.endings.listen((result) {
      if (!mounted) return;
      if (result == PairingResult.paired) {
        // Nothing left to do here: the waiting screen says who was paired.
        if (ModalRoute.of(context)?.isCurrent == true) {
          Navigator.of(context).pop();
        }
      } else {
        setState(() => _failed = true);
      }
    });
  }

  @override
  void dispose() {
    _endings?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ListenableBuilder(
      listenable: Listenable.merge([wifi, streaming]),
      builder: (context, _) {
        if (streaming.value) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (context.mounted && ModalRoute.of(context)?.isCurrent == true) {
              Navigator.of(context).pop();
            }
          });
        }
        return _buildPanel(context, l10n);
      },
    );
  }

  Future<void> _rename(BuildContext context, DeviceName device) async {
    final chosen = await showDialog<_NewName>(
      context: context,
      builder: (context) => _RenameDialog(device: device, wifi: wifi),
    );
    if (chosen != null) await wifi.rename(chosen.name);
  }

  Widget _buildPanel(BuildContext context, AppLocalizations l10n) {
    return AlertDialog(
      backgroundColor: _panelColor,
      title: Text(
        l10n.wifiPanelTitle,
        style: const TextStyle(color: Colors.white),
      ),
      content: SizedBox(
        width: 420,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              l10n.wifiPairInstructions,
              style: const TextStyle(color: Colors.white70),
            ),
            const SizedBox(height: 16),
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
                    child: Text(
                      l10n.wifiWaitingForComputer,
                      style: const TextStyle(color: Colors.white),
                    ),
                  ),
                  TextButton(
                    onPressed: wifi.cancelPairing,
                    child: Text(l10n.wifiPairCancel),
                  ),
                ],
              )
            else
              FilledButton.icon(
                onPressed: () {
                  setState(() => _failed = false);
                  wifi.startPairing();
                },
                icon: const Icon(Icons.wifi),
                label: Text(l10n.wifiPairStart),
              ),
            if (_failed && !wifi.waiting) ...[
              const SizedBox(height: 12),
              Row(
                children: [
                  const Icon(
                    Icons.error_outline,
                    color: Color(0xFFFF7B63),
                    size: 20,
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Text(
                      l10n.wifiPairFailed,
                      style: const TextStyle(color: Color(0xFFFF7B63)),
                    ),
                  ),
                ],
              ),
            ],
            if (wifi.deviceName case final device?) ...[
              const SizedBox(height: 24),
              Text(
                l10n.wifiThisDevice,
                style: const TextStyle(
                  color: Colors.white,
                  fontWeight: FontWeight.bold,
                ),
              ),
              const SizedBox(height: 8),
              Row(
                children: [
                  const Icon(Icons.tablet_mac, color: _accent),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Text(
                      device.name,
                      style: const TextStyle(color: Colors.white),
                    ),
                  ),
                  TextButton(
                    onPressed: () => _rename(context, device),
                    child: Text(l10n.wifiRename),
                  ),
                ],
              ),
            ],
            const SizedBox(height: 24),
            Text(
              l10n.wifiPairedComputers,
              style: const TextStyle(
                color: Colors.white,
                fontWeight: FontWeight.bold,
              ),
            ),
            const SizedBox(height: 8),
            if (wifi.computers.isEmpty)
              Text(
                l10n.wifiNoComputers,
                style: const TextStyle(color: Colors.white54),
              )
            else
              for (final computer in wifi.computers)
                Row(
                  children: [
                    const Icon(Icons.computer, color: _accent),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Text(
                        computer.name ??
                            l10n.wifiComputerName(
                              computer.fingerprint.substring(0, 8),
                            ),
                        style: const TextStyle(color: Colors.white),
                      ),
                    ),
                    TextButton(
                      onPressed: () async {
                        final name =
                            computer.name ??
                            l10n.wifiComputerName(
                              computer.fingerprint.substring(0, 8),
                            );
                        if (await _confirmForget(context, name)) {
                          await wifi.forget(computer.fingerprint);
                        }
                      },
                      child: Text(l10n.wifiForget),
                    ),
                  ],
                ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.wifiClose),
        ),
      ],
    );
  }
}

/// Asks whether the computer shows the same code. Returns once the user answered.
Future<void> showPairingCode(BuildContext context, WifiPairing wifi) {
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
            backgroundColor: _panelColor,
            title: Text(
              l10n.wifiCodeTitle,
              style: const TextStyle(color: Colors.white),
            ),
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

/// Asks whether to forget a paired computer; it would have to be paired again to be used.
Future<bool> _confirmForget(BuildContext context, String name) async {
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

/// What the rename dialog asks for: a name, or `null` for the suggested one.
class _NewName {
  const _NewName(this.name);
  final String? name;
}

/// Lets the person type the name this device is listed under. Names may repeat: the computer
/// tells devices apart by their id, so there is nothing to check against.
class _RenameDialog extends StatefulWidget {
  const _RenameDialog({required this.device, required this.wifi});

  final DeviceName device;
  final WifiPairing wifi;

  @override
  State<_RenameDialog> createState() => _RenameDialogState();
}

class _RenameDialogState extends State<_RenameDialog> {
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
          backgroundColor: _panelColor,
          title: Text(
            l10n.wifiRenameTitle,
            style: const TextStyle(color: Colors.white),
          ),
          content: SizedBox(
            width: 420,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  l10n.wifiRenameHint,
                  style: const TextStyle(color: Colors.white70),
                ),
                const SizedBox(height: 16),
                TextField(
                  controller: _controller,
                  autofocus: true,
                  style: const TextStyle(color: Colors.white),
                  decoration: InputDecoration(
                    errorText: tooLong ? l10n.wifiNameTooLong : null,
                  ),
                  onSubmitted: (_) => _save(text, tooLong),
                ),
                if (_controller.text != widget.device.suggested)
                  TextButton(
                    onPressed: () =>
                        Navigator.of(context).pop(const _NewName(null)),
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
    ).pop(_NewName(text == widget.device.suggested ? null : text));
  }
}
