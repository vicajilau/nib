import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';

/// A small tab on the right edge of the picture that brings up the controls when it is touched.
///
/// It is the only thing that does: a touch anywhere else belongs to the computer and must not
/// make buttons appear over it. The tab is meant to be easy to find and easy to ignore, so it is
/// faint, and a little wider to hit than it looks.
class ControlsHandle extends StatelessWidget {
  const ControlsHandle({super.key, required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final label = AppLocalizations.of(context)!.controlsTooltip;
    return Tooltip(
      message: label,
      child: Semantics(
        button: true,
        label: label,
        onTap: onTap,
        child: ExcludeSemantics(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: onTap,
            child: Container(
              width: 36,
              height: 96,
              alignment: Alignment.centerRight,
              child: Container(
                width: 16,
                height: 64,
                decoration: const BoxDecoration(
                  color: Color(0x662D2D2D),
                  borderRadius: BorderRadius.horizontal(
                    left: Radius.circular(10),
                  ),
                ),
                child: const Icon(
                  Icons.chevron_left,
                  color: Color(0xB3FFFFFF),
                  size: 16,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
