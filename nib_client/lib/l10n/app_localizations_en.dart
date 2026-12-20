// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class AppLocalizationsEn extends AppLocalizations {
  AppLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'Waiting for Nib host...';

  @override
  String get nibActive => 'Nib Active';

  @override
  String get gesturesGuide => 'Gestures Guide';

  @override
  String get hideGuide => 'Hide Guide';

  @override
  String get trackpadControls => 'Touch & Stylus Controls';

  @override
  String get threeFingersSwipeTitle => '3 Fingers Swipe';

  @override
  String get threeFingersSwipeSubtitle => 'GNOME Workspaces & Overview';

  @override
  String get stylusTitle => 'Stylus';

  @override
  String get stylusSubtitle => 'Precise pointer';

  @override
  String get touchTitle => 'Touch';

  @override
  String get touchSubtitle =>
      'Works as a GNOME touchscreen: tap, drag, long press';
}
