import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:shared_preferences/shared_preferences.dart';
import '../input/stylus_input_handler.dart';
import '../l10n/app_localizations.dart';
import '../network/input_socket_client.dart';
import '../network/media_decoder_engine.dart';
import '../network/wifi_pairing.dart';
import '../update/update_checker.dart';
import 'decoder/active_badge.dart';
import 'decoder/active_badges.dart';
import 'decoder/active_label.dart';
import 'decoder/control_button.dart';
import 'decoder/controls_handle.dart';
import 'decoder/hardware_keys.dart';
import 'decoder/lingering.dart';
import 'decoder/touch_guide.dart';
import 'decoder/typing_controller.dart';
import 'decoder/update_banner.dart';
import 'decoder/waiting_view.dart';
import 'extra_keys_bar.dart';
import 'wifi/pairing_code_dialog.dart';
import 'wifi_panel.dart';
import '../network/pairing_result.dart';
import '../update/available_update.dart';

/// Full-screen video decoder view rendering the host's streamed desktop and forwarding
/// touch and stylus input back to it.
class DecoderScreen extends StatefulWidget {
  const DecoderScreen({super.key});

  @override
  State<DecoderScreen> createState() => _DecoderScreenState();
}

class _DecoderScreenState extends State<DecoderScreen>
    with WidgetsBindingObserver {
  late final MediaDecoderEngine _decoderEngine;
  late final InputSocketClient _inputSocket;
  late final StylusInputHandler _stylusHandler;

  /// Whether a long press is a right click and two fingers scroll, which the user chooses.
  static const String _mouseGesturesKey = 'mouse_gestures';
  bool _mouseGestures = false;
  late final WifiPairing _wifi;
  final UpdateChecker _updates = UpdateChecker();

  /// A newer release of the app, once the check has found one.
  AvailableUpdate? _update;

  /// Whether a stream is on screen, for the Wi-Fi panel to close itself.
  final ValueNotifier<bool> _streaming = ValueNotifier(false);

  /// Whether the dialog with the pairing code is on screen.
  bool _codeDialogOpen = false;
  bool _wifiPanelOpen = false;

  /// Who was just paired, shown on the waiting screen for a few seconds; empty if the computer
  /// has no name to show.
  String? _pairedNotice;
  Timer? _pairedNoticeTimer;
  StreamSubscription<PairingResult>? _pairingEndings;

  /// Whether the touch guide overlay is currently visible.
  bool _showTouchGuide = false;

  /// Guards against starting the native decoder more than once across rebuilds.
  bool _hasStartedDecoding = false;

  /// Typing on the device, for the computer: the hidden field, the modifiers and the extra keys.
  late final TypingController _typing;

  late final HardwareKeys _hardwareKeys;

  /// The keyboard buttons. They appear when the screen is touched and fade away on their own, so
  /// they don't take room on a small screen.
  final Lingering _controls = Lingering();

  /// The microphone label, open for a few seconds when the microphone turns on and then folded
  /// into the bare icon.
  final ActiveLabel _micLabel = ActiveLabel();

  /// The same for the camera.
  final ActiveLabel _cameraLabel = ActiveLabel();

  /// How long each badge stays in the corner after its thing turns on, before it moves to the edge.
  static const Duration _badgeInCorner = Duration(seconds: 6);
  final ActiveLabel _micCorner = ActiveLabel(shownFor: _badgeInCorner);
  final ActiveLabel _cameraCorner = ActiveLabel(shownFor: _badgeInCorner);

  /// Whether the badges have left the corner for the tab.
  bool get _badgesDocked => !(_micCorner.on || _cameraCorner.on);

  @override
  void initState() {
    super.initState();
    _decoderEngine = MediaDecoderEngine();
    WidgetsBinding.instance.addObserver(this);
    _inputSocket = InputSocketClient();
    _stylusHandler = StylusInputHandler(_inputSocket);
    _loadMouseGestures();
    _typing = TypingController(_inputSocket)..addListener(_redraw);
    _hardwareKeys = HardwareKeys(
      socket: _inputSocket,
      isConnected: () => _decoderEngine.isConnected,
      isTypingFieldFocused: () => _typing.focus.hasFocus,
    );
    _typing.focus.addListener(_showControls);
    _controls.addListener(_redraw);
    _micLabel.addListener(_redraw);
    _cameraLabel.addListener(_redraw);
    _micCorner.addListener(_redraw);
    _cameraCorner.addListener(_redraw);

    HardwareKeyboard.instance.addHandler(_hardwareKeys.onKey);
    _typing.loadExtraKeysShown();

    _decoderEngine.addListener(_onDecoderStateChanged);
    _wifi = WifiPairing()..addListener(_onWifiChanged);
    _pairingEndings = _wifi.endings.listen(_onPairingEnded);
    _wifi.refresh();
    _checkForUpdate();
  }

  /// Asks once, at start, whether a newer release exists; failures are silent.
  Future<void> _checkForUpdate() async {
    final update = await _updates.check();
    if (update != null && mounted) setState(() => _update = update);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!_hasStartedDecoding) {
      _startDecodingWhenSizeIsKnown();
    }
  }

  /// Starts native decoding once `MediaQuery` reports a real (non-zero) size.
  ///
  /// On some devices `MediaQuery.of(context).size` is still `Size.zero` the first
  /// time `didChangeDependencies` runs (before the first layout pass completes).
  /// Starting the native decoder with a 0x0 target size makes `MediaCodec` fail on
  /// every single frame, which then looks like an endless connect/disconnect loop.
  void _startDecodingWhenSizeIsKnown() {
    final mediaQuery = MediaQuery.of(context);
    final double dpr = mediaQuery.devicePixelRatio;
    final int physicalW = (mediaQuery.size.width * dpr).round();
    final int physicalH = (mediaQuery.size.height * dpr).round();

    if (physicalW <= 0 || physicalH <= 0) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _startDecodingWhenSizeIsKnown();
      });
      return;
    }

    _hasStartedDecoding = true;
    _decoderEngine.startDecoding(width: physicalW, height: physicalH);
  }

  void _redraw() {
    if (mounted) setState(() {});
  }

  /// Shows the controls, and lets them fade out again unless the keyboard is up.
  void _showControls() {
    _controls.raise(
      const Duration(seconds: 3),
      hold: () => _typing.focus.hasFocus,
    );
  }

  /// Tells the computer when the screen goes out of view (the screen is turned off, or another
  /// app comes in front) and when it is back, so the computer does not encode video for nobody.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final inView =
        state == AppLifecycleState.resumed ||
        state == AppLifecycleState.inactive;
    _inputSocket.sendVisibility(inView);
  }

  void _onDecoderStateChanged() {
    _streaming.value = _decoderEngine.isConnected;
    _micLabel.follow(_decoderEngine.isMicActive);
    _cameraLabel.follow(_decoderEngine.isCameraActive);
    _micCorner.follow(_decoderEngine.isMicActive);
    _cameraCorner.follow(_decoderEngine.isCameraActive);
    if (mounted) {
      setState(() {});
    }
    if (_decoderEngine.isConnected) {
      _inputSocket.connect();
    } else {
      _inputSocket.disconnect();
    }
  }

  /// Shows the pairing code when a computer asks to pair, and says how pairing ended.
  void _onWifiChanged() {
    if (!mounted) return;
    setState(() {});
    if (_wifi.code != null && !_codeDialogOpen) {
      _codeDialogOpen = true;
      showPairingCode(
        context,
        _wifi,
      ).whenComplete(() => _codeDialogOpen = false);
    }
  }

  /// Says how pairing ended. A success is shown on the waiting screen, where the Wi-Fi panel
  /// closes to; a failure is said by the panel itself, so only one that happens with the panel
  /// closed needs a message of its own.
  void _onPairingEnded(PairingResult result) {
    if (!mounted) return;
    final l10n = AppLocalizations.of(context)!;
    if (result == PairingResult.paired) {
      final computer = _wifi.justPaired;
      setState(() {
        _pairedNotice = computer == null
            ? ''
            : computer.name ??
                  l10n.wifiComputerName(computer.fingerprint.substring(0, 8));
      });
      _pairedNoticeTimer?.cancel();
      _pairedNoticeTimer = Timer(const Duration(seconds: 6), () {
        if (mounted) setState(() => _pairedNotice = null);
      });
    } else if (!_wifiPanelOpen) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.wifiPairFailed)));
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _controls.dispose();
    _micLabel.dispose();
    _cameraLabel.dispose();
    _micCorner.dispose();
    _cameraCorner.dispose();
    HardwareKeyboard.instance.removeHandler(_hardwareKeys.onKey);
    _hardwareKeys.releaseAll();
    _typing.dispose();
    _pairedNoticeTimer?.cancel();
    _pairingEndings?.cancel();
    _wifi.removeListener(_onWifiChanged);
    _wifi.dispose();
    _streaming.dispose();
    _decoderEngine.removeListener(_onDecoderStateChanged);
    _decoderEngine.stopDecoding();
    _inputSocket.disconnect();
    super.dispose();
  }

  /// Whether the controls are showing: after the tab was touched, and while the keyboard is up.
  bool get _controlsShown => _controls.on || _typing.focus.hasFocus;

  /// Fades [child] in while [shown] (out, with [inverse]), and takes no touches while it is out.
  Widget _fading(bool shown, Widget child, {bool inverse = false}) {
    final visible = shown != inverse;
    return IgnorePointer(
      ignoring: !visible,
      child: AnimatedOpacity(
        opacity: visible ? 1 : 0,
        duration: Duration(milliseconds: visible ? 150 : 500),
        curve: Curves.easeInOut,
        child: child,
      ),
    );
  }

  /// Builds the video surface (letterboxed to preserve aspect ratio), the status HUD,
  /// and the touch guide overlay.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final connected = _decoderEngine.isConnected;
    final typing = _typing.focus.hasFocus;
    // Above the keyboard and the extra keys, so the controls are not covered by them.
    final controlsBottom =
        MediaQuery.viewInsetsOf(context).bottom +
        (typing && _typing.extraKeysShown ? 64.0 : 0.0);

    return Scaffold(
      backgroundColor: const Color(0xFF1E1E1E),
      // The keyboard covers the picture instead of squeezing it.
      resizeToAvoidBottomInset: false,
      body: Stack(
        children: [
          Positioned.fill(child: _buildPicture()),

          if (_update != null && !connected)
            Positioned(
              top: 0,
              left: 0,
              right: 0,
              child: UpdateBanner(
                update: _update!,
                onTap: () => _updates.open(_update!),
              ),
            ),

          _buildTypingField(),

          // The keys the keyboard lacks, right above it.
          if (connected && typing && _typing.extraKeysShown)
            Positioned(
              left: 0,
              right: 0,
              bottom: MediaQuery.viewInsetsOf(context).bottom,
              child: ExtraKeysBar(
                isHeld: _typing.isHeld,
                onModifier: _typing.toggleModifier,
                onKey: _typing.typeKey,
              ),
            ),

          // The tab that brings the controls up. Nothing else does: a touch on the picture is for
          // the computer.
          if (connected)
            Positioned(
              right: 0,
              top: 0,
              bottom: controlsBottom,
              child: Center(
                child: _fading(
                  _controlsShown,
                  ControlsHandle(
                    onTap: _showControls,
                    // The badges are in the corner at first, and the tab shows them once they
                    // have flown into it, so that they are never in both places.
                    mic: _decoderEngine.isMicActive && _badgesDocked,
                    camera: _decoderEngine.isCameraActive && _badgesDocked,
                  ),
                  inverse: true,
                ),
              ),
            ),

          // The controls: the keyboard, the touch guide and the extra keys while typing.
          if (connected)
            Positioned(
              right: 16,
              top: 0,
              bottom: controlsBottom,
              child: Center(
                child: _fading(
                  _controlsShown,
                  Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.end,
                    children: [
                      // What the device is sending, with its words, while the menu is open.
                      if (_decoderEngine.isMicActive) ...[
                        ActiveBadge(
                          icon: Icons.mic,
                          label: l10n.micActiveLabel,
                          open: true,
                        ),
                        const SizedBox(height: 12),
                      ],
                      if (_decoderEngine.isCameraActive) ...[
                        ActiveBadge(
                          icon: Icons.videocam,
                          label: l10n.cameraActiveLabel,
                          open: true,
                        ),
                        const SizedBox(height: 12),
                      ],
                      ControlButton(
                        tooltip: l10n.keyboardTooltip,
                        icon: Icons.keyboard,
                        active: typing,
                        onPressed: () {
                          _showControls();
                          _typing.toggleKeyboard();
                        },
                      ),
                      const SizedBox(height: 12),
                      ControlButton(
                        tooltip: l10n.touchGuide,
                        icon: Icons.help_outline,
                        active: _showTouchGuide,
                        onPressed: () {
                          _showControls();
                          setState(() => _showTouchGuide = !_showTouchGuide);
                        },
                      ),
                      const SizedBox(height: 12),
                      ControlButton(
                        tooltip: l10n.mouseGesturesTooltip,
                        icon: Icons.mouse,
                        active: _mouseGestures,
                        onPressed: () {
                          _showControls();
                          _toggleMouseGestures();
                        },
                      ),
                      if (typing) ...[
                        const SizedBox(height: 12),
                        ExcludeFocus(
                          child: ControlButton(
                            tooltip: l10n.extraKeysTooltip,
                            icon: Icons.more_horiz,
                            active: _typing.extraKeysShown,
                            onPressed: () {
                              _showControls();
                              _typing.toggleExtraKeys();
                            },
                          ),
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            ),

          // Sound or picture going to the computer is shown in the corner for a while, and then it
          // flies into the tab on the edge, which shows it from then on.
          if (_decoderEngine.isMicActive || _decoderEngine.isCameraActive)
            ActiveBadges(
              mic: _decoderEngine.isMicActive,
              camera: _decoderEngine.isCameraActive,
              micOpen: _micLabel.on,
              cameraOpen: _cameraLabel.on,
              micLabel: l10n.micActiveLabel,
              cameraLabel: l10n.cameraActiveLabel,
              docked: _badgesDocked,
              // The tab is centred above the controls' room, and that is where they go.
              dockedCenter:
                  (MediaQuery.sizeOf(context).height - controlsBottom) / 2,
            ),

          if (_showTouchGuide)
            Center(
              child: TouchGuide(
                onClose: () => setState(() => _showTouchGuide = false),
              ),
            ),
        ],
      ),
    );
  }

  /// The picture, or the waiting screen until there is one, and what takes touch and stylus.
  Widget _buildPicture() {
    return LayoutBuilder(
      builder: (context, constraints) {
        final Rect videoBounds = Rect.fromLTWH(
          0,
          0,
          constraints.maxWidth,
          constraints.maxHeight,
        );

        return Listener(
          onPointerDown: (e) {
            _stylusHandler.handlePointerDown(e, videoBounds);
          },
          onPointerMove: (e) =>
              _stylusHandler.handlePointerMove(e, videoBounds),
          onPointerUp: (e) => _stylusHandler.handlePointerUp(e, videoBounds),
          onPointerCancel: (e) =>
              _stylusHandler.handlePointerCancel(e, videoBounds),
          onPointerHover: (e) =>
              _stylusHandler.handlePointerHover(e, videoBounds),
          child: Stack(
            children: [
              Positioned.fill(child: Container(color: Colors.black)),
              Positioned.fill(
                child:
                    (_decoderEngine.textureId != null &&
                        _decoderEngine.isConnected)
                    ? Texture(textureId: _decoderEngine.textureId!)
                    : WaitingView(
                        pairedNotice: _pairedNotice,
                        wifiAvailable: _wifi.available,
                        onOpenWifi: _openWifiPanel,
                      ),
              ),
            ],
          ),
        );
      },
    );
  }

  Future<void> _loadMouseGestures() async {
    final prefs = await SharedPreferences.getInstance();
    final on = prefs.getBool(_mouseGesturesKey) ?? false;
    if (!mounted || on == _mouseGestures) return;
    setState(() => _mouseGestures = on);
    _stylusHandler.mouseGestures = on;
  }

  Future<void> _toggleMouseGestures() async {
    final on = !_mouseGestures;
    setState(() => _mouseGestures = on);
    _stylusHandler.mouseGestures = on;
    final l10n = AppLocalizations.of(context)!;
    ScaffoldMessenger.maybeOf(context)
      ?..hideCurrentSnackBar()
      ..showSnackBar(
        SnackBar(
          content: Text(on ? l10n.mouseGesturesOn : l10n.mouseGesturesOff),
          duration: const Duration(seconds: 3),
        ),
      );
    final prefs = await SharedPreferences.getInstance();
    await prefs.setBool(_mouseGesturesKey, on);
  }

  void _openWifiPanel() {
    _wifiPanelOpen = true;
    showWifiPanel(
      context,
      _wifi,
      streaming: _streaming,
    ).whenComplete(() => _wifiPanelOpen = false);
  }

  /// Where the keyboard types into: nothing to see, and out of the way of touches.
  Widget _buildTypingField() {
    return Positioned(
      left: 0,
      bottom: 0,
      child: IgnorePointer(
        child: SizedBox(
          width: 24,
          height: 56,
          child: Opacity(
            opacity: 0,
            child: TextField(
              controller: _typing.field,
              focusNode: _typing.focus,
              autocorrect: false,
              enableSuggestions: false,
              enableInteractiveSelection: false,
              keyboardType: TextInputType.multiline,
              textInputAction: TextInputAction.newline,
              maxLines: null,
            ),
          ),
        ),
      ),
    );
  }
}
