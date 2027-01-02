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
  String get touchGuide => 'Touch Guide';

  @override
  String get hideGuide => 'Hide Guide';

  @override
  String get touchControls => 'Touch & Stylus Controls';

  @override
  String get stylusTitle => 'Stylus';

  @override
  String get stylusSubtitle => 'Precise pointer';

  @override
  String get touchTitle => 'Touch';

  @override
  String get touchSubtitle =>
      'Works as a GNOME touchscreen: tap, drag, long press';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'Connect over Wi-Fi';

  @override
  String get wifiPairInstructions =>
      'To pair a computer, press the button below, then open Nib on the computer and choose this device. A code will appear here to compare.';

  @override
  String get wifiPairStart => 'Pair a computer';

  @override
  String get wifiPairCancel => 'Cancel';

  @override
  String get wifiWaitingForComputer => 'Waiting for the computer…';

  @override
  String get wifiCodeTitle => 'Does the computer show this code?';

  @override
  String get wifiCodeMatch => 'They match';

  @override
  String get wifiCodeDiffer => 'They\'re different';

  @override
  String get wifiPairedComputers => 'Paired computers';

  @override
  String get wifiNoComputers => 'No computers paired yet';

  @override
  String get wifiForget => 'Forget';

  @override
  String wifiForgetTitle(String name) {
    return 'Forget $name?';
  }

  @override
  String get wifiForgetBody =>
      'You will need to pair them again to use this computer.';

  @override
  String wifiComputerName(String id) {
    return 'Computer $id';
  }

  @override
  String get wifiPaired => 'Computer paired';

  @override
  String get wifiPairFailed => 'Pairing was not completed';

  @override
  String wifiPairedWith(String name) {
    return 'Paired with $name';
  }

  @override
  String get wifiPairedNext => 'Now start the stream from that computer.';

  @override
  String get wifiClose => 'Close';

  @override
  String get wifiThisDevice => 'This device';

  @override
  String get wifiRename => 'Rename';

  @override
  String get wifiRenameTitle => 'Name of this device';

  @override
  String get wifiRenameHint =>
      'This is the name the computer shows. Devices can share a name: the computer tells them apart by their id.';

  @override
  String get wifiRenameSave => 'Save';

  @override
  String wifiRenameSuggested(String name) {
    return 'Use $name';
  }

  @override
  String get wifiNameTooLong => 'The name is too long';

  @override
  String updateAvailable(String version) {
    return 'Update available: $version';
  }

  @override
  String get keyboardTooltip => 'Keyboard';

  @override
  String get extraKeysTooltip => 'Extra keys';

  @override
  String get controlsTooltip => 'Show controls';

  @override
  String get micActiveLabel => 'Microphone on';

  @override
  String get cameraActiveLabel => 'Camera on';

  @override
  String get mouseGesturesTooltip => 'Mouse gestures';

  @override
  String get mouseGesturesOn =>
      'Mouse gestures on: hold and drag to select, hold and let go for a right click, two fingers to scroll';

  @override
  String get mouseGesturesOff => 'Mouse gestures off';
}
