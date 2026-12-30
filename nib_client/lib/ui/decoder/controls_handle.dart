import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';

/// A small tab on the right edge of the picture that brings up the controls when it is touched.
///
/// It is the only thing that does: a touch anywhere else belongs to the computer and must not
/// make buttons appear over it. The tab is meant to be easy to find and easy to ignore, so it is
/// faint, and a little wider to hit than it looks.
///
/// While the microphone or the camera is on, a small red icon for each shows on the tab, above its
/// arrow: it is where the badges of the corner end up, so that the user can always see that the
/// device is sending something without anything covering the picture.
class ControlsHandle extends StatelessWidget {
  const ControlsHandle({
    super.key,
    required this.onTap,
    this.mic = false,
    this.camera = false,
  });

  final VoidCallback onTap;

  /// Whether the microphone and the camera are on.
  final bool mic;
  final bool camera;

  /// How much room each icon takes on the tab.
  static const double indicatorHeight = 18;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final label = l10n.controlsTooltip;
    final extra = (mic ? 1 : 0) + (camera ? 1 : 0);
    // What is on is said to a screen reader along with what the tab is for.
    final spoken = [
      label,
      if (mic) l10n.micActiveLabel,
      if (camera) l10n.cameraActiveLabel,
    ].join(', ');
    return Tooltip(
      message: label,
      child: Semantics(
        button: true,
        label: spoken,
        onTap: onTap,
        child: ExcludeSemantics(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: onTap,
            child: Container(
              width: 36,
              height: 96 + extra * indicatorHeight,
              alignment: Alignment.centerRight,
              child: Container(
                width: 16,
                height: 64 + extra * indicatorHeight,
                decoration: const BoxDecoration(
                  color: Color(0x662D2D2D),
                  borderRadius: BorderRadius.horizontal(
                    left: Radius.circular(10),
                  ),
                ),
                child: Column(
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    if (mic) _indicator(Icons.mic),
                    if (camera) _indicator(Icons.videocam),
                    const Icon(
                      Icons.chevron_left,
                      color: Color(0xB3FFFFFF),
                      size: 16,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _indicator(IconData icon) => SizedBox(
    height: indicatorHeight,
    child: Icon(icon, color: const Color(0xFFFF6B6B), size: 13),
  );
}
