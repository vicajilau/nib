import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'app_localizations_ar.dart';
import 'app_localizations_ca.dart';
import 'app_localizations_de.dart';
import 'app_localizations_en.dart';
import 'app_localizations_es.dart';
import 'app_localizations_fr.dart';
import 'app_localizations_it.dart';
import 'app_localizations_ja.dart';
import 'app_localizations_ko.dart';
import 'app_localizations_pt.dart';
import 'app_localizations_ru.dart';
import 'app_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of AppLocalizations
/// returned by `AppLocalizations.of(context)`.
///
/// Applications need to include `AppLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/app_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: AppLocalizations.localizationsDelegates,
///   supportedLocales: AppLocalizations.supportedLocales,
///   home: MyApplicationHome(),
/// );
/// ```
///
/// ## Update pubspec.yaml
///
/// Please make sure to update your pubspec.yaml to include the following
/// packages:
///
/// ```yaml
/// dependencies:
///   # Internationalization support.
///   flutter_localizations:
///     sdk: flutter
///   intl: any # Use the pinned version from flutter_localizations
///
///   # Rest of dependencies
/// ```
///
/// ## iOS Applications
///
/// iOS applications define key application metadata, including supported
/// locales, in an Info.plist file that is built into the application bundle.
/// To configure the locales supported by your app, you’ll need to edit this
/// file.
///
/// First, open your project’s ios/Runner.xcworkspace Xcode workspace file.
/// Then, in the Project Navigator, open the Info.plist file under the Runner
/// project’s Runner folder.
///
/// Next, select the Information Property List item, select Add Item from the
/// Editor menu, then select Localizations from the pop-up menu.
///
/// Select and expand the newly-created Localizations item then, for each
/// locale your application supports, add a new item and select the locale
/// you wish to add from the pop-up menu in the Value field. This list should
/// be consistent with the languages listed in the AppLocalizations.supportedLocales
/// property.
abstract class AppLocalizations {
  AppLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static AppLocalizations? of(BuildContext context) {
    return Localizations.of<AppLocalizations>(context, AppLocalizations);
  }

  static const LocalizationsDelegate<AppLocalizations> delegate =
      _AppLocalizationsDelegate();

  /// A list of this localizations delegate along with the default localizations
  /// delegates.
  ///
  /// Returns a list of localizations delegates containing this delegate along with
  /// GlobalMaterialLocalizations.delegates.
  ///
  /// Additional delegates can be added by appending to this list in
  /// MaterialApp. This list does not have to be used at all if a custom list
  /// of delegates is preferred or required.
  static const List<LocalizationsDelegate<dynamic>> localizationsDelegates =
      <LocalizationsDelegate<dynamic>>[
        delegate,
        ...GlobalMaterialLocalizations.delegates,
      ];

  /// A list of this localizations delegate's supported locales.
  static const List<Locale> supportedLocales = <Locale>[
    Locale('ar'),
    Locale('ca'),
    Locale('de'),
    Locale('en'),
    Locale('es'),
    Locale('fr'),
    Locale('it'),
    Locale('ja'),
    Locale('ko'),
    Locale('pt'),
    Locale('ru'),
    Locale('zh'),
  ];

  /// Application title
  ///
  /// In en, this message translates to:
  /// **'Nib'**
  String get appTitle;

  /// Status text while awaiting connection from host
  ///
  /// In en, this message translates to:
  /// **'Waiting for Nib host...'**
  String get waitingForHost;

  /// HUD status text when active
  ///
  /// In en, this message translates to:
  /// **'Nib Active'**
  String get nibActive;

  /// Button to open the touch guide
  ///
  /// In en, this message translates to:
  /// **'Touch Guide'**
  String get touchGuide;

  /// Button to close the touch guide
  ///
  /// In en, this message translates to:
  /// **'Hide Guide'**
  String get hideGuide;

  /// Title of the touch guide dialog
  ///
  /// In en, this message translates to:
  /// **'Touch & Stylus Controls'**
  String get touchControls;

  /// Title for active stylus/pencil
  ///
  /// In en, this message translates to:
  /// **'Stylus'**
  String get stylusTitle;

  /// Subtitle for active stylus/pencil
  ///
  /// In en, this message translates to:
  /// **'Precise pointer'**
  String get stylusSubtitle;

  /// Title for touch input
  ///
  /// In en, this message translates to:
  /// **'Touch'**
  String get touchTitle;

  /// Subtitle for touch input
  ///
  /// In en, this message translates to:
  /// **'Works as a GNOME touchscreen: tap, drag, long press'**
  String get touchSubtitle;

  /// No description provided for @wifiButton.
  ///
  /// In en, this message translates to:
  /// **'Wi-Fi'**
  String get wifiButton;

  /// No description provided for @wifiPanelTitle.
  ///
  /// In en, this message translates to:
  /// **'Connect over Wi-Fi'**
  String get wifiPanelTitle;

  /// No description provided for @wifiPairInstructions.
  ///
  /// In en, this message translates to:
  /// **'To pair a computer, press the button below, then open Nib on the computer and choose this device. A code will appear here to compare.'**
  String get wifiPairInstructions;

  /// No description provided for @wifiPairStart.
  ///
  /// In en, this message translates to:
  /// **'Pair a computer'**
  String get wifiPairStart;

  /// No description provided for @wifiPairCancel.
  ///
  /// In en, this message translates to:
  /// **'Cancel'**
  String get wifiPairCancel;

  /// No description provided for @wifiWaitingForComputer.
  ///
  /// In en, this message translates to:
  /// **'Waiting for the computer…'**
  String get wifiWaitingForComputer;

  /// No description provided for @wifiCodeTitle.
  ///
  /// In en, this message translates to:
  /// **'Does the computer show this code?'**
  String get wifiCodeTitle;

  /// No description provided for @wifiCodeMatch.
  ///
  /// In en, this message translates to:
  /// **'They match'**
  String get wifiCodeMatch;

  /// No description provided for @wifiCodeDiffer.
  ///
  /// In en, this message translates to:
  /// **'They\'re different'**
  String get wifiCodeDiffer;

  /// No description provided for @wifiPairedComputers.
  ///
  /// In en, this message translates to:
  /// **'Paired computers'**
  String get wifiPairedComputers;

  /// No description provided for @wifiNoComputers.
  ///
  /// In en, this message translates to:
  /// **'No computers paired yet'**
  String get wifiNoComputers;

  /// No description provided for @wifiForget.
  ///
  /// In en, this message translates to:
  /// **'Forget'**
  String get wifiForget;

  /// No description provided for @wifiForgetTitle.
  ///
  /// In en, this message translates to:
  /// **'Forget {name}?'**
  String wifiForgetTitle(String name);

  /// No description provided for @wifiForgetBody.
  ///
  /// In en, this message translates to:
  /// **'You will need to pair them again to use this computer.'**
  String get wifiForgetBody;

  /// A paired computer, named by the start of its fingerprint
  ///
  /// In en, this message translates to:
  /// **'Computer {id}'**
  String wifiComputerName(String id);

  /// No description provided for @wifiPaired.
  ///
  /// In en, this message translates to:
  /// **'Computer paired'**
  String get wifiPaired;

  /// No description provided for @wifiPairFailed.
  ///
  /// In en, this message translates to:
  /// **'Pairing was not completed'**
  String get wifiPairFailed;

  /// Shown on the waiting screen after pairing, naming the computer
  ///
  /// In en, this message translates to:
  /// **'Paired with {name}'**
  String wifiPairedWith(String name);

  /// No description provided for @wifiPairedNext.
  ///
  /// In en, this message translates to:
  /// **'Now start the stream from that computer.'**
  String get wifiPairedNext;

  /// No description provided for @wifiClose.
  ///
  /// In en, this message translates to:
  /// **'Close'**
  String get wifiClose;

  /// No description provided for @wifiThisDevice.
  ///
  /// In en, this message translates to:
  /// **'This device'**
  String get wifiThisDevice;

  /// No description provided for @wifiRename.
  ///
  /// In en, this message translates to:
  /// **'Rename'**
  String get wifiRename;

  /// No description provided for @wifiRenameTitle.
  ///
  /// In en, this message translates to:
  /// **'Name of this device'**
  String get wifiRenameTitle;

  /// No description provided for @wifiRenameHint.
  ///
  /// In en, this message translates to:
  /// **'This is the name the computer shows. Devices can share a name: the computer tells them apart by their id.'**
  String get wifiRenameHint;

  /// No description provided for @wifiRenameSave.
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get wifiRenameSave;

  /// Button that goes back to the suggested name of the device
  ///
  /// In en, this message translates to:
  /// **'Use {name}'**
  String wifiRenameSuggested(String name);

  /// No description provided for @wifiNameTooLong.
  ///
  /// In en, this message translates to:
  /// **'The name is too long'**
  String get wifiNameTooLong;

  /// Button shown when a newer version of the app has been released
  ///
  /// In en, this message translates to:
  /// **'Update available: {version}'**
  String updateAvailable(String version);

  /// Tooltip of the button that shows the keyboard to type on the computer
  ///
  /// In en, this message translates to:
  /// **'Keyboard'**
  String get keyboardTooltip;

  /// Tooltip of the button that shows or hides the row of extra keys (Ctrl, Alt, arrows) above the keyboard
  ///
  /// In en, this message translates to:
  /// **'Extra keys'**
  String get extraKeysTooltip;

  /// Tooltip and label of the tab on the edge that shows the controls
  ///
  /// In en, this message translates to:
  /// **'Show controls'**
  String get controlsTooltip;

  /// Shown on the device's screen for as long as its microphone is being sent to the computer
  ///
  /// In en, this message translates to:
  /// **'Microphone on'**
  String get micActiveLabel;

  /// Shown on the device's screen for as long as its camera is being sent to the computer
  ///
  /// In en, this message translates to:
  /// **'Camera on'**
  String get cameraActiveLabel;

  /// Tooltip of the button that turns the mouse gestures on or off
  ///
  /// In en, this message translates to:
  /// **'Mouse gestures'**
  String get mouseGesturesTooltip;

  /// Said when the mouse gestures are turned on
  ///
  /// In en, this message translates to:
  /// **'Mouse gestures on: hold and drag to select, hold and let go for a right click, two fingers to scroll'**
  String get mouseGesturesOn;

  /// Said when the mouse gestures are turned off
  ///
  /// In en, this message translates to:
  /// **'Mouse gestures off'**
  String get mouseGesturesOff;
}

class _AppLocalizationsDelegate
    extends LocalizationsDelegate<AppLocalizations> {
  const _AppLocalizationsDelegate();

  @override
  Future<AppLocalizations> load(Locale locale) {
    return SynchronousFuture<AppLocalizations>(lookupAppLocalizations(locale));
  }

  @override
  bool isSupported(Locale locale) => <String>[
    'ar',
    'ca',
    'de',
    'en',
    'es',
    'fr',
    'it',
    'ja',
    'ko',
    'pt',
    'ru',
    'zh',
  ].contains(locale.languageCode);

  @override
  bool shouldReload(_AppLocalizationsDelegate old) => false;
}

AppLocalizations lookupAppLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'ar':
      return AppLocalizationsAr();
    case 'ca':
      return AppLocalizationsCa();
    case 'de':
      return AppLocalizationsDe();
    case 'en':
      return AppLocalizationsEn();
    case 'es':
      return AppLocalizationsEs();
    case 'fr':
      return AppLocalizationsFr();
    case 'it':
      return AppLocalizationsIt();
    case 'ja':
      return AppLocalizationsJa();
    case 'ko':
      return AppLocalizationsKo();
    case 'pt':
      return AppLocalizationsPt();
    case 'ru':
      return AppLocalizationsRu();
    case 'zh':
      return AppLocalizationsZh();
  }

  throw FlutterError(
    'AppLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
