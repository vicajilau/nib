import 'package:material_ui/material_ui.dart';

import 'active_badge.dart';

/// The microphone and camera badges, as one column that sits in the top right corner while the
/// thing is new, and then flies to the tab on the right edge and fades out there. The tab shows
/// the same thing from then on, so it is out of the picture's way but never gone: it is what tells
/// the user that the device is sending sound or picture.
///
/// It goes in a [Stack], as a positioned child.
class ActiveBadges extends StatelessWidget {
  const ActiveBadges({
    super.key,
    required this.micLabel,
    required this.cameraLabel,
    required this.micOpen,
    required this.cameraOpen,
    required this.mic,
    required this.camera,
    required this.docked,
    required this.dockedCenter,
  });

  /// What each badge says when it is open.
  final String micLabel;
  final String cameraLabel;

  /// Whether each badge is open, with its words, or folded into its icon.
  final bool micOpen;
  final bool cameraOpen;

  /// Whether the microphone and the camera are on.
  final bool mic;
  final bool camera;

  /// Whether the badges have gone into the tab.
  final bool docked;

  /// How far from the top of the screen the middle of the tab is, which is where they go.
  final double dockedCenter;

  /// How tall a badge is, and the space between them.
  static const double badgeHeight = 34;
  static const double gap = 8;

  /// How small they get on the way to the tab.
  static const double dockedScale = 0.3;

  /// How long the flight takes.
  static const Duration flight = Duration(milliseconds: 700);

  @override
  Widget build(BuildContext context) {
    final count = (mic ? 1 : 0) + (camera ? 1 : 0);
    final height = count * badgeHeight + (count > 1 ? gap : 0);
    final dockedTop = dockedCenter - height * dockedScale / 2;
    return AnimatedPositioned(
      duration: flight,
      curve: Curves.easeInOutCubic,
      top: docked ? dockedTop : 24,
      right: docked ? 0 : 24,
      child: AnimatedScale(
        duration: flight,
        curve: Curves.easeInOutCubic,
        scale: docked ? dockedScale : 1,
        alignment: Alignment.topRight,
        child: AnimatedOpacity(
          duration: flight,
          curve: Curves.easeIn,
          opacity: docked ? 0 : 1,
          // Once it is in the tab, the tab says it, not this.
          child: ExcludeSemantics(
            excluding: docked,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.end,
              spacing: gap,
              children: [
                if (mic)
                  ActiveBadge(icon: Icons.mic, label: micLabel, open: micOpen),
                if (camera)
                  ActiveBadge(
                    icon: Icons.videocam,
                    label: cameraLabel,
                    open: cameraOpen,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
