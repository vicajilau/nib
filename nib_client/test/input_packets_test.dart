import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/network/input_packets.dart';

void main() {
  test('a touch or a stylus action is the event type the protocol names', () {
    expect(InputPackets.touchType('DOWN'), 0x01);
    expect(InputPackets.touchType('MOVE'), 0x02);
    expect(InputPackets.touchType('UP'), 0x03);
    expect(InputPackets.stylusType('DOWN'), 0x04);
    expect(InputPackets.stylusType('MOVE'), 0x05);
    expect(InputPackets.stylusType('UP'), 0x06);
  });

  test('an action nobody knows is no event at all', () {
    expect(InputPackets.touchType('CANCEL'), isNull);
    expect(InputPackets.stylusType('down'), isNull);
  });
}
