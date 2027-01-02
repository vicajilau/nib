// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Spanish Castilian (`es`).
class AppLocalizationsEs extends AppLocalizations {
  AppLocalizationsEs([String locale = 'es']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'Esperando al equipo Nib...';

  @override
  String get nibActive => 'Nib Activo';

  @override
  String get touchGuide => 'Guía táctil';

  @override
  String get hideGuide => 'Ocultar Guía';

  @override
  String get touchControls => 'Táctil y lápiz';

  @override
  String get stylusTitle => 'Lápiz';

  @override
  String get stylusSubtitle => 'Puntero de precisión';

  @override
  String get touchTitle => 'Táctil';

  @override
  String get touchSubtitle =>
      'Funciona como pantalla táctil de GNOME: tocar, arrastrar, pulsación larga';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'Conectar por Wi-Fi';

  @override
  String get wifiPairInstructions =>
      'Para emparejar un equipo, pulsa el botón de abajo, abre Nib en el equipo y elige este dispositivo. Aquí aparecerá un código para comparar.';

  @override
  String get wifiPairStart => 'Emparejar un equipo';

  @override
  String get wifiPairCancel => 'Cancelar';

  @override
  String get wifiWaitingForComputer => 'Esperando al equipo…';

  @override
  String get wifiCodeTitle => '¿El equipo muestra este código?';

  @override
  String get wifiCodeMatch => 'Coinciden';

  @override
  String get wifiCodeDiffer => 'Son distintos';

  @override
  String get wifiPairedComputers => 'Equipos emparejados';

  @override
  String get wifiNoComputers => 'Aún no hay equipos emparejados';

  @override
  String get wifiForget => 'Olvidar';

  @override
  String wifiForgetTitle(String name) {
    return '¿Olvidar $name?';
  }

  @override
  String get wifiForgetBody =>
      'Tendrás que emparejarlos de nuevo para usar este equipo.';

  @override
  String wifiComputerName(String id) {
    return 'Equipo $id';
  }

  @override
  String get wifiPaired => 'Equipo emparejado';

  @override
  String get wifiPairFailed => 'No se completó el emparejamiento';

  @override
  String wifiPairedWith(String name) {
    return 'Emparejado con $name';
  }

  @override
  String get wifiPairedNext => 'Ahora inicia el stream desde ese equipo.';

  @override
  String get wifiClose => 'Cerrar';

  @override
  String get wifiThisDevice => 'Este dispositivo';

  @override
  String get wifiRename => 'Cambiar nombre';

  @override
  String get wifiRenameTitle => 'Nombre de este dispositivo';

  @override
  String get wifiRenameHint =>
      'Es el nombre que muestra el equipo. Varios dispositivos pueden llamarse igual: el equipo los distingue por su id.';

  @override
  String get wifiRenameSave => 'Guardar';

  @override
  String wifiRenameSuggested(String name) {
    return 'Usar $name';
  }

  @override
  String get wifiNameTooLong => 'El nombre es demasiado largo';

  @override
  String updateAvailable(String version) {
    return 'Actualización disponible: $version';
  }

  @override
  String get keyboardTooltip => 'Teclado';

  @override
  String get extraKeysTooltip => 'Teclas extra';

  @override
  String get controlsTooltip => 'Mostrar controles';

  @override
  String get micActiveLabel => 'Micrófono activado';

  @override
  String get cameraActiveLabel => 'Cámara activada';

  @override
  String get mouseGesturesTooltip => 'Gestos de ratón';

  @override
  String get mouseGesturesOn =>
      'Gestos de ratón activados: mantén y arrastra para seleccionar, mantén y suelta para clic derecho, dos dedos para desplazar';

  @override
  String get mouseGesturesOff => 'Gestos de ratón desactivados';
}
