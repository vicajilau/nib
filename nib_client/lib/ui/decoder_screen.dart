import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:shared_preferences/shared_preferences.dart';
import '../input/typed_keys.dart';
import '../input/stylus_input_handler.dart';
import '../l10n/app_localizations.dart';
import '../network/input_socket_client.dart';
import '../network/media_decoder_engine.dart';
import '../network/wifi_pairing.dart';
import '../update/update_checker.dart';
import 'decoder/control_button.dart';
import 'decoder/hardware_keys.dart';
import 'decoder/mic_badge.dart';
import 'decoder/touch_guide.dart';
import 'decoder/update_banner.dart';
import 'decoder/waiting_view.dart';
import 'extra_keys_bar.dart';
import 'wifi_panel.dart';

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

  /// The hidden field the keyboard types into. It only ever holds [sentinel]: whatever is typed
  /// is sent to the computer and the field put back, so there is nothing to keep in step.
  final TextEditingController _typing = TextEditingController(text: sentinel);
  final FocusNode _typingFocus = FocusNode();
  bool _resettingTyping = false;

  /// Modifiers tapped on the extra keys bar, held on the computer until the next key.
  final StickyModifiers _modifiers = StickyModifiers();

  late final HardwareKeys _hardwareKeys;

  /// Whether the keyboard buttons are showing. They appear when the screen is touched and
  /// fade away on their own, so they don't take room on a small screen.
  bool _controlsVisible = false;
  Timer? _controlsTimer;

  /// Whether the microphone label is open. It folds into the bare icon after a few seconds.
  bool _micLabelOpen = false;
  Timer? _micLabelTimer;
  bool _micWasActive = false;

  /// Whether the extra keys bar shows above the keyboard. Kept between runs.
  bool _extraKeysShown = true;
  static const String _extraKeysKey = 'extra_keys_shown';

  @override
  void initState() {
    super.initState();
    _decoderEngine = MediaDecoderEngine();
    WidgetsBinding.instance.addObserver(this);
    _inputSocket = InputSocketClient();
    _stylusHandler = StylusInputHandler(_inputSocket);
    _hardwareKeys = HardwareKeys(
      socket: _inputSocket,
      isConnected: () => _decoderEngine.isConnected,
      isTypingFieldFocused: () => _typingFocus.hasFocus,
    );
    _typing.selection = const TextSelection.collapsed(offset: 1);
    _typing.addListener(_onTyped);
    _typingFocus.addListener(() {
      // Putting the keyboard away must not leave Ctrl held on the computer.
      if (!_typingFocus.hasFocus) _releaseModifiers();
      _showControls();
      setState(() {});
    });

    HardwareKeyboard.instance.addHandler(_hardwareKeys.onKey);
    _loadExtraKeysShown();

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

  /// Reacts to native decoder connection changes: connects/disconnects the input socket
  /// and briefly reveals the HUD when a stream becomes active.
  /// Shows the keyboard buttons, and lets them fade out again unless the keyboard is up.
  void _showControls() {
    _controlsTimer?.cancel();
    if (!_controlsVisible && mounted) setState(() => _controlsVisible = true);
    _controlsTimer = Timer(const Duration(seconds: 3), () {
      if (mounted && !_typingFocus.hasFocus) {
        setState(() => _controlsVisible = false);
      } else if (mounted) {
        _showControls();
      }
    });
  }

  /// Opens the microphone label when the microphone turns on, and folds it after a moment.
  void _updateMicLabel() {
    final active = _decoderEngine.isMicActive;
    if (active == _micWasActive) return;
    _micWasActive = active;
    _micLabelTimer?.cancel();
    _micLabelOpen = active;
    if (active) {
      _micLabelTimer = Timer(const Duration(seconds: 4), () {
        if (mounted) setState(() => _micLabelOpen = false);
      });
    }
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
    _updateMicLabel();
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

  /// Sends what was just typed to the computer and puts the hidden field back to [sentinel].
  void _onTyped() {
    if (_resettingTyping) return;
    final text = _typing.text;
    if (text == sentinel) return;
    final keys = keysForField(text);
    _resettingTyping = true;
    _typing.value = const TextEditingValue(
      text: sentinel,
      selection: TextSelection.collapsed(offset: 1),
    );
    _resettingTyping = false;
    for (final key in keys) {
      _inputSocket.sendKey(key);
    }
    _releaseModifiers();
  }

  void _send(List<ModifierChange> changes) {
    for (final change in changes) {
      change.down
          ? _inputSocket.sendKeyDown(change.keysym)
          : _inputSocket.sendKeyUp(change.keysym);
    }
  }

  void _releaseModifiers() {
    if (_modifiers.isEmpty) return;
    _send(_modifiers.release());
    if (mounted) setState(() {});
  }

  void _toggleModifier(int keysym) {
    _send(_modifiers.toggle(keysym));
    setState(() {});
  }

  /// A key of the extra keys bar, typed with whatever modifiers are held.
  void _typeKey(int keysym) {
    _inputSocket.sendKey(keysym);
    _releaseModifiers();
  }

  Future<void> _loadExtraKeysShown() async {
    final prefs = await SharedPreferences.getInstance();
    final shown = prefs.getBool(_extraKeysKey) ?? true;
    if (mounted && shown != _extraKeysShown) {
      setState(() => _extraKeysShown = shown);
    }
  }

  Future<void> _toggleExtraKeys() async {
    setState(() => _extraKeysShown = !_extraKeysShown);
    final prefs = await SharedPreferences.getInstance();
    await prefs.setBool(_extraKeysKey, _extraKeysShown);
  }

  /// Shows the keyboard to type on the computer, or hides it.
  void _toggleKeyboard() {
    if (_typingFocus.hasFocus) {
      _typingFocus.unfocus();
      SystemChannels.textInput.invokeMethod<void>('TextInput.hide');
    } else {
      _typingFocus.requestFocus();
      SystemChannels.textInput.invokeMethod<void>('TextInput.show');
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _controlsTimer?.cancel();
    _micLabelTimer?.cancel();
    HardwareKeyboard.instance.removeHandler(_hardwareKeys.onKey);
    _hardwareKeys.releaseAll();
    _typing.dispose();
    _typingFocus.dispose();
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

  /// Fades [child] in and out with the keyboard buttons, and takes no touches while hidden.
  Widget _fading(Widget child) {
    final visible = _controlsVisible || _typingFocus.hasFocus;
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
    final typing = _typingFocus.hasFocus;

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
          if (connected && typing && _extraKeysShown)
            Positioned(
              left: 0,
              right: 0,
              bottom: MediaQuery.viewInsetsOf(context).bottom,
              child: ExtraKeysBar(
                isHeld: _modifiers.isHeld,
                onModifier: _toggleModifier,
                onKey: _typeKey,
              ),
            ),

          // Button that shows the keyboard, to type on the computer.
          if (connected)
            Positioned(
              top: 24,
              left: 24,
              child: _fading(
                ControlButton(
                  tooltip: l10n.keyboardTooltip,
                  icon: Icons.keyboard,
                  active: typing,
                  onPressed: () {
                    _showControls();
                    _toggleKeyboard();
                  },
                ),
              ),
            ),

          // Button that opens the touch guide, next to the keyboard button.
          if (connected)
            Positioned(
              top: 24,
              left: 80,
              child: _fading(
                ControlButton(
                  tooltip: l10n.touchGuide,
                  icon: Icons.help_outline,
                  active: _showTouchGuide,
                  onPressed: () {
                    _showControls();
                    setState(() => _showTouchGuide = !_showTouchGuide);
                  },
                ),
              ),
            ),

          // Button that shows or hides the extra keys, while the keyboard is up.
          if (connected && typing)
            Positioned(
              top: 80,
              left: 24,
              child: _fading(
                ExcludeFocus(
                  child: ControlButton(
                    tooltip: l10n.extraKeysTooltip,
                    icon: Icons.more_horiz,
                    active: _extraKeysShown,
                    onPressed: () {
                      _showControls();
                      _toggleExtraKeys();
                    },
                  ),
                ),
              ),
            ),

          if (_decoderEngine.isMicActive)
            Positioned(
              top: 24,
              right: 24,
              child: MicBadge(open: _micLabelOpen),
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
            if (_decoderEngine.isConnected) _showControls();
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
              controller: _typing,
              focusNode: _typingFocus,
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
