// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Russian (`ru`).
class AppLocalizationsRu extends AppLocalizations {
  AppLocalizationsRu([String locale = 'ru']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'Ожидание хоста Nib...';

  @override
  String get nibActive => 'Nib активен';

  @override
  String get touchGuide => 'Подсказка по касаниям';

  @override
  String get hideGuide => 'Скрыть подсказку';

  @override
  String get touchControls => 'Управление касаниями и стилусом';

  @override
  String get stylusTitle => 'Стилус';

  @override
  String get stylusSubtitle => 'Точный указатель';

  @override
  String get touchTitle => 'Касание';

  @override
  String get touchSubtitle =>
      'Работает как сенсорный экран GNOME: касание, перетаскивание, долгое нажатие';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'Подключение по Wi-Fi';

  @override
  String get wifiPairInstructions =>
      'Чтобы сопрячь компьютер, нажмите кнопку ниже, затем откройте Nib на компьютере и выберите это устройство. Здесь появится код для сравнения.';

  @override
  String get wifiPairStart => 'Сопрячь компьютер';

  @override
  String get wifiPairCancel => 'Отмена';

  @override
  String get wifiWaitingForComputer => 'Ожидание компьютера…';

  @override
  String get wifiCodeTitle => 'Компьютер показывает этот код?';

  @override
  String get wifiCodeMatch => 'Совпадают';

  @override
  String get wifiCodeDiffer => 'Не совпадают';

  @override
  String get wifiPairedComputers => 'Сопряжённые компьютеры';

  @override
  String get wifiNoComputers => 'Пока нет сопряжённых компьютеров';

  @override
  String get wifiForget => 'Забыть';

  @override
  String wifiForgetTitle(String name) {
    return 'Забыть «$name»?';
  }

  @override
  String get wifiForgetBody =>
      'Чтобы использовать этот компьютер, их придётся сопрячь заново.';

  @override
  String wifiComputerName(String id) {
    return 'Компьютер $id';
  }

  @override
  String get wifiPaired => 'Компьютер сопряжён';

  @override
  String get wifiPairFailed => 'Сопряжение не завершено';

  @override
  String wifiPairedWith(String name) {
    return 'Сопряжено с $name';
  }

  @override
  String get wifiPairedNext =>
      'Теперь запустите трансляцию с этого компьютера.';

  @override
  String get wifiClose => 'Закрыть';

  @override
  String get wifiThisDevice => 'Это устройство';

  @override
  String get wifiRename => 'Переименовать';

  @override
  String get wifiRenameTitle => 'Название этого устройства';

  @override
  String get wifiRenameHint =>
      'Так устройство отображается на компьютере. Названия могут совпадать: компьютер различает устройства по идентификатору.';

  @override
  String get wifiRenameSave => 'Сохранить';

  @override
  String wifiRenameSuggested(String name) {
    return 'Использовать $name';
  }

  @override
  String get wifiNameTooLong => 'Название слишком длинное';

  @override
  String updateAvailable(String version) {
    return 'Доступно обновление: $version';
  }

  @override
  String get keyboardTooltip => 'Клавиатура';

  @override
  String get extraKeysTooltip => 'Доп. клавиши';

  @override
  String get controlsTooltip => 'Показать элементы управления';

  @override
  String get micActiveLabel => 'Микрофон включён';

  @override
  String get cameraActiveLabel => 'Камера включена';

  @override
  String get mouseGesturesTooltip => 'Жесты мыши';

  @override
  String get mouseGesturesOn =>
      'Жесты мыши включены: удерживайте и тяните для выделения, удерживайте и отпустите для правого клика, два пальца — прокрутка';

  @override
  String get mouseGesturesOff => 'Жесты мыши выключены';
}
