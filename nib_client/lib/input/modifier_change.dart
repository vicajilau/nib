/// A modifier going down or up on the computer.
class ModifierChange {
  const ModifierChange(this.keysym, {required this.down});

  final int keysym;
  final bool down;

  @override
  bool operator ==(Object other) =>
      other is ModifierChange && other.keysym == keysym && other.down == down;

  @override
  int get hashCode => Object.hash(keysym, down);

  @override
  String toString() => 'ModifierChange(${down ? 'down' : 'up'} $keysym)';
}
