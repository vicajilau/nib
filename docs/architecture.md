# Architecture

How Nib is put together, for someone who is about to change it. The [README](../README.md) says
what Nib does and how to use it; the [protocol](protocol.md) says what goes over the wire.
This says where things live and why they are shaped the way they are.

## The idea

Nib turns a tablet, a phone or another computer into a second display. The computer (a Rust/GTK4 app on GNOME)
captures a virtual monitor and sends it to the device as H.264; the device (a Flutter app with
a native Kotlin or Swift half, or this same app on another computer, see below) decodes and shows it, and sends back touch, stylus and keys.
Sound, the microphone, the camera and the clipboard ride along.

Everything between the two goes over **one link**, so the rest of the program doesn't care
whether that link is a USB cable or Wi-Fi.

```
GTK UI ── NibDaemon ── Link ══════════════ Link ── LinkBridge ── loopback ports ── app code
(one per   (one per    USB accessory,      (on the    (device)     6000..6004      decoder,
 window)    stream)    cable via usbmuxd,   device)                                input, ...
                       or Wi-Fi TLS 1.3
```

## What it is built with

### Host application (Linux)

* **Language:** Rust
* **UI framework:** GTK4 & Libadwaita (`gtk4-rs`, `libadwaita-rs`)
* **Display server & portals:** Wayland / Mutter via `org.freedesktop.portal.ScreenCast` and `RemoteDesktop`
* **Video pipeline:** GStreamer (`gstreamer-rs`) with VA-API / NVENC H.264 encoding
* **Input injection:** Freedesktop RemoteDesktop portal (`ashpd`) and libei (`reis`) — no raw `uinput` access needed. Touch and stylus go through libei; typing goes through a portal session of its own, because the portal won't take key presses on a session that uses libei
* **Sound:** PipeWire. A virtual output (`pw-record`) sends what is played into it to the device, and a virtual input (`pw-cat`) is fed with what the device's microphone records. Both show in the sound settings with Nib's icon
* **Camera:** the device codes what its camera films as H.264; the computer decodes it with GStreamer (`avdec_h264` from `gstreamer1.0-libav`, or OpenH264) and publishes it as a PipeWire `Video/Source` node with the role `Camera` (`pipewiresink`), at a fixed 1280×720 and 30 fps so programs never see the size change

### Client application (`nib_client`)

* **Framework:** Flutter (Dart)
* **Android:** Kotlin plugin using `MediaCodec` + `SurfaceTexture` — implemented and working
* **iOS / iPadOS:** Swift code in `nib_client/ios/Runner/Nib/`: `VideoToolbox` + `CVPixelBuffer` into a Flutter texture, over Wi-Fi or the USB cable through `usbmuxd`
* **Protocol:** the video, input and sound sockets are carried over one multiplexed link: the USB accessory pipe (Android), or a TLS 1.3 connection over Wi-Fi or, for an iPhone or iPad, through the cable with `usbmuxd`

## The pieces

What runs where, and which channel carries what:

```mermaid
graph TD
    subgraph Host ["Nib Host (Linux Desktop)"]
        A[GTK4 / Libadwaita UI - Rust] --> B[USB / Wi-Fi link]
        A --> C[Portal session: ScreenCast + RemoteDesktop]
        C --> D[GStreamer H.264 encoder]
        C --> T[libei: touch & stylus injection]
        A --> K[Portal session: RemoteDesktop keyboard]
        A --> W[PipeWire: virtual output, input & camera]
        A --> CP[Portal clipboard]
    end

    subgraph Transport ["Multiplexed link: USB accessory, usbmuxd cable tunnel or Wi-Fi (TLS 1.3)"]
        V[Video: host to device]
        I[Input: device to host]
        SO[Sound: host to device]
        MI[Microphone: device to host]
        CM[Camera: device to host]
        CB[Clipboard: both ways]
    end

    subgraph Client ["Nib Client (Flutter + Kotlin or Swift)"]
        G["Video decoder - MediaCodec / VideoToolbox"] --> J[Texture]
        H[InputSocketClient - touch, stylus & keys]
        P["SpeakerPlayer - AudioTrack / AVAudioEngine"]
        R["MicSender - AudioRecord / AVAudioEngine"]
        CA["CameraSender - Camera2 + MediaCodec"]
        CS["ClipboardSync - ClipboardManager / UIPasteboard"]
    end

    D --> V --> G
    H --> I
    I --> T
    I --> K
    W --> SO --> P
    R --> MI --> W
    CA --> CM --> W
    CP <--> CB <--> CS
```

## The link and the multiplexer

The device's app listens on **loopback ports of its own** (6000 video, 6001 input, 6002 sound,
6003 microphone, 6004 clipboard, 6005 camera). Every connection it accepts becomes a *channel* on the link,
and the computer dials the matching local port for each. So the video and input servers on the
computer are ordinary TCP servers, whatever carries the bytes. That is what
[`nib-core/src/mux/`](../nib-core/src/mux/mod.rs) does, and it is the same on both ends.

The protocol and the secure link live in their own crate, [`nib-core/`](../nib-core): the multiplexer, TLS and pairing, finding peers, and the messages of the channels. Nothing in it depends on the desktop, so what a computer does *with* a link (the virtual monitor, the capture, the portals) stays in `src/`. See [one app that is both ends](linux-client.md) for why.

Three things can carry the link, all feeding the same multiplexer:

| Link | Device | Where |
| --- | --- | --- |
| USB accessory (AOA), no ADB needed | Android | [`usb_transport/`](../src/daemon/usb_transport) |
| TLS 1.3 over Wi-Fi, certificates pinned on both sides | Android, iOS | [`wifi/`](../src/daemon/wifi) |
| The same TLS through the cable, via `usbmuxd` | iOS | [`usbmuxd.rs`](../src/daemon/usbmuxd.rs), [`wifi/cable.rs`](../src/daemon/wifi/cable.rs) |

[`daemon/link/`](../src/daemon/link) hides the difference and knows how to open the link again
from a `LinkTarget`, which is what makes reconnecting possible.

**Who trusts whom.** The computer connects to the device, never the other way round, so the
computer opens no port. Trust is the certificate fingerprint checked in the TLS handshake;
what a device advertises over mDNS is only used to learn where to connect. Pairing is a
commit-and-reveal exchange that ends in six digits the user compares on both screens
([`wifi/pairing.rs`](../nib-core/src/wifi/pairing.rs)).

**What a pairing allows.** A paired device can send input: touch and stylus on its own screen, the
keys it types, and, from a computer that shows the picture, the pointer's movement, the buttons and
the scroll. Touch and stylus stay on the device's screen, but the keys and the mouse do not: a
paired device can use the computer as if it sat at its keyboard and mouse. Pairing is that trust,
which is why both people confirm the six digits, and why a device that is lost is forgotten from the
list. The mouse packets are accepted from any paired device and not only from a computer: telling
them apart would depend on what the device advertises on the network, which is not trusted (above),
and the keys already give as much.

**Why a token.** The servers listen on loopback, which every program on the computer can
reach. Each stream has a random 16-byte token that only the multiplexer knows, sent first on
every connection it makes; a server drops any connection that doesn't ([`auth.rs`](../nib-core/src/auth.rs)).

## One stream, start to finish

`NibDaemon` ([`daemon/mod.rs`](../src/daemon/mod.rs)) owns one device's stream. `start_stream`
does, in order:

1. **`connect`**: bind the channel servers (sound, microphone, camera, clipboard) and open the link.
   The device says its screen size in its hello; the stream is always that size.
2. **`open_display`**: a portal session (`RemoteDesktop` + `ScreenCast`, plus the clipboard if
   asked) that makes a virtual monitor (Extend) or mirrors one (Mirror)
   ([`virtual_monitor/`](../src/daemon/virtual_monitor)). The permission is remembered, so
   GNOME asks only once ([`permission.rs`](../src/daemon/permission.rs)).
3. **`start_input`**: libei on the portal's connection injects touch and stylus
   ([`eis.rs`](../src/daemon/eis.rs)); typing goes through a portal session of its own
   ([`keyboard.rs`](../src/daemon/keyboard.rs)); the input server reads the device's packets
   ([`input_injector/`](../src/daemon/input_injector)).
4. **`start_video`**: a GStreamer pipeline from the monitor's PipeWire node to the video port
   ([`screencast/`](../src/daemon/screencast/mod.rs)).
5. The channels ([`channels/`](../src/daemon/channels)): sound and microphone are PipeWire
   nodes made by helper programs, the camera is a PipeWire node the program publishes itself
   with GStreamer ([`camera/`](../src/daemon/camera): it decodes what the device films and
   stays in place for a minute after a stream that ended on its own, so a call keeps it), the clipboard goes through the portal
   ([`clipboard/`](../src/daemon/clipboard)).

`stop_stream` undoes this in reverse, and does its blocking work off the GTK thread.

## Keeping the stream good

A live screen is worth nothing late, so a link that can't keep up is handled by dropping, not
by queueing:

- [`mux/congestion/`](../nib-core/src/mux/congestion) limits how much waits for the link and reports congestion.
- [`frame_gate/`](../src/daemon/frame_gate) drops whole frames while the link is behind and
  waits for a key frame before sending again.
- [`bitrate.rs`](../src/daemon/bitrate.rs) cuts the encoder's bitrate at once when the link falls
  behind and raises it a step at a time when it keeps up.
- [`presence/`](../src/daemon/presence) pauses the capture while the device's screen is out
  of view.

## Surviving interruptions

- **A link that drops** (a phone's app goes to the background) does not end the stream: the
  display, sound and input keep running for up to a minute and the stream waits for a new link,
  so windows stay where they are ([`hold.rs`](../src/daemon/hold.rs)).
- **A stream that ends without the user stopping it** is judged by
  [`reconnect/`](../src/daemon/reconnect): the computer's lock or sleep
  ([`away.rs`](../src/daemon/away.rs)) and, if the user allowed it, a dropped Wi-Fi link or a cable
  pulled out are started again (a cable's stream is made again from scratch, not held like a
  Wi-Fi one); anything else is only reported.
- **The screens' arrangement** is remembered and put back, because Mutter forgets it for a
  screen it makes for a screen cast ([`monitor_layout/`](../src/daemon/monitor_layout)).

## The desktop app

[`src/ui/status_page/`](../src/ui/status_page) is the window. `monitor.rs` polls for devices every
three seconds and reconciles them with the running streams; `rows.rs` builds the device list;
`stream.rs` starts and stops streams for a click; `held.rs` handles streams waiting for a link.
Devices that are the same physical one (a cable entry and a Wi-Fi entry) are grouped into one
row ([`daemon/grouping.rs`](../src/daemon/grouping.rs), [`devices.rs`](../src/daemon/devices.rs)).

State that has to survive a restart is a small key file ([`settings.rs`](../src/settings.rs)).
Strings are in [`src/i18n/`](../src/i18n), one file per language, looked up with `tr(key)`.

Threads: GTK owns the main thread; the daemon's async work runs on a Tokio runtime that the
window enters before it calls into the daemon; the multiplexer, the audio helpers and the
servers use plain threads. Anything that can block (stopping GStreamer, waiting for a helper
program) must not run on the GTK thread.

## This computer as a display

The same program can be the other end: a computer that Nib is paired with streams its picture
to this one, and this one shows it in a window (the viewer) and sends back the pointer, the
keys and the clipboard. It is the device's side of the link, played by a desktop app.

- [`nib-core`](../nib-core) is shared by both roles: the protocol, the multiplexer, pairing,
  trust, discovery and the clipboard format. There is no GTK in it.
- [`src/receiver/`](../src/receiver) is what a computer adds: its own identity and the
  computers it trusts, the announcement on the network, and the decoding. `video.rs` decodes
  the H.264 with GStreamer and hands out pictures, `sound.rs` plays the sound, `input.rs` turns
  what the user does into the same 20-byte packets a tablet sends, `pointer.rs` decides where
  a point of the window lands in the picture and which press is a click, and `shared.rs`
  decides what goes in and out of the clipboard (text, HTML or a picture). Nothing in it
  touches the window: it reports [`Event`](../src/receiver/mod.rs)s and the pictures come on
  a channel, so it is tested without a screen.
- [`src/ui/receiving.rs`](../src/ui/receiving.rs) is the window side: the switch, the pairing
  dialog, the list of computers and the viewer. [`pointer_lock.rs`](../src/ui/pointer_lock.rs)
  takes the Wayland pointer lock for mouse mode.

It listens on the same loopback ports a device app does (6000 video, 6001 input, 6002 sound,
6004 clipboard), so the computer that streams to it cannot tell it from a tablet.
[`linux-client.md`](linux-client.md) keeps the decisions that led to this design.

## The device apps

[`nib_client/`](../nib_client) is a Flutter app with the same shape on both platforms.

- **Dart** (`lib/`): `ui/` has the screens (`decoder_screen.dart` and the widgets under
  `ui/decoder/`, the Wi-Fi panel), `network/` talks to the native half over method channels and
  holds the input socket and pairing state, `input/` turns touches, the stylus and keys into
  packets.
- **Native**: Android in `android/.../nib/`, iOS in `ios/Runner/Nib/`. They mirror each other
  file for file: `LinkBridge` serves the loopback ports and carries them over the link,
  `WifiServer` is the TLS server and pairing, `VideoDecoder` feeds `MediaCodec` or
  `VideoToolbox`, and `SpeakerPlayer`, `MicSender`, `CameraSender` and `ClipboardSync` are the other channels.
  The protocol files (`PairingProtocol`, `ClipboardProtocol`) are the parts with unit tests.

iOS stops the app's server when it goes to the background; the computer notices, holds the
stream and starts it again when the app is back.

## Where to look when

| You want to change | Start in |
| --- | --- |
| How a stream starts or stops | `daemon/mod.rs` |
| What goes over the link | `nib-core/src/mux/`, [`docs/protocol.md`](protocol.md) |
| This computer as a display (listening, decoding, the viewer) | `src/receiver/`, `src/ui/receiving.rs`, [`docs/linux-client.md`](linux-client.md) |
| Pairing or trust | `nib-core/src/wifi/pairing.rs`, `trust/`, `tls.rs` |
| Video quality on a bad link | `frame_gate/`, `bitrate.rs` |
| The device list | `ui/status_page/` |
| A channel (sound, microphone, clipboard) | `daemon/channels/`, then the channel's own file, and its Kotlin and Swift twins |
