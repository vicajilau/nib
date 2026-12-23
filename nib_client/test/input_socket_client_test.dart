import 'dart:io';
import 'dart:typed_data';
import 'package:flutter_test/flutter_test.dart';
import 'package:nib_client/network/input_socket_client.dart';

/// Verifies that `InputSocketClient.buildBinaryPacket` encodes each event type into the
/// 20-byte little-endian binary layout expected by the host's `parse_binary_packet`.
void main() {
  group('InputSocketClient Binary Serialization Tests', () {
    test('buildBinaryPacket encodes TouchDown correctly', () {
      final pkt = InputSocketClient.buildBinaryPacket(
        eventType: 0x01, // TOUCH_DOWN
        slotOrFlags: 2,
        param1: 0.5,
        param2: 0.75,
      );

      expect(pkt.length, 20);
      expect(pkt[0], 0x53); // 'S'
      expect(pkt[1], 0x01);

      final bd = ByteData.sublistView(pkt);
      expect(bd.getUint16(2, Endian.little), 2);
      expect(bd.getFloat32(4, Endian.little), closeTo(0.5, 0.0001));
      expect(bd.getFloat32(8, Endian.little), closeTo(0.75, 0.0001));
    });

    test('buildBinaryPacket encodes StylusDown with pressure and tilt', () {
      final pkt = InputSocketClient.buildBinaryPacket(
        eventType: 0x04, // STYLUS_DOWN
        param1: 0.25,
        param2: 0.60,
        param3: 0.85,
        param4: 15.0,
      );

      expect(pkt.length, 20);
      expect(pkt[0], 0x53); // 'S'
      expect(pkt[1], 0x04);

      final bd = ByteData.sublistView(pkt);
      expect(bd.getFloat32(4, Endian.little), closeTo(0.25, 0.0001));
      expect(bd.getFloat32(8, Endian.little), closeTo(0.60, 0.0001));
      expect(bd.getFloat32(12, Endian.little), closeTo(0.85, 0.0001));
      expect(bd.getFloat32(16, Endian.little), closeTo(15.0, 0.0001));
    });
  });

  group('InputSocketClient connection lifecycle', () {
    late ServerSocket server;
    late InputSocketClient client;

    setUp(() async {
      server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
      client = InputSocketClient();
    });

    tearDown(() async {
      client.disconnect();
      await server.close();
    });

    /// Polls [condition] until it holds or [timeout] elapses, so a test never hangs on a
    /// state change that fails to arrive.
    Future<void> waitUntil(
      bool Function() condition, {
      Duration timeout = const Duration(seconds: 5),
    }) async {
      final deadline = DateTime.now().add(timeout);
      while (!condition() && DateTime.now().isBefore(deadline)) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
    }

    /// Splits what arrived into packets: TCP may deliver several in one piece.
    List<Uint8List> packetsIn(List<int> received) => [
      for (var i = 0; i + 20 <= received.length; i += 20)
        Uint8List.fromList(received.sublist(i, i + 20)),
    ];

    test('connects and delivers a packet to the host', () async {
      final received = <int>[];
      server.listen((socket) {
        socket.listen(received.addAll);
      });

      await client.connect(host: server.address.address, port: server.port);
      expect(client.isConnected, isTrue);

      client.sendTouchEvent('DOWN', 0.5, 0.5, 0);
      // The first packet says whether the screen is in view; the touch follows it.
      await waitUntil(() => received.length >= 40);
      final touch = packetsIn(
        received,
      ).firstWhere((p) => p[1] != InputSocketClient.visibility);

      expect(touch.length, 20);
      expect(touch[0], 0x53);
      expect(touch[1], 0x01);
    });

    test('tells the host when the screen goes out of view and back', () async {
      final received = <int>[];
      server.listen((socket) {
        socket.listen(received.addAll);
      });
      await client.connect(host: server.address.address, port: server.port);
      await waitUntil(() => received.length >= 20);
      received.clear(); // what it said on connecting

      client.sendVisibility(false);
      client.sendVisibility(true);
      await waitUntil(() => received.length >= 40);

      final packets = packetsIn(received);
      expect(packets, hasLength(2));
      expect(packets[0][1], InputSocketClient.visibility);
      expect(ByteData.sublistView(packets[0]).getUint16(2, Endian.little), 0);
      expect(packets[1][1], InputSocketClient.visibility);
      expect(ByteData.sublistView(packets[1]).getUint16(2, Endian.little), 1);
    });

    test('says the screen is out of view again after reconnecting', () async {
      final connections = <Socket>[];
      final received = <int>[];
      server.listen((socket) {
        connections.add(socket);
        socket.listen(received.addAll);
      });
      client.sendVisibility(false); // not connected yet
      await client.connect(host: server.address.address, port: server.port);
      await waitUntil(() => received.length >= 20);
      expect(packetsIn(received).first[1], InputSocketClient.visibility);
      received.clear();

      // The host drops the connection; the client reconnects and says it again.
      connections.first.destroy();
      await waitUntil(() => received.length >= 20);
      final packets = packetsIn(received);
      expect(packets, isNotEmpty);
      expect(packets.first[1], InputSocketClient.visibility);
      expect(
        ByteData.sublistView(packets.first).getUint16(2, Endian.little),
        0,
      );
    });

    test('says the screen is in view when it connects, if it is', () async {
      final received = <int>[];
      server.listen((socket) {
        socket.listen(received.addAll);
      });
      await client.connect(host: server.address.address, port: server.port);
      await waitUntil(() => received.length >= 20);
      final packets = packetsIn(received);
      expect(packets.first[1], InputSocketClient.visibility);
      expect(
        ByteData.sublistView(packets.first).getUint16(2, Endian.little),
        1,
      );
    });

    test('notices when the host closes the connection', () async {
      Socket? accepted;
      server.listen((socket) => accepted = socket);

      await client.connect(host: server.address.address, port: server.port);
      expect(client.isConnected, isTrue);

      await waitUntil(() => accepted != null);
      await accepted!.close();

      // Before the socket had a subscription, no drop was ever observed here and isConnected
      // stayed true for the rest of the session.
      await waitUntil(() => !client.isConnected);
      expect(client.isConnected, isFalse);
    });

    test('reconnects on its own after the host drops it', () async {
      final connections = <Socket>[];
      server.listen(connections.add);

      await client.connect(host: server.address.address, port: server.port);
      await waitUntil(() => connections.isNotEmpty);
      await connections.first.close();

      await waitUntil(() => client.isConnected == false);
      await waitUntil(
        () => client.isConnected,
        timeout: const Duration(seconds: 10),
      );

      expect(client.isConnected, isTrue);
      expect(connections.length, greaterThanOrEqualTo(2));
    });

    test('does not reconnect after an explicit disconnect', () async {
      final connections = <Socket>[];
      server.listen(connections.add);

      await client.connect(host: server.address.address, port: server.port);
      await waitUntil(() => connections.isNotEmpty);

      client.disconnect();
      expect(client.isConnected, isFalse);

      // Sending after a deliberate teardown must stay a no-op rather than resurrecting the
      // connection behind the caller's back.
      client.sendTouchEvent('DOWN', 0.5, 0.5, 0);
      await Future<void>.delayed(const Duration(milliseconds: 600));

      expect(client.isConnected, isFalse);
      expect(connections.length, 1);
    });

    test('gives up gracefully when nothing is listening', () async {
      final closedPort = server.port;
      await server.close();

      await client.connect(
        host: InternetAddress.loopbackIPv4.address,
        port: closedPort,
      );

      expect(client.isConnected, isFalse);
      // Must not throw: a failed connect only queues a retry.
      client.sendTouchEvent('DOWN', 0.5, 0.5, 0);

      server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    });
  });
}
