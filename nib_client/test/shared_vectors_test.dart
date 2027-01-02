import 'dart:io';
import 'dart:typed_data';
import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/network/input_packets.dart';

/// The input packets in `test-vectors/protocol.txt`, which the host, the Android client and
/// the iOS client check too, so that all of them keep reading and writing the same bytes.
void main() {
  final lines = File(
    '../test-vectors/protocol.txt',
  ).readAsLinesSync().where((l) => l.startsWith('input\t'));

  String hex(Uint8List bytes) =>
      bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

  const types = {
    'touch_down': 0x01,
    'touch_move': 0x02,
    'touch_up': 0x03,
    'stylus_down': 0x04,
    'stylus_move': 0x05,
    'stylus_up': 0x06,
  };
  const keys = {
    'key_typed': InputPackets.keyTyped,
    'key_down': InputPackets.keyDown,
    'key_up': InputPackets.keyUp,
  };

  final mouse = File(
    '../test-vectors/protocol.txt',
  ).readAsLinesSync().where((l) => l.startsWith('mouse\t'));

  for (final line in mouse) {
    final f = line.split('\t');
    // The moving of the pointer is only sent by a computer showing another one's screen.
    if (f[1] == 'move') continue;
    test('mouse vector ${f[1]} ${f[2]} ${f[3]}', () {
      final packet = f[1] == 'scroll'
          ? InputPackets.scroll(double.parse(f[3]), double.parse(f[4]))
          : InputPackets.mouseButtonPacket(
              int.parse(f[2]),
              down: f[1] == 'button_down',
            );
      expect(hex(packet), f[5]);
    });
  }

  test('the shared file has input vectors', () {
    expect(lines, isNotEmpty);
  });

  for (final line in lines) {
    final f = line.split('\t');
    final name = f[1];
    final slot = int.parse(f[2]);
    test('input vector $name ${f[3]}', () {
      final Uint8List packet;
      if (types.containsKey(name)) {
        packet = InputPackets.build(
          eventType: types[name]!,
          slotOrFlags: slot,
          param1: double.parse(f[3]),
          param2: double.parse(f[4]),
        );
      } else if (keys.containsKey(name)) {
        packet = InputPackets.key(int.parse(f[3]), eventType: keys[name]!);
      } else {
        packet = InputPackets.build(
          eventType: InputPackets.visibility,
          slotOrFlags: slot,
        );
      }
      expect(hex(packet), f[5]);
    });
  }
}
