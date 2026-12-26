import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import '../l10n/app_localizations.dart';
import '../network/device_name.dart';
import '../network/paired_computer.dart';
import '../network/pairing_result.dart';
import '../network/wifi_pairing.dart';
import 'wifi/computer_label.dart';
import 'wifi/forget_dialog.dart';
import 'wifi/new_name.dart';
import 'wifi/pair_control.dart';
import 'wifi/paired_computers.dart';
import 'wifi/rename_dialog.dart';
import 'wifi/this_device.dart';
import 'wifi/wifi_style.dart';

/// Dialog to pair a computer over Wi-Fi and to forget the ones already paired. It closes itself
/// once [streaming] turns true: a stream has started, so there is nothing left to set up.
abstract final class WifiPanel {
  static Future<void> show(
    BuildContext context,
    WifiPairing wifi, {
    required ValueListenable<bool> streaming,
  }) {
    return showDialog<void>(
      context: context,
      builder: (context) => _WifiPanel(wifi: wifi, streaming: streaming),
    );
  }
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
        _closeIfOnTop();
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

  void _closeIfOnTop() {
    if (ModalRoute.of(context)?.isCurrent == true) {
      Navigator.of(context).pop();
    }
  }

  void _startPairing() {
    setState(() => _failed = false);
    wifi.startPairing();
  }

  Future<void> _rename(DeviceName device) async {
    final chosen = await showDialog<NewName>(
      context: context,
      builder: (context) => RenameDialog(device: device),
    );
    if (chosen != null) await wifi.rename(chosen.name);
  }

  Future<void> _forget(PairedComputer computer) async {
    final name = ComputerLabel.of(AppLocalizations.of(context)!, computer);
    if (await ForgetDialog.confirm(context, name)) {
      await wifi.forget(computer.fingerprint);
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ListenableBuilder(
      listenable: Listenable.merge([wifi, streaming]),
      builder: (context, _) {
        if (streaming.value) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (context.mounted) _closeIfOnTop();
          });
        }
        return AlertDialog(
          backgroundColor: WifiStyle.panel,
          title: Text(l10n.wifiPanelTitle, style: WifiStyle.title),
          content: SizedBox(
            width: WifiStyle.width,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(l10n.wifiPairInstructions, style: WifiStyle.hint),
                const SizedBox(height: 16),
                PairControl(
                  wifi: wifi,
                  failed: _failed,
                  onStart: _startPairing,
                ),
                if (wifi.deviceName case final device?) ...[
                  const SizedBox(height: 24),
                  ThisDevice(device: device, onRename: () => _rename(device)),
                ],
                const SizedBox(height: 24),
                PairedComputers(computers: wifi.computers, onForget: _forget),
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
      },
    );
  }
}
