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

  /// Modifiers of a hardware keyboard that are down, and so held on the computer.
  final Set<int> _hardwareHeld = {};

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
    _typing.selection = const TextSelection.collapsed(offset: 1);
    _typing.addListener(_onTyped);
    _typingFocus.addListener(() {
      // Putting the keyboard away must not leave Ctrl held on the computer.
      if (!_typingFocus.hasFocus) _releaseModifiers();
      _showControls();
      setState(() {});
    });

    HardwareKeyboard.instance.addHandler(_onHardwareKey);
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

  /// Passes on the keys of a hardware keyboard that the text field doesn't take, and the
  /// shortcuts. Returns whether the key was dealt with.
  bool _onHardwareKey(KeyEvent event) {
    if (!_decoderEngine.isConnected) return false;
    final key = event.logicalKey;

    final modifier = keysymForModifier(key);
    if (modifier != null) {
      if (event is KeyDownEvent && _hardwareHeld.add(modifier)) {
        _inputSocket.sendKeyDown(modifier);
      } else if (event is KeyUpEvent && _hardwareHeld.remove(modifier)) {
        _inputSocket.sendKeyUp(modifier);
      }
      return false;
    }
    if (event is KeyUpEvent) return false;

    int? keysym = keysymForSpecialKey(key);
    if (keysym == null && _hardwareHeld.isNotEmpty) {
      // A shortcut: the letter is what the key is, not what it would have typed.
      final codePoint = shortcutCodePoint(key);
      if (codePoint != null) keysym = keysymForCodePoint(codePoint);
    }
    if (keysym == null && !_typingFocus.hasFocus) {
      // Typing without the on-screen keyboard: nothing else is taking the text.
      if (key == LogicalKeyboardKey.enter) {
        keysym = keysymReturn;
      } else if (key == LogicalKeyboardKey.backspace) {
        keysym = keysymBackSpace;
      } else {
        final character = event.character;
        if (character != null && character.runes.length == 1) {
          keysym = keysymForCodePoint(character.runes.first);
        }
      }
    }
    if (keysym == null) return false;

    final shift =
        HardwareKeyboard.instance.isShiftPressed &&
        (keysymForSpecialKey(key) != null || _hardwareHeld.isNotEmpty);
    if (shift) _inputSocket.sendKeyDown(keysymShift);
    _inputSocket.sendKey(keysym);
    if (shift) _inputSocket.sendKeyUp(keysymShift);
    return true;
  }

  void _releaseHardwareModifiers() {
    for (final keysym in _hardwareHeld) {
      _inputSocket.sendKeyUp(keysym);
    }
    _hardwareHeld.clear();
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
    HardwareKeyboard.instance.removeHandler(_onHardwareKey);
    _releaseHardwareModifiers();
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

    return Scaffold(
      backgroundColor: const Color(0xFF1E1E1E),
      // The keyboard covers the picture instead of squeezing it.
      resizeToAvoidBottomInset: false,
      body: Stack(
        children: [
          // Texture or Waiting Screen
          Positioned.fill(
            child: LayoutBuilder(
              builder: (context, constraints) {
                final double screenW = constraints.maxWidth;
                final double screenH = constraints.maxHeight;

                final Rect videoBounds = Rect.fromLTWH(0, 0, screenW, screenH);

                return Listener(
                  onPointerDown: (e) {
                    if (_decoderEngine.isConnected) _showControls();
                    _stylusHandler.handlePointerDown(e, videoBounds);
                  },
                  onPointerMove: (e) =>
                      _stylusHandler.handlePointerMove(e, videoBounds),
                  onPointerUp: (e) =>
                      _stylusHandler.handlePointerUp(e, videoBounds),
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
                            : Center(
                                child: Column(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    if (_pairedNotice != null)
                                      _PairedNotice(name: _pairedNotice!)
                                    else
                                      const CircularProgressIndicator(
                                        color: Color(0xFF3584E4),
                                      ),
                                    const SizedBox(height: 16),
                                    Text(
                                      l10n.waitingForHost,
                                      style: const TextStyle(
                                        color: Colors.white70,
                                        fontSize: 16,
                                      ),
                                    ),
                                    if (_wifi.available) ...[
                                      const SizedBox(height: 24),
                                      OutlinedButton.icon(
                                        onPressed: () {
                                          _wifiPanelOpen = true;
                                          showWifiPanel(
                                            context,
                                            _wifi,
                                            streaming: _streaming,
                                          ).whenComplete(
                                            () => _wifiPanelOpen = false,
                                          );
                                        },
                                        icon: const Icon(Icons.wifi),
                                        label: Text(l10n.wifiButton),
                                      ),
                                    ],
                                  ],
                                ),
                              ),
                      ),
                    ],
                  ),
                );
              },
            ),
          ),

          // Tells people a newer app exists, while the device waits for the computer.
          if (_update != null && !_decoderEngine.isConnected)
            Positioned(
              top: 0,
              left: 0,
              right: 0,
              child: SafeArea(
                child: Material(
                  color: const Color(0xFF1C3D6E),
                  child: InkWell(
                    onTap: () => _updates.open(_update!),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 16,
                        vertical: 12,
                      ),
                      child: Row(
                        mainAxisAlignment: MainAxisAlignment.center,
                        children: [
                          const Icon(
                            Icons.system_update,
                            color: Colors.white,
                            size: 20,
                          ),
                          const SizedBox(width: 12),
                          Flexible(
                            child: Text(
                              l10n.updateAvailable(_update!.version),
                              style: const TextStyle(
                                color: Colors.white,
                                fontSize: 14,
                                fontWeight: FontWeight.w500,
                              ),
                            ),
                          ),
                          const SizedBox(width: 8),
                          const Icon(
                            Icons.open_in_new,
                            color: Colors.white70,
                            size: 18,
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),

          // Where the keyboard types into: nothing to see, and out of the way of touches.
          Positioned(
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
          ),

          // The keys the keyboard lacks, right above it.
          if (_decoderEngine.isConnected &&
              _typingFocus.hasFocus &&
              _extraKeysShown)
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
          if (_decoderEngine.isConnected)
            Positioned(
              top: 24,
              left: 24,
              child: _fading(
                Tooltip(
                  message: l10n.keyboardTooltip,
                  child: Material(
                    color: _typingFocus.hasFocus
                        ? const Color(0xFF3584E4)
                        : const Color(0xB32D2D2D),
                    shape: const CircleBorder(),
                    child: IconButton(
                      icon: const Icon(Icons.keyboard, color: Colors.white),
                      onPressed: () {
                        _showControls();
                        _toggleKeyboard();
                      },
                    ),
                  ),
                ),
              ),
            ),

          // Button that opens the touch guide, next to the keyboard button.
          if (_decoderEngine.isConnected)
            Positioned(
              top: 24,
              left: 80,
              child: _fading(
                Tooltip(
                  message: l10n.touchGuide,
                  child: Material(
                    color: _showTouchGuide
                        ? const Color(0xFF3584E4)
                        : const Color(0xB32D2D2D),
                    shape: const CircleBorder(),
                    child: IconButton(
                      icon: const Icon(Icons.help_outline, color: Colors.white),
                      onPressed: () {
                        _showControls();
                        setState(() => _showTouchGuide = !_showTouchGuide);
                      },
                    ),
                  ),
                ),
              ),
            ),

          // Button that shows or hides the extra keys, while the keyboard is up.
          if (_decoderEngine.isConnected && _typingFocus.hasFocus)
            Positioned(
              top: 80,
              left: 24,
              child: _fading(
                ExcludeFocus(
                  child: Tooltip(
                    message: l10n.extraKeysTooltip,
                    child: Material(
                      color: _extraKeysShown
                          ? const Color(0xFF3584E4)
                          : const Color(0xB32D2D2D),
                      shape: const CircleBorder(),
                      child: IconButton(
                        icon: const Icon(Icons.more_horiz, color: Colors.white),
                        onPressed: () {
                          _showControls();
                          _toggleExtraKeys();
                        },
                      ),
                    ),
                  ),
                ),
              ),
            ),

          // Shown for as long as the microphone is being sent to the computer.
          if (_decoderEngine.isMicActive)
            Positioned(
              top: 24,
              right: 24,
              child: Semantics(
                label: l10n.micActiveLabel,
                child: Container(
                  padding: EdgeInsets.symmetric(
                    horizontal: _micLabelOpen ? 12 : 8,
                    vertical: 8,
                  ),
                  decoration: BoxDecoration(
                    color: const Color(0xE6C01C28),
                    borderRadius: BorderRadius.circular(20),
                  ),
                  child: AnimatedSize(
                    duration: const Duration(milliseconds: 300),
                    curve: Curves.easeInOut,
                    alignment: Alignment.centerLeft,
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        const Icon(Icons.mic, color: Colors.white, size: 18),
                        if (_micLabelOpen) ...[
                          const SizedBox(width: 6),
                          Text(
                            l10n.micActiveLabel,
                            softWrap: false,
                            style: const TextStyle(
                              color: Colors.white,
                              fontSize: 13,
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              ),
            ),

          // Touch guide Overlay Dialog
          if (_showTouchGuide)
            Center(
              child: Container(
                width: 360,
                padding: const EdgeInsets.all(24),
                decoration: BoxDecoration(
                  color: const Color(0xFF2D2D2D),
                  borderRadius: BorderRadius.circular(20),
                  border: Border.all(color: Colors.white12),
                  boxShadow: const [
                    BoxShadow(color: Colors.black54, blurRadius: 20),
                  ],
                ),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      mainAxisAlignment: MainAxisAlignment.spaceBetween,
                      children: [
                        Text(
                          l10n.touchControls,
                          style: const TextStyle(
                            color: Colors.white,
                            fontSize: 16,
                            fontWeight: FontWeight.bold,
                          ),
                        ),
                        IconButton(
                          icon: const Icon(Icons.close, color: Colors.white70),
                          onPressed: () =>
                              setState(() => _showTouchGuide = false),
                        ),
                      ],
                    ),
                    const Divider(color: Colors.white12),
                    const SizedBox(height: 8),
                    _buildGuideRow(
                      Icons.touch_app,
                      l10n.touchTitle,
                      l10n.touchSubtitle,
                    ),
                    _buildGuideRow(
                      Icons.edit,
                      l10n.stylusTitle,
                      l10n.stylusSubtitle,
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }

  /// Renders a single icon/title/subtitle row within the touch guide overlay.
  Widget _buildGuideRow(IconData icon, String title, String subtitle) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: Row(
        children: [
          Icon(icon, color: const Color(0xFF3584E4), size: 24),
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  title,
                  style: const TextStyle(
                    color: Colors.white,
                    fontSize: 13,
                    fontWeight: FontWeight.bold,
                  ),
                ),
                Text(
                  subtitle,
                  style: const TextStyle(color: Colors.white70, fontSize: 11),
                ),
              ],
            ),
          ),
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
