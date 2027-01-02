// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Italian (`it`).
class AppLocalizationsIt extends AppLocalizations {
  AppLocalizationsIt([String locale = 'it']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'In attesa dell\'host Nib...';

  @override
  String get nibActive => 'Nib attivo';

  @override
  String get touchGuide => 'Guida al tocco';

  @override
  String get hideGuide => 'Nascondi guida';

  @override
  String get touchControls => 'Controlli touch e pennino';

  @override
  String get stylusTitle => 'Pennino';

  @override
  String get stylusSubtitle => 'Puntatore di precisione';

  @override
  String get touchTitle => 'Tocco';

  @override
  String get touchSubtitle =>
      'Funziona come un touchscreen GNOME: tocca, trascina, tieni premuto';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'Connetti via Wi-Fi';

  @override
  String get wifiPairInstructions =>
      'Per associare un computer, premi il pulsante qui sotto, poi apri Nib sul computer e scegli questo dispositivo. Qui apparirà un codice da confrontare.';

  @override
  String get wifiPairStart => 'Associa un computer';

  @override
  String get wifiPairCancel => 'Annulla';

  @override
  String get wifiWaitingForComputer => 'In attesa del computer…';

  @override
  String get wifiCodeTitle => 'Il computer mostra questo codice?';

  @override
  String get wifiCodeMatch => 'Coincidono';

  @override
  String get wifiCodeDiffer => 'Sono diversi';

  @override
  String get wifiPairedComputers => 'Computer associati';

  @override
  String get wifiNoComputers => 'Nessun computer ancora associato';

  @override
  String get wifiForget => 'Dimentica';

  @override
  String wifiForgetTitle(String name) {
    return 'Dimenticare $name?';
  }

  @override
  String get wifiForgetBody =>
      'Dovrai associarli di nuovo per usare questo computer.';

  @override
  String wifiComputerName(String id) {
    return 'Computer $id';
  }

  @override
  String get wifiPaired => 'Computer associato';

  @override
  String get wifiPairFailed => 'Associazione non completata';

  @override
  String wifiPairedWith(String name) {
    return 'Abbinato a $name';
  }

  @override
  String get wifiPairedNext => 'Ora avvia lo stream da quel computer.';

  @override
  String get wifiClose => 'Chiudi';

  @override
  String get wifiThisDevice => 'Questo dispositivo';

  @override
  String get wifiRename => 'Rinomina';

  @override
  String get wifiRenameTitle => 'Nome di questo dispositivo';

  @override
  String get wifiRenameHint =>
      'È il nome mostrato dal computer. Più dispositivi possono avere lo stesso nome: il computer li distingue dal loro id.';

  @override
  String get wifiRenameSave => 'Salva';

  @override
  String wifiRenameSuggested(String name) {
    return 'Usa $name';
  }

  @override
  String get wifiNameTooLong => 'Il nome è troppo lungo';

  @override
  String updateAvailable(String version) {
    return 'Aggiornamento disponibile: $version';
  }

  @override
  String get keyboardTooltip => 'Tastiera';

  @override
  String get extraKeysTooltip => 'Tasti extra';

  @override
  String get controlsTooltip => 'Mostra i controlli';

  @override
  String get micActiveLabel => 'Microfono attivo';

  @override
  String get cameraActiveLabel => 'Fotocamera attiva';

  @override
  String get mouseGesturesTooltip => 'Gesti del mouse';

  @override
  String get mouseGesturesOn =>
      'Gesti del mouse attivi: tieni premuto e trascina per selezionare, tieni premuto e rilascia per il clic destro, due dita per scorrere';

  @override
  String get mouseGesturesOff => 'Gesti del mouse disattivati';
}
