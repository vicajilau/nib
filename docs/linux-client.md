# One app that is both ends

How a computer running Nib is the *display* as well as the source of one, so that a GNOME PC can
show another computer's extra screen, in the same app that shares its own. It was written as a
plan and built step by step; all seven steps are done, and the shared modules below live in
[`nib-core/`](../nib-core). The receiving side is in [`src/receiver/`](../src/receiver) (listening,
pairing, decoding, input, sound, clipboard) and [`src/ui/receiving.rs`](../src/ui/receiving.rs)
(the switch, the pairing and the window). The parts below describe the reasoning, and some of
them are written in the future tense of the plan.

## Why one app

The phone and tablet apps are already both ends: they show the screen, and they serve the
camera, the microphone and the clipboard to the computer. The protocol does not care which side
is which for most channels. Installing one Nib and having every device it finds able to use any
other is simpler to explain and to install than a host package and a viewer package.

## What the code was

This is what step 1 found, before steps 2 and 3 added the device's side of the multiplexer, the TLS server and the pairing.

Everything under `src/daemon/` plays **one role**: the computer that dials the device. That
shows in three places that a viewer would have to play from the other side.

- **Connecting.** The computer opens the TCP connection and is the TLS *client*
  ([`wifi/tls.rs`](../nib-core/src/wifi/tls.rs) has a client configuration; the only server
  configuration is in the tests). The device listens and advertises `_nib._tcp` over mDNS;
  the computer only browses ([`wifi/discovery/`](../nib-core/src/wifi/discovery)).
- **The multiplexer.** [`mux/`](../nib-core/src/mux/mod.rs) reads a device's Hello and Open
  frames and dials local ports. It never writes a Hello or an Open, and a channel's direction is
  fixed by who dials. A viewer must do the opposite: send the Hello, send an Open for each
  connection to a port of its own, and serve the channels.
- **Pairing.** [`wifi/pairing.rs`](../nib-core/src/wifi/pairing.rs) is the computer's half of the
  exchange (`pc_exchange`, `exchange_confirmation`). The device's half exists only in Kotlin and
  Swift, and the "pairing window" that lets a device accept a pairing is app code on those sides.

What a viewer *needs* is therefore known: the device side of the protocol, in Rust, in the same
binary.

## Where each module stands

**Shared: the protocol and what carries it.** Nothing GNOME-specific, and a viewer needs it too.

| Module | Notes |
| --- | --- |
| `auth`, `sync`, `error`, `test_vectors` | small helpers |
| `mux/frame`, `mux/congestion` | frame encoding and the backlog; the device role needs the encoder side of Hello and Open |
| `wifi/identity`, `wifi/trust` | this machine's certificate and the peers it trusts |
| `wifi/tls` | needs a server configuration outside the tests |
| `wifi/link` (`tls_link`, `wire`) | a TLS stream two threads can use; today only the client connection |
| `wifi/pairing` | the computer's half; the device's half is to be written |
| `wifi/discovery` | browsing; advertising is to be added |
| `clipboard` | the messages both ends already speak (a copy and its items) |

**Source only: needs GNOME, PipeWire and the portals.** A computer that only *views* never
loads these.

| Module | What it does |
| --- | --- |
| `virtual_monitor`, `monitor_layout`, `screencast`, `frame_gate`, `bitrate`, `presence` | the virtual monitor, its capture, and the video sent to a device |
| `eis`, `input_injector`, `keyboard` | touch, stylus and typing from the device injected into the session |
| `audio`, `mic`, `camera`, `channels` | the device as speaker, microphone and camera, as PipeWire nodes |
| `clipboard/bridge`, `clipboard/server` | the portal clipboard |
| `permission`, `away` | portal grants, and the computer being locked or asleep |
| `usb_transport`, `usbmuxd`, `wifi/cable` | the USB accessory and the iOS cable; a viewer has no cable |
| `hold`, `reconnect`, `slots`, `devices`, `grouping`, `link` | when to start a stream again, which ports each device uses and how devices are listed |
| `NibDaemon` (`daemon/mod.rs`) | one stream, start to finish |

The window, the tray and the settings (`ui`, `indicator`, `settings`) are shared by both ends and
will grow a way to turn the receiving end on.

## What is new

- A **TLS server** and an **mDNS advertisement**, with the same certificate rules as the phone.
- The **device role of the multiplexer**: Hello, Open, Data, Close from the other side.
- **Pairing as the device**, with the same six digits shown on both screens, and a way for the
  user to open and close the pairing window.
- A **window that shows the video**: H.264 decoding with GStreamer and a way to draw it in GTK4.
  This is the one real unknown. The ready-made GTK4 sink is not in every distribution, so the
  first step is to check what each supported system has, and otherwise draw the frames ourselves.
- **Input**: the pointer, and the keys, as the 20-byte packets the device sends.
- **Sound**, then **clipboard**; the **microphone** and the **camera** of the viewer are left
  out at first.

## Decisions

- **Off by default.** A computer that accepts connections has a port open. Receiving is a switch
  in the settings, off until the user turns it on, and it uses the same pairing as a device; a
  computer that is not paired is refused.
- **One window, no mode picker.** The main window lists the devices as it does now. Turning the
  receiving end on adds "This computer can be used as a display" and lets others see it. What
  the computer can do is shown only if it can do it: a machine without GNOME's screen sharing
  just has no source side.
- **The protocol does not change.** A viewer speaks what the phone speaks, so an old Nib can
  still stream to a new one and the other way round, and `docs/protocol.md` stays the one
  description.

## Steps

Each is a pull request that leaves the program working.

1. **Make the shared part stand alone** (done). Move the protocol and transport modules above into a
   crate of their own, with no GTK, GNOME or PipeWire in it, and the host depends on it.
   Behaviour does not change. This is worth doing even if nothing else follows: the protocol
   would be tested without the desktop.
2. **The device side of the multiplexer, in that crate** (done), tested against the existing computer
   side in the same process.
3. **A TLS server and pairing as the device** (done), tested against the computer side the same way.
4. **A viewer with video only** (done: the receiver in `src/receiver/` listens, pairs, announces itself and decodes the video, and the main window has the switch, the pairing and the list of computers; the picture is shown in a full-screen window, in software)
5. **Pointer and keys** (done: the viewer sends the pointer as a mouse does, by amounts, with the three buttons and scrolling, over the Wayland pointer lock, and F8 switches to pointing at a place on the picture, which a finger always does; the keys go as keysyms; all over the input channel, with the packets 0x07 to 0x09 of `docs/protocol.md`)
6. **Sound and clipboard.** Sound is done (the raw samples the computer serves on the sound port are played with GStreamer's default output); the clipboard is done too (its protocol moved into `nib-core`; text and PNG pictures go both ways while streaming (text when a copy has both); formatted text stays for later).
7. **Discovery and the list** (done, with the website and the README: the announcement says it is a computer, the sender's list shows the computer icon and leaves out the camera and microphone): advertising, and the receiving computer showing up as a device
   in another's list, with the website and README saying so.

Steps 1 to 3 need no new hardware and can be tested on one machine. Steps 4 and on need two
computers on the same network, and the video step needs checking on more than one distribution.

## Questions this does not settle

- How to draw the video in GTK4 on every supported system (see above).
- Whether the receiving computer should also accept a cable. It has nothing like Android's
  accessory mode, so for now Wi-Fi only.
- What a receiving computer does about its own screen locking or going to sleep: while the viewer's window is open it asks the desktop not to blank, lock or suspend for being idle.
