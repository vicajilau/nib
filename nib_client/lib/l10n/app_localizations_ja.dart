// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Japanese (`ja`).
class AppLocalizationsJa extends AppLocalizations {
  AppLocalizationsJa([String locale = 'ja']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'Nib ホストを待っています...';

  @override
  String get nibActive => 'Nib 動作中';

  @override
  String get touchGuide => 'タッチガイド';

  @override
  String get hideGuide => 'ガイドを隠す';

  @override
  String get touchControls => 'タッチとペンの操作';

  @override
  String get stylusTitle => 'ペン';

  @override
  String get stylusSubtitle => '高精度ポインター';

  @override
  String get touchTitle => 'タッチ';

  @override
  String get touchSubtitle => 'GNOME のタッチスクリーンとして動作：タップ、ドラッグ、長押し';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'Wi-Fi で接続';

  @override
  String get wifiPairInstructions =>
      'コンピューターをペアリングするには、下のボタンを押してから、コンピューターで Nib を開き、このデバイスを選んでください。比較用のコードがここに表示されます。';

  @override
  String get wifiPairStart => 'コンピューターをペアリング';

  @override
  String get wifiPairCancel => 'キャンセル';

  @override
  String get wifiWaitingForComputer => 'コンピューターを待っています…';

  @override
  String get wifiCodeTitle => 'コンピューターにこのコードが表示されていますか？';

  @override
  String get wifiCodeMatch => '一致します';

  @override
  String get wifiCodeDiffer => '一致しません';

  @override
  String get wifiPairedComputers => 'ペアリング済みのコンピューター';

  @override
  String get wifiNoComputers => 'ペアリング済みのコンピューターはまだありません';

  @override
  String get wifiForget => '削除';

  @override
  String wifiForgetTitle(String name) {
    return '$name を削除しますか？';
  }

  @override
  String get wifiForgetBody => 'このコンピューターを使うには、もう一度ペアリングが必要です。';

  @override
  String wifiComputerName(String id) {
    return 'コンピューター $id';
  }

  @override
  String get wifiPaired => 'コンピューターをペアリングしました';

  @override
  String get wifiPairFailed => 'ペアリングが完了しませんでした';

  @override
  String wifiPairedWith(String name) {
    return '$name とペアリングしました';
  }

  @override
  String get wifiPairedNext => 'そのコンピューターからストリームを開始してください。';

  @override
  String get wifiClose => '閉じる';

  @override
  String get wifiThisDevice => 'このデバイス';

  @override
  String get wifiRename => '名前を変更';

  @override
  String get wifiRenameTitle => 'このデバイスの名前';

  @override
  String get wifiRenameHint =>
      'コンピュータに表示される名前です。同じ名前のデバイスがあっても、コンピュータはIDで区別します。';

  @override
  String get wifiRenameSave => '保存';

  @override
  String wifiRenameSuggested(String name) {
    return '$name を使う';
  }

  @override
  String get wifiNameTooLong => '名前が長すぎます';

  @override
  String updateAvailable(String version) {
    return 'アップデートがあります：$version';
  }

  @override
  String get keyboardTooltip => 'キーボード';

  @override
  String get extraKeysTooltip => '追加キー';

  @override
  String get controlsTooltip => 'コントロールを表示';

  @override
  String get micActiveLabel => 'マイクがオン';

  @override
  String get cameraActiveLabel => 'カメラがオン';

  @override
  String get mouseGesturesTooltip => 'マウスジェスチャー';

  @override
  String get mouseGesturesOn =>
      'マウスジェスチャー オン：長押ししてドラッグで選択、長押しして離すと右クリック、2本指でスクロール';

  @override
  String get mouseGesturesOff => 'マウスジェスチャー オフ';
}
