/// Where the keys typed on the device go: the computer's end of the link.
abstract interface class KeySink {
  void sendKey(int keysym);
  void sendKeyDown(int keysym);
  void sendKeyUp(int keysym);
}
