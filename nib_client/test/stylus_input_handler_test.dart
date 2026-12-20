import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/input/stylus_input_handler.dart';
import 'package:nib_client/network/input_socket_client.dart';

class _RecordingSocket extends InputSocketClient {
  final List<String> sent = [];

  @override
  void sendTouchEvent(String action, double x, double y, int slot) =>
      sent.add('$action $slot');
}

void main() {
  const bounds = Rect.fromLTWH(0, 0, 100, 100);

  test('each finger keeps the lowest free slot until it lifts', () {
    final socket = _RecordingSocket();
    final handler = StylusInputHandler(socket);

    handler.handlePointerDown(const PointerDownEvent(pointer: 41), bounds);
    handler.handlePointerDown(const PointerDownEvent(pointer: 42), bounds);
    handler.handlePointerUp(const PointerUpEvent(pointer: 41), bounds);
    handler.handlePointerDown(const PointerDownEvent(pointer: 43), bounds);
    handler.handlePointerCancel(const PointerCancelEvent(pointer: 42), bounds);
    handler.handlePointerMove(const PointerMoveEvent(pointer: 43), bounds);

    expect(socket.sent, [
      'DOWN 0',
      'DOWN 1',
      'UP 0',
      'DOWN 0',
      'UP 1',
      'MOVE 0',
    ]);
  });
}
