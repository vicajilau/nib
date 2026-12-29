# Protocol

What the computer and the device say to each other. The host side is in `src/daemon/`; the
device side is in `nib_client/android/` and `nib_client/ios/Runner/Nib/`, and both must agree
with what is written here. Integers are little-endian unless a line says big-endian.

## Layers

```
USB accessory pipe  |  TLS 1.3 over Wi-Fi  |  TLS 1.3 through usbmuxd
                     └─────────────┬─────────────┘
                              frames (below)
                                   │
        channels ── one per connection the device accepts on a loopback port
                                   │
        each starts with the 16-byte token, then speaks its own protocol
```

## Wi-Fi and cable (iOS) connection

The computer connects to the device. A device advertises `_nib._tcp` over mDNS with the
properties `id` (the first 16 hex digits of its certificate fingerprint) and `name`, and the
port of its server. This tells the computer where to connect and is never trusted: trust is the
fingerprint seen in the handshake.

An iPhone or iPad on a cable is reached through `usbmuxd` on port 6100 of the device, with the
same TLS and the same bytes on top.

**TLS.** TLS 1.3 only, both sides present a self-signed certificate, and each accepts the other
only if its fingerprint is already trusted, or while it is deliberately pairing. Names and dates
are not looked at.

**Purpose byte.** Once TLS is up, the computer sends one byte and the device answers with one.

| Computer sends | Meaning | Accepted when |
| --- | --- | --- |
| 1 stream | go on to the frames below | the computer is paired |
| 2 pair | go on to pairing | the user has opened the device's pairing window |
| 3 forget | the device forgets this computer | it knew it |
| 4 probe | nothing happens, the answer says whether the device still trusts the computer | always |

The answer is 1 (accepted), 0 (refused: not paired, or not waiting to be) or 2 (busy, which must
never be mistaken for a refusal).

**Pairing.** Messages are `[type u8][length u8][payload]`, over the TLS stream.

1. device to computer `0x10` COMMIT: SHA-256("nib-pair-commit" ‖ nonce_device)
2. computer to device `0x11` NONCE: 16 bytes
3. device to computer `0x12` REVEAL: 16 bytes, checked against the commitment
4. both compute `code = SHA-256("nib-pair-code" ‖ fingerprint_computer ‖ fingerprint_device ‖ nonce_computer ‖ nonce_device)`,
   first four bytes big-endian, modulo 1,000,000, as six digits, and show it
5. each to the other `0x13` CONFIRM: 1 if the user said the codes match, else 0
6. device to computer `0x14` NAME, then 7. computer to device `0x14` NAME: at most 64 bytes
   of UTF-8, sent only after both confirmed

Pairing succeeds only when both confirm.

## Frames

A single stream of frames carries every channel. Header: 9 bytes.

```
[kind u8][channel u32][length u32][payload ...]
```

| Kind | Name | Direction | Channel | Payload |
| --- | --- | --- | --- | --- |
| 1 | Hello | device to computer, once | 0 | `key=value` lines |
| 2 | Open | device to computer | the new channel | the device's port, u16 |
| 3 | Data | both ways | the channel | bytes |
| 4 | Close | both ways | the channel | none |

- A payload is at most 1 MiB. A frame that breaks that, or a kind not listed, ends the link.
- At most 12 channels are open at once; the computer answers an Open past that with a Close.
- A channel's port must be one the computer serves, or the Open is answered with a Close.
- Data goes in pieces of at most 16 KiB (header included), so that one channel can't hold up the others.

**Hello** lines: `width` and `height` (the device's screen in pixels, required), `name`,
`tablet` (`1` for a tablet), `id` (16 hex digits, the same as the one announced on the
network, used only to see that a cable entry and a Wi-Fi entry are one device) and, for a device
that can be a camera, `camera.front` and `camera.back`: what each of its cameras can film, as
modes `WIDTHxHEIGHT@FPS` separated by commas, the biggest first (at most 32 are read). A device
that says neither cannot be a camera. Lines it does not know are ignored by both sides.

## Channels

When the device accepts a connection on one of its ports it sends an Open, and the computer
connects to its own server for it and **sends the 16-byte token first**. A server drops a
connection whose first 16 bytes are not the stream's token, or that doesn't send them within two
seconds.

| Device port | Name | Direction | Content |
| --- | --- | --- | --- |
| 6000 | video | computer to device | H.264 |
| 6001 | input | device to computer | 20-byte packets |
| 6002 | sound | computer to device | raw audio |
| 6003 | microphone | device to computer | raw audio |
| 6004 | clipboard | both ways | messages |
| 6005 | camera | both ways | messages |

A computer or device that doesn't know a channel refuses it, so versions with and without a
channel still work together.

### Video (6000)

`[length u32, big-endian][one H.264 access unit]`, repeated. The video is H.264 baseline profile
in Annex B (byte-stream) format, one access unit per message, with the parameter sets repeated
at every key frame. A length of zero or over 10 MiB is invalid. The computer sends nothing
while the device's screen is out of view, so a quiet link is not a lost one.

### Input (6001)

Packets of 20 bytes, little-endian:

| Bytes | Content |
| --- | --- |
| 0 | `0x53` ('S') |
| 1 | event type |
| 2..4 | finger slot (`u16`), or for a visibility event, 1 if the screen is in view |
| 4..8 | `f32` x, normalised to 0..1; for a key, the X11 keysym as `u32` |
| 8..12 | `f32` y, normalised to 0..1 |
| 12..20 | stylus pressure and tilt (not used by the computer yet) |

Event types: `0x01` touch down, `0x02` touch move, `0x03` touch up, `0x04` stylus down,
`0x05` stylus move (in contact or hovering), `0x06` stylus up, `0x10` key typed, `0x11` key
down, `0x12` key up, `0x20` visibility. A key that is not a character or one of the listed
keys is dropped by the computer.

A computer that shows another one's screen (see [linux-client.md](linux-client.md)) also drives its
pointer as a mouse does, with three more event types:

| Type | Meaning | Fields |
|---|---|---|
| `0x07` | the pointer moved | `f32` dx at 4..8 and `f32` dy at 8..12, in pixels of the sender's screen |
| `0x08` | a mouse button | the button at 2..4 (`1` left, `2` middle, `3` right), the byte at 4 is `1` for down and `0` for up |
| `0x09` | scrolled | `f32` dx and `f32` dy as for `0x07` |

The amounts are bounded (5000 in either direction) and a packet with one that is not a number is
dropped, as is a button that is not one of the three. The phone and tablet apps do not send these.
Their vectors are the `mouse` lines of `test-vectors/protocol.txt`.

### Sound (6002) and microphone (6003)

Raw 16-bit signed samples at 48 kHz: stereo from the computer to the device (sound), mono from
the device to the computer (microphone).

For the microphone the computer first sends one byte, `1`, when it is listening. The device
only records after seeing it, and a connection made while the microphone is off is closed at
once.

### Camera (6005)

The device polls this port like the microphone's: the computer accepts only while the camera is
on and closes the connection at once otherwise, and the device films only while the connection
stays open. Both sides write messages of one shape, a kind byte, the length of the payload
(`u32`, little-endian) and the payload; what a kind means depends on the direction, and a kind
that a side does not know is skipped. A payload over 1 MiB, or one that is wrong for its kind,
ends the connection.

| Kind | Computer to device | Device to computer |
| --- | --- | --- |
| 1 | Config, once, first: `key=value` lines `facing` (`front` or `back`), `width`, `height`, `fps`, `kbps` | Started, once, first: the mode the camera really delivers, as `WIDTHxHEIGHT@FPS` |
| 2 | Bitrate: the most to code at from now on, `u32` kbit/s | Frame: `micros` (`u64`, when it was taken, on the device's clock), key flag (`u8`), then one H.264 access unit in Annex B form, with its parameter sets when it is a key frame |
| 3 | Key frame: the next frame must be one | Rotation: `u16`, degrees clockwise (0, 90, 180 or 270) the picture needs to be upright; sent at the start and whenever the device is turned |

The computer decides the camera, the mode and the bitrate; the device obeys and says what it got.
The computer lowers the bitrate when frames arrive later and later compared with when they were
taken, and raises it again once they keep up. It publishes the picture at a fixed 1280×720 and
30 fps, with black bars where the picture does not fill it.

### Clipboard (6004)

One message per copy, in both directions:

```
[length u32, big-endian: of the rest][count u8]
  then count times: [type length u8][type][data length u32, big-endian][data]
```

Types allowed: `text/plain;charset=utf-8`, `text/html`, `image/png`. At most four items and
16 MiB in all; text must be valid UTF-8 and an image must start with the PNG signature, and a
message that breaks this is dropped. The computer greets a connection that passed the token
check with one byte, `1`, and the device only starts watching its clipboard after it.

The exact bytes of example messages are in `test-vectors/protocol.txt`, which every
implementation's tests check.

## USB accessory (Android)

The computer asks the device to switch to accessory mode (AOA), claims the bulk endpoints and
writes the frames above to them as they are. No ADB or USB debugging is needed.
