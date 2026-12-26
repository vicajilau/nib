import '../../l10n/app_localizations.dart';
import '../../network/paired_computer.dart';

/// What a computer is called on screen.
abstract final class ComputerLabel {
  /// Its name, or the start of its fingerprint if it has none.
  static String of(AppLocalizations l10n, PairedComputer computer) =>
      computer.name ??
      l10n.wifiComputerName(computer.fingerprint.substring(0, 8));
}
