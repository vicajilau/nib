// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class AppLocalizationsZh extends AppLocalizations {
  AppLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => '正在等待 Nib 主机...';

  @override
  String get nibActive => 'Nib 已启用';

  @override
  String get touchGuide => '触控指南';

  @override
  String get hideGuide => '隐藏指南';

  @override
  String get touchControls => '触控和手写笔操作';

  @override
  String get stylusTitle => '手写笔';

  @override
  String get stylusSubtitle => '精确指针';

  @override
  String get touchTitle => '触控';

  @override
  String get touchSubtitle => '像 GNOME 触摸屏一样工作：轻点、拖动、长按';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => '通过 Wi-Fi 连接';

  @override
  String get wifiPairInstructions =>
      '要配对电脑，请点按下方按钮，然后在电脑上打开 Nib 并选择此设备。这里会显示一个代码供你比对。';

  @override
  String get wifiPairStart => '配对电脑';

  @override
  String get wifiPairCancel => '取消';

  @override
  String get wifiWaitingForComputer => '正在等待电脑…';

  @override
  String get wifiCodeTitle => '电脑上显示的是这个代码吗？';

  @override
  String get wifiCodeMatch => '一致';

  @override
  String get wifiCodeDiffer => '不一致';

  @override
  String get wifiPairedComputers => '已配对的电脑';

  @override
  String get wifiNoComputers => '尚未配对任何电脑';

  @override
  String get wifiForget => '忘记';

  @override
  String wifiForgetTitle(String name) {
    return '要忘记 $name 吗？';
  }

  @override
  String get wifiForgetBody => '你需要重新配对才能使用这台电脑。';

  @override
  String wifiComputerName(String id) {
    return '电脑 $id';
  }

  @override
  String get wifiPaired => '电脑已配对';

  @override
  String get wifiPairFailed => '配对未完成';

  @override
  String wifiPairedWith(String name) {
    return '已与 $name 配对';
  }

  @override
  String get wifiPairedNext => '现在请在该电脑上开始串流。';

  @override
  String get wifiClose => '关闭';

  @override
  String get wifiThisDevice => '此设备';

  @override
  String get wifiRename => '重命名';

  @override
  String get wifiRenameTitle => '此设备的名称';

  @override
  String get wifiRenameHint => '这是电脑上显示的名称。多个设备可以同名，电脑会通过 ID 区分它们。';

  @override
  String get wifiRenameSave => '保存';

  @override
  String wifiRenameSuggested(String name) {
    return '使用 $name';
  }

  @override
  String get wifiNameTooLong => '名称太长';

  @override
  String updateAvailable(String version) {
    return '有可用更新：$version';
  }

  @override
  String get keyboardTooltip => '键盘';

  @override
  String get extraKeysTooltip => '扩展按键';

  @override
  String get controlsTooltip => '显示控件';

  @override
  String get micActiveLabel => '麦克风已开启';

  @override
  String get cameraActiveLabel => '摄像头已开启';

  @override
  String get mouseGesturesTooltip => '鼠标手势';

  @override
  String get mouseGesturesOn => '鼠标手势已开启：长按并拖动可选择，长按后松开为右键，双指滑动为滚动';

  @override
  String get mouseGesturesOff => '鼠标手势已关闭';
}
