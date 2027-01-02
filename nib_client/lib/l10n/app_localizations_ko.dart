// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Korean (`ko`).
class AppLocalizationsKo extends AppLocalizations {
  AppLocalizationsKo([String locale = 'ko']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'Nib 호스트를 기다리는 중...';

  @override
  String get nibActive => 'Nib 활성';

  @override
  String get touchGuide => '터치 가이드';

  @override
  String get hideGuide => '가이드 숨기기';

  @override
  String get touchControls => '터치 및 펜 조작';

  @override
  String get stylusTitle => '펜';

  @override
  String get stylusSubtitle => '정밀 포인터';

  @override
  String get touchTitle => '터치';

  @override
  String get touchSubtitle => 'GNOME 터치스크린처럼 동작: 탭, 드래그, 길게 누르기';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'Wi-Fi로 연결';

  @override
  String get wifiPairInstructions =>
      '컴퓨터를 페어링하려면 아래 버튼을 누른 다음 컴퓨터에서 Nib를 열고 이 기기를 선택하세요. 비교할 코드가 여기에 표시됩니다.';

  @override
  String get wifiPairStart => '컴퓨터 페어링';

  @override
  String get wifiPairCancel => '취소';

  @override
  String get wifiWaitingForComputer => '컴퓨터를 기다리는 중…';

  @override
  String get wifiCodeTitle => '컴퓨터에 이 코드가 표시되나요?';

  @override
  String get wifiCodeMatch => '일치합니다';

  @override
  String get wifiCodeDiffer => '다릅니다';

  @override
  String get wifiPairedComputers => '페어링된 컴퓨터';

  @override
  String get wifiNoComputers => '아직 페어링된 컴퓨터가 없습니다';

  @override
  String get wifiForget => '삭제';

  @override
  String wifiForgetTitle(String name) {
    return '$name을(를) 삭제할까요?';
  }

  @override
  String get wifiForgetBody => '이 컴퓨터를 사용하려면 다시 페어링해야 합니다.';

  @override
  String wifiComputerName(String id) {
    return '컴퓨터 $id';
  }

  @override
  String get wifiPaired => '컴퓨터가 페어링되었습니다';

  @override
  String get wifiPairFailed => '페어링이 완료되지 않았습니다';

  @override
  String wifiPairedWith(String name) {
    return '$name와(과) 페어링됨';
  }

  @override
  String get wifiPairedNext => '이제 해당 컴퓨터에서 스트림을 시작하세요.';

  @override
  String get wifiClose => '닫기';

  @override
  String get wifiThisDevice => '이 기기';

  @override
  String get wifiRename => '이름 변경';

  @override
  String get wifiRenameTitle => '이 기기의 이름';

  @override
  String get wifiRenameHint =>
      '컴퓨터에 표시되는 이름입니다. 이름이 같은 기기가 있어도 컴퓨터가 ID로 구분합니다.';

  @override
  String get wifiRenameSave => '저장';

  @override
  String wifiRenameSuggested(String name) {
    return '$name 사용';
  }

  @override
  String get wifiNameTooLong => '이름이 너무 깁니다';

  @override
  String updateAvailable(String version) {
    return '업데이트 가능: $version';
  }

  @override
  String get keyboardTooltip => '키보드';

  @override
  String get extraKeysTooltip => '추가 키';

  @override
  String get controlsTooltip => '컨트롤 표시';

  @override
  String get micActiveLabel => '마이크 켜짐';

  @override
  String get cameraActiveLabel => '카메라 켜짐';

  @override
  String get mouseGesturesTooltip => '마우스 제스처';

  @override
  String get mouseGesturesOn =>
      '마우스 제스처 켬: 길게 누른 채 드래그하면 선택, 길게 눌렀다 떼면 오른쪽 클릭, 두 손가락으로 스크롤';

  @override
  String get mouseGesturesOff => '마우스 제스처 끔';
}
