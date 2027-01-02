// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Catalan Valencian (`ca`).
class AppLocalizationsCa extends AppLocalizations {
  AppLocalizationsCa([String locale = 'ca']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'Esperant l\'amfitrió de Nib...';

  @override
  String get nibActive => 'Nib actiu';

  @override
  String get touchGuide => 'Guia tàctil';

  @override
  String get hideGuide => 'Amaga la guia';

  @override
  String get touchControls => 'Controls tàctils i de llapis';

  @override
  String get stylusTitle => 'Llapis';

  @override
  String get stylusSubtitle => 'Punter de precisió';

  @override
  String get touchTitle => 'Tàctil';

  @override
  String get touchSubtitle =>
      'Funciona com una pantalla tàctil del GNOME: toca, arrossega, manté premut';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'Connecta per Wi-Fi';

  @override
  String get wifiPairInstructions =>
      'Per aparellar un ordinador, premeu el botó de sota, obriu Nib a l\'ordinador i trieu aquest dispositiu. Aquí apareixerà un codi per comparar.';

  @override
  String get wifiPairStart => 'Aparella un ordinador';

  @override
  String get wifiPairCancel => 'Cancel·la';

  @override
  String get wifiWaitingForComputer => 'Esperant l\'ordinador…';

  @override
  String get wifiCodeTitle => 'L\'ordinador mostra aquest codi?';

  @override
  String get wifiCodeMatch => 'Coincideixen';

  @override
  String get wifiCodeDiffer => 'Són diferents';

  @override
  String get wifiPairedComputers => 'Ordinadors aparellats';

  @override
  String get wifiNoComputers => 'Cap ordinador aparellat encara';

  @override
  String get wifiForget => 'Oblida';

  @override
  String wifiForgetTitle(String name) {
    return 'Voleu oblidar $name?';
  }

  @override
  String get wifiForgetBody =>
      'Caldrà aparellar-los de nou per usar aquest ordinador.';

  @override
  String wifiComputerName(String id) {
    return 'Ordinador $id';
  }

  @override
  String get wifiPaired => 'Ordinador aparellat';

  @override
  String get wifiPairFailed => 'No s\'ha completat l\'aparellament';

  @override
  String wifiPairedWith(String name) {
    return 'Aparellat amb $name';
  }

  @override
  String get wifiPairedNext => 'Ara inicieu l\'stream des d\'aquest equip.';

  @override
  String get wifiClose => 'Tanca';

  @override
  String get wifiThisDevice => 'Aquest dispositiu';

  @override
  String get wifiRename => 'Canvia el nom';

  @override
  String get wifiRenameTitle => 'Nom d\'aquest dispositiu';

  @override
  String get wifiRenameHint =>
      'És el nom que mostra l\'equip. Diversos dispositius poden dir-se igual: l\'equip els distingeix pel seu id.';

  @override
  String get wifiRenameSave => 'Desa';

  @override
  String wifiRenameSuggested(String name) {
    return 'Fes servir $name';
  }

  @override
  String get wifiNameTooLong => 'El nom és massa llarg';

  @override
  String updateAvailable(String version) {
    return 'Actualització disponible: $version';
  }

  @override
  String get keyboardTooltip => 'Teclat';

  @override
  String get extraKeysTooltip => 'Tecles extra';

  @override
  String get controlsTooltip => 'Mostra els controls';

  @override
  String get micActiveLabel => 'Micròfon activat';

  @override
  String get cameraActiveLabel => 'Càmera activada';

  @override
  String get mouseGesturesTooltip => 'Gestos de ratolí';

  @override
  String get mouseGesturesOn =>
      'Gestos de ratolí activats: mantén i arrossega per seleccionar, mantén i deixa anar per al clic dret, dos dits per desplaçar';

  @override
  String get mouseGesturesOff => 'Gestos de ratolí desactivats';
}
