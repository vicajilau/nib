/// A computer that is trusted for streaming.
class PairedComputer {
  const PairedComputer(this.fingerprint, this.name);

  /// SHA-256 of its certificate, in hex.
  final String fingerprint;

  /// The name it gave when pairing; computers paired by older versions have none.
  final String? name;

  @override
  bool operator ==(Object other) =>
      other is PairedComputer &&
      other.fingerprint == fingerprint &&
      other.name == name;

  @override
  int get hashCode => Object.hash(fingerprint, name);
}
