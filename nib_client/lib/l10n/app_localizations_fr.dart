// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for French (`fr`).
class AppLocalizationsFr extends AppLocalizations {
  AppLocalizationsFr([String locale = 'fr']) : super(locale);

  @override
  String get appTitle => 'Nib';

  @override
  String get waitingForHost => 'En attente de l\'hôte Nib...';

  @override
  String get nibActive => 'Nib actif';

  @override
  String get touchGuide => 'Guide tactile';

  @override
  String get hideGuide => 'Masquer le guide';

  @override
  String get touchControls => 'Commandes tactiles et stylet';

  @override
  String get stylusTitle => 'Stylet';

  @override
  String get stylusSubtitle => 'Pointeur précis';

  @override
  String get touchTitle => 'Toucher';

  @override
  String get touchSubtitle =>
      'Fonctionne comme un écran tactile GNOME : toucher, glisser, appui long';

  @override
  String get wifiButton => 'Wi-Fi';

  @override
  String get wifiPanelTitle => 'Se connecter en Wi-Fi';

  @override
  String get wifiPairInstructions =>
      'Pour associer un ordinateur, appuyez sur le bouton ci-dessous, puis ouvrez Nib sur l\'ordinateur et choisissez cet appareil. Un code s\'affichera ici pour comparaison.';

  @override
  String get wifiPairStart => 'Associer un ordinateur';

  @override
  String get wifiPairCancel => 'Annuler';

  @override
  String get wifiWaitingForComputer => 'En attente de l\'ordinateur…';

  @override
  String get wifiCodeTitle => 'L\'ordinateur affiche-t-il ce code ?';

  @override
  String get wifiCodeMatch => 'Ils correspondent';

  @override
  String get wifiCodeDiffer => 'Ils sont différents';

  @override
  String get wifiPairedComputers => 'Ordinateurs associés';

  @override
  String get wifiNoComputers => 'Aucun ordinateur associé pour l\'instant';

  @override
  String get wifiForget => 'Oublier';

  @override
  String wifiForgetTitle(String name) {
    return 'Oublier $name ?';
  }

  @override
  String get wifiForgetBody =>
      'Vous devrez les associer à nouveau pour utiliser cet ordinateur.';

  @override
  String wifiComputerName(String id) {
    return 'Ordinateur $id';
  }

  @override
  String get wifiPaired => 'Ordinateur associé';

  @override
  String get wifiPairFailed => 'L\'association n\'a pas abouti';

  @override
  String wifiPairedWith(String name) {
    return 'Associé à $name';
  }

  @override
  String get wifiPairedNext =>
      'Lancez maintenant la diffusion depuis cet ordinateur.';

  @override
  String get wifiClose => 'Fermer';

  @override
  String get wifiThisDevice => 'Cet appareil';

  @override
  String get wifiRename => 'Renommer';

  @override
  String get wifiRenameTitle => 'Nom de cet appareil';

  @override
  String get wifiRenameHint =>
      'C\'est le nom affiché par l\'ordinateur. Plusieurs appareils peuvent porter le même nom : l\'ordinateur les distingue par leur identifiant.';

  @override
  String get wifiRenameSave => 'Enregistrer';

  @override
  String wifiRenameSuggested(String name) {
    return 'Utiliser $name';
  }

  @override
  String get wifiNameTooLong => 'Le nom est trop long';

  @override
  String updateAvailable(String version) {
    return 'Mise à jour disponible : $version';
  }

  @override
  String get keyboardTooltip => 'Clavier';

  @override
  String get extraKeysTooltip => 'Touches supplémentaires';

  @override
  String get controlsTooltip => 'Afficher les commandes';

  @override
  String get micActiveLabel => 'Micro activé';

  @override
  String get cameraActiveLabel => 'Caméra activée';

  @override
  String get mouseGesturesTooltip => 'Gestes de souris';

  @override
  String get mouseGesturesOn =>
      'Gestes de souris activés : maintenez et glissez pour sélectionner, maintenez et relâchez pour le clic droit, deux doigts pour faire défiler';

  @override
  String get mouseGesturesOff => 'Gestes de souris désactivés';
}
