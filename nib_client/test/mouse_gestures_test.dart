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
      click: (x, y) => sent.add('click $x $y'),
      rightClick: (x, y) => sent.add('right $x $y'),
      dragStart: (x, y) => sent.add('drag-start $x $y'),
      dragMove: (x, y) => sent.add('drag-move $x $y'),
      dragEnd: (x, y) => sent.add('drag-end $x $y'),
      scroll: (dx, dy) => sent.add('scroll $dx $dy'),
    );
  });

  const wait = Duration(milliseconds: 600);

  group('a finger', () {
    testWidgets('tapped is a click, sent when it lifts and not before', (
      tester,
    ) async {
      gestures.down(1, const Offset(10, 10), 0.1, 0.1);
      expect(sent, isEmpty);
      gestures.up(1, 0.1, 0.1);
      expect(sent, ['click 0.1 0.1']);
    });

    testWidgets('tapped twice quickly is two clicks, a double click', (
      tester,
    ) async {
      gestures.down(1, const Offset(10, 10), 0.1, 0.1);
      gestures.up(1, 0.1, 0.1);
      await tester.pump(const Duration(milliseconds: 120));
      gestures.down(2, const Offset(11, 10), 0.1, 0.1);
      gestures.up(2, 0.1, 0.1);
      expect(sent, ['click 0.1 0.1', 'click 0.1 0.1']);
    });

    testWidgets('that moves is a touch drag, sent from where it landed', (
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

    testWidgets('that moves before the time stays a touch drag', (
      tester,
    ) async {
      gestures.down(1, const Offset(10, 10), 0.1, 0.1);
      gestures.move(1, const Offset(100, 10), 0.5, 0.1);
      await tester.pump(wait);
      gestures.up(1, 0.5, 0.1);
      expect(sent, ['DOWN 1', 'MOVE 1', 'UP 1']);
    });

    testWidgets('lifted before the time is not a long press', (tester) async {
      gestures.down(1, const Offset(10, 10), 0.1, 0.1);
      await tester.pump(const Duration(milliseconds: 300));
      gestures.up(1, 0.1, 0.1);
      await tester.pump(wait);
      expect(sent, ['click 0.1 0.1']);
    });

    testWidgets('held and let go is a right click, made when it is let go', (
      tester,
    ) async {
      gestures.down(1, const Offset(10, 10), 0.2, 0.8);
      await tester.pump(wait);
      expect(sent, isEmpty, reason: 'it is not known yet if it is dragged');
      gestures.up(1, 0.2, 0.8);
      expect(sent, ['right 0.2 0.8']);
    });

    testWidgets('held and dragged selects, from where it landed', (
      tester,
    ) async {
      gestures.down(1, const Offset(10, 10), 0.2, 0.8);
      await tester.pump(wait);
      gestures.move(1, const Offset(15, 10), 0.25, 0.8);
      expect(sent, isEmpty, reason: 'still within the slop');
      gestures.move(1, const Offset(100, 10), 0.5, 0.8);
      gestures.move(1, const Offset(150, 10), 0.7, 0.8);
      gestures.up(1, 0.7, 0.8);
      expect(sent, [
        'drag-start 0.2 0.8',
        'drag-move 0.5 0.8',
        'drag-move 0.7 0.8',
        'drag-end 0.7 0.8',
      ]);
      // Nothing is left over for the next finger.
      sent.clear();
      gestures.down(2, const Offset(10, 10), 0.1, 0.1);
      gestures.up(2, 0.1, 0.1);
      expect(sent, ['click 0.1 0.1']);
    });

    testWidgets('turning the gestures off during a selection lets go', (
      tester,
    ) async {
      gestures.down(1, const Offset(10, 10), 0.2, 0.8);
      await tester.pump(wait);
      gestures.move(1, const Offset(100, 10), 0.5, 0.8);
      gestures.cancel();
      expect(sent.last, 'drag-end 0.5 0.8');
    });

    testWidgets(
      'after a drag has begun, a second one is touch: a pinch works',
      (tester) async {
        gestures.down(1, const Offset(10, 10), 0.1, 0.1);
        gestures.move(1, const Offset(80, 10), 0.8, 0.1);
        gestures.down(2, const Offset(50, 50), 0.5, 0.5);
        gestures.move(2, const Offset(60, 50), 0.6, 0.5);
        expect(sent, ['DOWN 1', 'MOVE 1', 'DOWN 2', 'MOVE 2']);
      },
    );
  });

  group('two fingers', () {
    testWidgets('moving together turn the wheel the other way', (tester) async {
      gestures.down(1, const Offset(100, 100), 0.1, 0.1);
      gestures.down(2, const Offset(140, 100), 0.2, 0.1);
      await tester.pump(wait);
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

    testWidgets('end the wheel when one lifts, and the other does nothing', (
      tester,
    ) async {
      gestures.down(1, const Offset(100, 100), 0.1, 0.1);
      gestures.down(2, const Offset(140, 100), 0.2, 0.1);
      gestures.up(1, 0.1, 0.1);
      gestures.move(2, const Offset(140, 20), 0.2, 0.02);
      gestures.up(2, 0.2, 0.02);
      expect(sent, isEmpty);
      gestures.down(3, const Offset(10, 10), 0.1, 0.1);
      gestures.up(3, 0.1, 0.1);
      expect(sent, ['click 0.1 0.1']);
    });
  });

  group('on the handler', () {
    const bounds = Rect.fromLTWH(0, 0, 100, 100);

    testWidgets('off, a finger is touch the moment it lands', (tester) async {
      final socket = _Recording();
      final handler = StylusInputHandler(socket);
      handler.handlePointerDown(const PointerDownEvent(pointer: 1), bounds);
      expect(socket.sent, ['touch DOWN 0']);
    });

    testWidgets('on, a tap is a left click there', (tester) async {
      final socket = _Recording();
      final handler = StylusInputHandler(socket)..mouseGestures = true;
      handler.handlePointerDown(
        const PointerDownEvent(pointer: 1, position: Offset(40, 60)),
        bounds,
      );
      handler.handlePointerUp(
        const PointerUpEvent(pointer: 1, position: Offset(40, 60)),
        bounds,
      );
      expect(socket.sent, ['hover 0.4 0.6', 'button 1 down', 'button 1 up']);
    });

    testWidgets('on, a long press let go clicks the right button there', (
      tester,
    ) async {
      final socket = _Recording();
      final handler = StylusInputHandler(socket)..mouseGestures = true;
      handler.handlePointerDown(
        const PointerDownEvent(pointer: 1, position: Offset(25, 50)),
        bounds,
      );
      await tester.pump(wait);
      expect(socket.sent, isEmpty);
      handler.handlePointerUp(
        const PointerUpEvent(pointer: 1, position: Offset(25, 50)),
        bounds,
      );
      expect(socket.sent, ['hover 0.25 0.5', 'button 3 down', 'button 3 up']);
    });

    testWidgets('on, a long press dragged is the pen held down and moved', (
      tester,
    ) async {
      final socket = _Recording();
      final handler = StylusInputHandler(socket)..mouseGestures = true;
      handler.handlePointerDown(
        const PointerDownEvent(pointer: 1, position: Offset(10, 10)),
        bounds,
      );
      await tester.pump(wait);
      handler.handlePointerMove(
        const PointerMoveEvent(pointer: 1, position: Offset(60, 10)),
        bounds,
      );
      handler.handlePointerUp(
        const PointerUpEvent(pointer: 1, position: Offset(60, 10)),
        bounds,
      );
      expect(socket.sent, ['DOWN 0.1 0.1', 'hover 0.6 0.1', 'UP 0.6 0.1']);
    });

    testWidgets('turning them off lets go of what was held', (tester) async {
      final socket = _Recording();
      final handler = StylusInputHandler(socket)..mouseGestures = true;
      handler.handlePointerDown(const PointerDownEvent(pointer: 1), bounds);
      handler.mouseGestures = false;
      await tester.pump(wait);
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
