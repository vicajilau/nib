// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Portuguese (`pt`).
class AppLocalizationsPt extends AppLocalizations {
  AppLocalizationsPt([String locale = 'pt']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'Aguardando o host do Nib...';

  @override
  String get nibActive => 'Nib ativo';

  @override
  String get touchGuide => 'Guia de toque';

  @override
  String get hideGuide => 'Ocultar guia';

  @override
  String get touchControls => 'Controles de toque e caneta';

  @override
  String get stylusTitle => 'Caneta';

  @override
  String get stylusSubtitle => 'Ponteiro de precisão';

  @override
  String get touchTitle => 'Toque';

  @override
  String get touchSubtitle =>
      'Funciona como uma tela sensível ao toque do GNOME: toque, arraste, mantenha pressionado';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'Conectar por Wi-Fi';

  @override
  String get wifiPairInstructions =>
      'Para parear um computador, toque no botão abaixo, abra o Nib no computador e escolha este dispositivo. Um código aparecerá aqui para comparação.';

  @override
  String get wifiPairStart => 'Parear um computador';

  @override
  String get wifiPairCancel => 'Cancelar';

  @override
  String get wifiWaitingForComputer => 'Aguardando o computador…';

  @override
  String get wifiCodeTitle => 'O computador mostra este código?';

  @override
  String get wifiCodeMatch => 'São iguais';

  @override
  String get wifiCodeDiffer => 'São diferentes';

  @override
  String get wifiPairedComputers => 'Computadores pareados';

  @override
  String get wifiNoComputers => 'Nenhum computador pareado ainda';

  @override
  String get wifiForget => 'Esquecer';

  @override
  String wifiForgetTitle(String name) {
    return 'Esquecer $name?';
  }

  @override
  String get wifiForgetBody =>
      'Você precisará pareá-los novamente para usar este computador.';

  @override
  String wifiComputerName(String id) {
    return 'Computador $id';
  }

  @override
  String get wifiPaired => 'Computador pareado';

  @override
  String get wifiPairFailed => 'O pareamento não foi concluído';

  @override
  String wifiPairedWith(String name) {
    return 'Pareado com $name';
  }

  @override
  String get wifiPairedNext =>
      'Agora inicie a transmissão a partir desse computador.';

  @override
  String get wifiClose => 'Fechar';

  @override
  String get wifiThisDevice => 'Este dispositivo';

  @override
  String get wifiRename => 'Mudar o nome';

  @override
  String get wifiRenameTitle => 'Nome deste dispositivo';

  @override
  String get wifiRenameHint =>
      'É o nome que o computador mostra. Vários dispositivos podem ter o mesmo nome: o computador distingue-os pelo id.';

  @override
  String get wifiRenameSave => 'Guardar';

  @override
  String wifiRenameSuggested(String name) {
    return 'Usar $name';
  }

  @override
  String get wifiNameTooLong => 'O nome é demasiado longo';

  @override
  String updateAvailable(String version) {
    return 'Atualização disponível: $version';
  }

  @override
  String get keyboardTooltip => 'Teclado';

  @override
  String get extraKeysTooltip => 'Teclas extras';

  @override
  String get controlsTooltip => 'Mostrar controles';

  @override
  String get micActiveLabel => 'Microfone ativado';

  @override
  String get cameraActiveLabel => 'Câmera ativada';

  @override
  String get mouseGesturesTooltip => 'Gestos de mouse';

  @override
  String get mouseGesturesOn =>
      'Gestos de mouse ativados: segure e arraste para selecionar, segure e solte para clique direito, dois dedos para rolar';

  @override
  String get mouseGesturesOff => 'Gestos de mouse desativados';
}
