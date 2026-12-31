import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/input/mouse_gestures.dart';
import 'package:nib_client/input/stylus_input_handler.dart';
import 'package:nib_client/network/input_socket_client.dart';

void main() {
  late List<String> sent;
  late MouseGestures gestures;

  setUp(() {
    sent = [];
    gestures = MouseGestures(
      touch: (action, pointer, x, y) => sent.add('$action $pointer'),
      rightClick: (x, y) => sent.add('right $x $y'),
      scroll: (dx, dy) => sent.add('scroll $dx $dy'),
    );
  });

  testWidgets('a tap is sent whole when the finger lifts, not before', (
    tester,
  ) async {
    gestures.down(1, const Offset(10, 10), 0.1, 0.1);
    expect(sent, isEmpty);
    gestures.up(1, 0.1, 0.1);
    expect(sent, ['DOWN 1', 'UP 1']);
  });

  testWidgets('a finger that moves is a drag, sent from where it landed', (
    tester,
  ) async {
    gestures.down(1, const Offset(10, 10), 0.1, 0.1);
    gestures.move(1, const Offset(12, 10), 0.12, 0.1);
    expect(sent, isEmpty, reason: 'still within the slop');
    gestures.move(1, const Offset(60, 10), 0.6, 0.1);
    gestures.move(1, const Offset(80, 10), 0.8, 0.1);
    gestures.up(1, 0.8, 0.1);
    expect(sent, ['DOWN 1', 'MOVE 1', 'MOVE 1', 'UP 1']);
  });

  testWidgets(
    'a long press is a right click where the finger is, and then nothing',
    (tester) async {
      gestures.down(1, const Offset(10, 10), 0.2, 0.8);
      await tester.pump(const Duration(milliseconds: 600));
      gestures.move(1, const Offset(200, 10), 0.9, 0.75);
      gestures.up(1, 0.9, 0.75);
      expect(sent.length, 1);
      expect(sent.first, 'right 0.2 0.8');
    },
  );

  testWidgets('a finger lifted before the time is not a long press', (
    tester,
  ) async {
    gestures.down(1, const Offset(10, 10), 0.1, 0.1);
    await tester.pump(const Duration(milliseconds: 300));
    gestures.up(1, 0.1, 0.1);
    await tester.pump(const Duration(milliseconds: 600));
    expect(sent, ['DOWN 1', 'UP 1']);
  });

  testWidgets('two fingers moving together turn the wheel the other way', (
    tester,
  ) async {
    gestures.down(1, const Offset(100, 100), 0.1, 0.1);
    gestures.down(2, const Offset(140, 100), 0.2, 0.1);
    await tester.pump(const Duration(milliseconds: 600));
    gestures.move(1, const Offset(100, 80), 0.1, 0.08);
    gestures.move(2, const Offset(140, 80), 0.2, 0.08);
    gestures.up(1, 0.1, 0.08);
    gestures.up(2, 0.2, 0.08);
    expect(
      sent.every((s) => s.startsWith('scroll')),
      isTrue,
      reason: 'no touch, no right click',
    );
    final total = sent
        .map((s) => double.parse(s.split(' ')[2]))
        .reduce((a, b) => a + b);
    expect(total, 20);
  });

  testWidgets('a lifted finger ends the wheel, and the other does nothing', (
    tester,
  ) async {
    gestures.down(1, const Offset(100, 100), 0.1, 0.1);
    gestures.down(2, const Offset(140, 100), 0.2, 0.1);
    gestures.up(1, 0.1, 0.1);
    gestures.move(2, const Offset(140, 20), 0.2, 0.02);
    gestures.up(2, 0.2, 0.02);
    expect(sent, isEmpty);
    // A new finger after both are up starts afresh.
    gestures.down(3, const Offset(10, 10), 0.1, 0.1);
    gestures.up(3, 0.1, 0.1);
    expect(sent, ['DOWN 3', 'UP 3']);
  });

  testWidgets(
    'a second finger after a drag has begun is touch, so a pinch works',
    (tester) async {
      gestures.down(1, const Offset(10, 10), 0.1, 0.1);
      gestures.move(1, const Offset(80, 10), 0.8, 0.1);
      gestures.down(2, const Offset(50, 50), 0.5, 0.5);
      gestures.move(2, const Offset(60, 50), 0.6, 0.5);
      expect(sent, ['DOWN 1', 'MOVE 1', 'DOWN 2', 'MOVE 2']);
    },
  );

  group('on the handler', () {
    testWidgets('off, a finger is touch the moment it lands', (tester) async {
      final socket = _Recording();
      final handler = StylusInputHandler(socket);
      handler.handlePointerDown(
        const PointerDownEvent(pointer: 1),
        const Rect.fromLTWH(0, 0, 100, 100),
      );
      expect(socket.sent, ['touch DOWN 0']);
    });

    testWidgets(
      'on, a long press moves the pointer there and clicks the right button',
      (tester) async {
        final socket = _Recording();
        final handler = StylusInputHandler(socket)..mouseGestures = true;
        handler.handlePointerDown(
          const PointerDownEvent(
            pointer: 1,
            position: Offset(25, 50),
            kind: PointerDeviceKind.touch,
          ),
          const Rect.fromLTWH(0, 0, 100, 100),
        );
        expect(socket.sent, isEmpty);
        await tester.pump(const Duration(milliseconds: 600));
        expect(socket.sent, ['hover 0.25 0.5', 'button 3 down', 'button 3 up']);
      },
    );

    testWidgets('turning them off lets go of what was held', (tester) async {
      final socket = _Recording();
      final handler = StylusInputHandler(socket)..mouseGestures = true;
      handler.handlePointerDown(
        const PointerDownEvent(pointer: 1),
        const Rect.fromLTWH(0, 0, 100, 100),
      );
      handler.mouseGestures = false;
      await tester.pump(const Duration(milliseconds: 600));
      expect(socket.sent, isEmpty);
    });
  });
}

class _Recording extends InputSocketClient {
  final List<String> sent = [];

  @override
  void sendTouchEvent(String action, double x, double y, int slot) =>
      sent.add('touch $action $slot');

  @override
  void sendStylusEvent(
    String action,
    double x,
    double y,
    double pressure, {
    double tiltX = 0,
    double tiltY = 0,
  }) => sent.add('${action == 'MOVE' ? 'hover' : action} $x $y');

  @override
  void sendMouseButton(int button, {required bool down}) =>
      sent.add('button $button ${down ? 'down' : 'up'}');

  @override
  void sendScroll(double dx, double dy) => sent.add('scroll $dx $dy');
}
