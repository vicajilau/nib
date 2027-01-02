import 'dart:typed_data';

/// The 20-byte packets the computer reads from its input channel, as `docs/protocol.md` describes
/// them. Nothing here touches a socket, so it is tested on its own.
class InputPackets {
  InputPackets._();

  /// Event types of a finger touching, moving and leaving.
  static const int touchDown = 0x01;
  static const int touchMove = 0x02;
  static const int touchUp = 0x03;

  /// Event types of the stylus touching, moving and leaving.
  static const int stylusDown = 0x04;
  static const int stylusMove = 0x05;
  static const int stylusUp = 0x06;

  /// A mouse button and the wheel. The computer reads them from any device.
  static const int mouseButton = 0x08;
  static const int mouseScroll = 0x09;

  /// Event types of a key being typed (pressed and released again), pressed, and released.
  static const int keyTyped = 0x10;
  static const int keyDown = 0x11;
  static const int keyUp = 0x12;

  /// Event type of the packet that says whether the screen is in view.
  static const int visibility = 0x20;

  /// The event type of a touch `action` ('DOWN', 'MOVE' or 'UP'); nothing for any other.
  static int? touchType(String action) => switch (action) {
    'DOWN' => touchDown,
    'MOVE' => touchMove,
    'UP' => touchUp,
    _ => null,
  };

  /// The event type of a stylus `action` ('DOWN', 'MOVE' or 'UP'); nothing for any other.
  static int? stylusType(String action) => switch (action) {
    'DOWN' => stylusDown,
    'MOVE' => stylusMove,
    'UP' => stylusUp,
    _ => null,
  };

  /// Serializes an input event into a 20-byte binary packet payload.
  ///
  /// ### Packet Binary Layout (20 Bytes Little-Endian)
  /// - `[0]`: Magic Byte (`0x53` = 'S')
  /// - `[1]`: Event Type Identifier Code (`eventType`)
  /// - `[2..4]`: Finger Slot ID or Flags (`slotOrFlags` uint16)
  /// - `[4..8]`: Parameter 1 (`param1` float32)
  /// - `[8..12]`: Parameter 2 (`param2` float32)
  /// - `[12..16]`: Parameter 3 (`param3` float32)
  /// - `[16..20]`: Parameter 4 (`param4` float32)
  static Uint8List build({
    required int eventType,
    int slotOrFlags = 0,
    double param1 = 0.0,
    double param2 = 0.0,
    double param3 = 0.0,
    double param4 = 0.0,
  }) {
    final buffer = Uint8List(20);
    final byteData = ByteData.sublistView(buffer);
    byteData.setUint8(0, 0x53); // Magic Byte 'S'
    byteData.setUint8(1, eventType);
    byteData.setUint16(2, slotOrFlags, Endian.little);
    byteData.setFloat32(4, param1, Endian.little);
    byteData.setFloat32(8, param2, Endian.little);
    byteData.setFloat32(12, param3, Endian.little);
    byteData.setFloat32(16, param4, Endian.little);
    return buffer;
  }

  /// Serializes a key: the [keysym] of a character or key, and what happened to it. Unlike the
  /// other packets it holds a whole number, since a float cannot hold a Unicode keysym exactly.
  static Uint8List key(int keysym, {int eventType = keyTyped}) {
    final buffer = Uint8List(20);
    final byteData = ByteData.sublistView(buffer);
    byteData.setUint8(0, 0x53); // Magic Byte 'S'
    byteData.setUint8(1, eventType);
    byteData.setUint32(4, keysym, Endian.little);
    return buffer;
  }

  /// Serializes a mouse button: 1 is the left one, 2 the middle one and 3 the right one. Like a
  /// key it holds a whole number, the byte that says whether it is down.
  static Uint8List mouseButtonPacket(int button, {required bool down}) {
    final buffer = Uint8List(20);
    final byteData = ByteData.sublistView(buffer);
    byteData.setUint8(0, 0x53); // Magic Byte 'S'
    byteData.setUint8(1, mouseButton);
    byteData.setUint16(2, button, Endian.little);
    byteData.setUint8(4, down ? 1 : 0);
    return buffer;
  }

  /// Serializes a turn of the wheel, in pixels: positive [dy] scrolls down.
  static Uint8List scroll(double dx, double dy) =>
      build(eventType: mouseScroll, param1: dx, param2: dy);
}
