// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for German (`de`).
class AppLocalizationsDe extends AppLocalizations {
  AppLocalizationsDe([String locale = 'de']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'Warte auf den Nib-Host...';

  @override
  String get nibActive => 'Nib aktiv';

  @override
  String get touchGuide => 'Touch-Anleitung';

  @override
  String get hideGuide => 'Anleitung ausblenden';

  @override
  String get touchControls => 'Touch- & Stiftsteuerung';

  @override
  String get stylusTitle => 'Stift';

  @override
  String get stylusSubtitle => 'Präziser Zeiger';

  @override
  String get touchTitle => 'Touch';

  @override
  String get touchSubtitle =>
      'Funktioniert wie ein GNOME-Touchscreen: tippen, ziehen, lange drücken';

  @override
  String get wifiButton => 'WLAN';

  @override
  String get wifiPanelTitle => 'Über WLAN verbinden';

  @override
  String get wifiPairInstructions =>
      'Um einen Computer zu koppeln, tippe unten auf die Schaltfläche, öffne dann Nib auf dem Computer und wähle dieses Gerät. Hier erscheint ein Code zum Vergleichen.';

  @override
  String get wifiPairStart => 'Computer koppeln';

  @override
  String get wifiPairCancel => 'Abbrechen';

  @override
  String get wifiWaitingForComputer => 'Warte auf den Computer…';

  @override
  String get wifiCodeTitle => 'Zeigt der Computer diesen Code an?';

  @override
  String get wifiCodeMatch => 'Sie stimmen überein';

  @override
  String get wifiCodeDiffer => 'Sie unterscheiden sich';

  @override
  String get wifiPairedComputers => 'Gekoppelte Computer';

  @override
  String get wifiNoComputers => 'Noch kein Computer gekoppelt';

  @override
  String get wifiForget => 'Entfernen';

  @override
  String wifiForgetTitle(String name) {
    return '$name entfernen?';
  }

  @override
  String get wifiForgetBody =>
      'Du musst sie erneut koppeln, um diesen Computer zu verwenden.';

  @override
  String wifiComputerName(String id) {
    return 'Computer $id';
  }

  @override
  String get wifiPaired => 'Computer gekoppelt';

  @override
  String get wifiPairFailed => 'Die Kopplung wurde nicht abgeschlossen';

  @override
  String wifiPairedWith(String name) {
    return 'Mit $name gekoppelt';
  }

  @override
  String get wifiPairedNext => 'Starte jetzt den Stream auf diesem Computer.';

  @override
  String get wifiClose => 'Schließen';

  @override
  String get wifiThisDevice => 'Dieses Gerät';

  @override
  String get wifiRename => 'Umbenennen';

  @override
  String get wifiRenameTitle => 'Name dieses Geräts';

  @override
  String get wifiRenameHint =>
      'So zeigt der Computer dieses Gerät an. Mehrere Geräte dürfen gleich heißen: Der Computer unterscheidet sie an ihrer ID.';

  @override
  String get wifiRenameSave => 'Speichern';

  @override
  String wifiRenameSuggested(String name) {
    return '$name verwenden';
  }

  @override
  String get wifiNameTooLong => 'Der Name ist zu lang';

  @override
  String updateAvailable(String version) {
    return 'Update verfügbar: $version';
  }

  @override
  String get keyboardTooltip => 'Tastatur';

  @override
  String get extraKeysTooltip => 'Zusatztasten';

  @override
  String get controlsTooltip => 'Steuerelemente anzeigen';

  @override
  String get micActiveLabel => 'Mikrofon an';

  @override
  String get cameraActiveLabel => 'Kamera an';

  @override
  String get mouseGesturesTooltip => 'Mausgesten';

  @override
  String get mouseGesturesOn =>
      'Mausgesten an: halten und ziehen zum Markieren, halten und loslassen für Rechtsklick, zwei Finger zum Scrollen';

  @override
  String get mouseGesturesOff => 'Mausgesten aus';
}
