// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Arabic (`ar`).
class AppLocalizationsAr extends AppLocalizations {
  AppLocalizationsAr([String locale = 'ar']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'في انتظار مضيف Nib...';

  @override
  String get nibActive => 'Nib يعمل';

  @override
  String get touchGuide => 'دليل اللمس';

  @override
  String get hideGuide => 'إخفاء الدليل';

  @override
  String get touchControls => 'عناصر التحكم باللمس والقلم';

  @override
  String get stylusTitle => 'القلم';

  @override
  String get stylusSubtitle => 'مؤشر دقيق';

  @override
  String get touchTitle => 'اللمس';

  @override
  String get touchSubtitle =>
      'يعمل كشاشة لمس في GNOME: المس، اسحب، اضغط مطولًا';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'الاتصال عبر Wi-Fi';

  @override
  String get wifiPairInstructions =>
      'لإقران حاسوب، اضغط الزر أدناه، ثم افتح Nib على الحاسوب واختر هذا الجهاز. سيظهر هنا رمز للمقارنة.';

  @override
  String get wifiPairStart => 'إقران حاسوب';

  @override
  String get wifiPairCancel => 'إلغاء';

  @override
  String get wifiWaitingForComputer => 'بانتظار الحاسوب…';

  @override
  String get wifiCodeTitle => 'هل يعرض الحاسوب هذا الرمز؟';

  @override
  String get wifiCodeMatch => 'متطابقان';

  @override
  String get wifiCodeDiffer => 'مختلفان';

  @override
  String get wifiPairedComputers => 'الحواسيب المقترنة';

  @override
  String get wifiNoComputers => 'لا توجد حواسيب مقترنة بعد';

  @override
  String get wifiForget => 'نسيان';

  @override
  String wifiForgetTitle(String name) {
    return 'هل تريد نسيان $name؟';
  }

  @override
  String get wifiForgetBody =>
      'ستحتاج إلى إقرانهما من جديد لاستخدام هذا الحاسوب.';

  @override
  String wifiComputerName(String id) {
    return 'الحاسوب $id';
  }

  @override
  String get wifiPaired => 'تم إقران الحاسوب';

  @override
  String get wifiPairFailed => 'لم يكتمل الإقران';

  @override
  String wifiPairedWith(String name) {
    return 'تم الاقتران مع $name';
  }

  @override
  String get wifiPairedNext => 'ابدأ البث الآن من ذلك الحاسوب.';

  @override
  String get wifiClose => 'إغلاق';

  @override
  String get wifiThisDevice => 'هذا الجهاز';

  @override
  String get wifiRename => 'إعادة التسمية';

  @override
  String get wifiRenameTitle => 'اسم هذا الجهاز';

  @override
  String get wifiRenameHint =>
      'هذا هو الاسم الذي يعرضه الكمبيوتر. يمكن أن تتشابه أسماء الأجهزة، فالكمبيوتر يميّزها بمعرّفها.';

  @override
  String get wifiRenameSave => 'حفظ';

  @override
  String wifiRenameSuggested(String name) {
    return 'استخدام $name';
  }

  @override
  String get wifiNameTooLong => 'الاسم طويل جدًا';

  @override
  String updateAvailable(String version) {
    return 'يتوفر تحديث: $version';
  }

  @override
  String get keyboardTooltip => 'لوحة المفاتيح';

  @override
  String get extraKeysTooltip => 'مفاتيح إضافية';

  @override
  String get controlsTooltip => 'إظهار عناصر التحكم';

  @override
  String get micActiveLabel => 'الميكروفون قيد التشغيل';

  @override
  String get cameraActiveLabel => 'الكاميرا قيد التشغيل';

  @override
  String get mouseGesturesTooltip => 'إيماءات الفأرة';

  @override
  String get mouseGesturesOn =>
      'إيماءات الفأرة مفعّلة: اضغط مطوّلًا واسحب للتحديد، اضغط مطوّلًا ثم ارفع للنقر بالزر الأيمن، وإصبعان للتمرير';

  @override
  String get mouseGesturesOff => 'إيماءات الفأرة متوقفة';
}
