<p align="center">
  <img src="data/icons/hicolor/scalable/apps/dev.victorcarreras.Nib.svg" width="128" height="128" alt="Nib logo">
</p>

<h1 align="center">Nib</h1>

<p align="center">
  <a href="https://github.com/vicajilau/nib/actions/workflows/ci.yml">
    <img src="https://github.com/vicajilau/nib/actions/workflows/ci.yml/badge.svg" alt="CI status">
  </a>
  <a href="https://github.com/vicajilau/nib/actions/workflows/pages.yml">
    <img src="https://github.com/vicajilau/nib/actions/workflows/pages.yml/badge.svg" alt="Website status">
  </a>
  <a href="https://github.com/vicajilau/nib/releases/latest">
    <img src="https://img.shields.io/github/v/release/vicajilau/nib" alt="Latest release">
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg" alt="License: GPL-3.0-or-later">
  </a>
</p>

<p align="center">
  <a href="https://vicajilau.github.io/nib/">
    <img src="https://img.shields.io/badge/website-vicajilau.github.io%2Fnib-e66100" alt="Website">
  </a>
  <a href="https://github.com/vicajilau/nib/releases/latest">
    <img src="https://img.shields.io/badge/Android-app%20APK-3DDC84?logo=android&logoColor=white" alt="Android app">
  </a>
  <a href="https://vicajilau.github.io/nib/apt/">
    <img src="https://img.shields.io/badge/Debian%20%2F%20Ubuntu-apt%20repository-A81D33?logo=debian&logoColor=white" alt="apt repository">
  </a>
  <img src="https://img.shields.io/badge/languages-12-blue" alt="12 languages">
</p>

**Nib** is an open-source desktop app for **GNOME** that gives your computer an extra screen. It turns an **Android tablet or phone**, an iPhone or iPad, or **a second computer running Nib** into a low-latency external secondary display: over a USB cable or encrypted Wi-Fi, with multitouch and stylus on a tablet and mouse and keyboard on a computer. The same app is both ends, so any computer with Nib can share its screen, and, if you turn it on, be the screen of another one.

Written in **Rust**, **GTK4**, and **Libadwaita** on the desktop side, with a **Flutter** companion app on the device side, Nib provides a native, seamless experience adhering to the GNOME Human Interface Guidelines (HIG).

> **Status**
>
> - **Android**: fully working: video, multitouch, stylus, sound on the device, microphone, camera and typing from the device.
> - **iPhone and iPad**: working over Wi-Fi and over the USB cable once paired (through `usbmuxd`). Video, sound, microphone and pairing have been tried on an iPhone against a real host. It is not in the App Store yet, so it is built from source on a Mac. iOS stops the app's server when it goes to the background; with "Reconnect by itself" on (the default), the computer starts the stream again when you open the app.
> - **Another computer as the display**: new in 0.9.0. Works over Wi-Fi (video, mouse and keyboard, sound and the clipboard, with text and pictures) and is off by default.
>
> To build the apps yourself, see [Building & Running](#building--running).

<p align="center">
  <img src="data/screenshots/main-window.png" width="760" alt="Nib's main window with a connected tablet and its Start Stream button, next to a tablet showing the extended desktop">
</p>

---

## Install

Nib is installed from a `.deb` package, which also installs the udev rule the USB cable needs. Packages are built for x86-64 (amd64) and for 64-bit ARM (arm64, aarch64), and apt and dnf pick the one that fits the computer. On Debian and Ubuntu, install it from the signed apt repository, and it will be updated along with the rest of the system:

```bash
sudo curl -fsSL https://vicajilau.github.io/nib/apt/nib.sources -o /etc/apt/sources.list.d/nib.sources
sudo apt update && sudo apt install nib
```

The first command only tells apt where the repository is and which key signs it; the key is inside that file.

Unplug and replug the device after installing, so the udev rule applies to it.

On Fedora, install it from the signed dnf repository, which also takes care of the updates:

```bash
sudo curl -fsSL https://vicajilau.github.io/nib/rpm/nib.repo -o /etc/yum.repos.d/nib.repo
sudo dnf install nib
```

dnf asks to confirm the repository's key the first time. The `.rpm` of each release is on its [release page](https://github.com/vicajilau/nib/releases/latest) too, to install with `sudo dnf install ./nib-*.rpm`. It holds the same files as the `.deb`, including the udev rule. It is a newer format for Nib and has had less testing than the `.deb`, so please open an issue if it fails on your release. Fedora does not ship the usual H.264 encoders, so dnf also installs OpenH264 (`gstreamer1-plugin-openh264`), which Nib uses as a software encoder. For a faster one, x264 (`gstreamer1-plugins-ugly`) is in RPM Fusion.

Each release also has a `SHA256SUMS` file. After downloading files from the release page, put it in the same folder and run `sha256sum -c --ignore-missing SHA256SUMS` to check them.

To build the package yourself instead:

```bash
cargo install cargo-deb --locked
cargo deb
sudo apt install ./target/debian/nib_*.deb
```

You can also run Nib from source (see [Building & Running](#building--running)).

---

## Getting Started

Nib reaches an Android or iOS device over a USB cable or over your Wi-Fi network. Install the Nib app on the device first (see [Client app (Android)](#client-app-android) or [Client app (iOS / iPadOS)](#client-app-ios--ipados)).

### Android over the cable

1. Connect the device to your computer with a USB cable.
2. Open the Nib app on the device (or accept the prompt Android shows when it is plugged in).
3. Launch Nib on the desktop — the device should appear in the device list, ready to stream.

No USB debugging is needed: Nib uses Android's own accessory mode. The one requirement is a udev rule that lets your user open the device while it is in that mode. The `.deb` package installs it for you; if you build from source, copy it once:

```bash
sudo cp data/udev/70-nib-usb.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=usb
```

Then unplug and replug the device.

### iPhone and iPad over the cable

iOS has no counterpart of Android's accessory mode, but a cable still works through `usbmuxd`, the service that Xcode and Finder use to talk to a device and that most distributions already run (the `.deb` recommends the `usbmuxd` package). Pair the device over Wi-Fi first, below; from then on, with Nib open on the device and the cable plugged in, the same device offers USB as another way to reach it, and the cable is used by default. If the device asks whether to trust the computer, accept.

It needs no udev rule and no network. The connection is the same encrypted, authenticated one as over Wi-Fi: it reaches a port that only the cable can reach, and the computer still checks the device's certificate.

### Over Wi-Fi

Wi-Fi needs no cable, no udev rule and no USB debugging. Both devices must be on the same network, and the network must let them see each other (some guest networks and public hotspots don't).

1. On the device, open Nib, tap the **Wi-Fi** button and choose **Pair a computer**.
2. On the desktop, choose **Pair** next to the device.
3. Both screens show the same six-digit code. Confirm on each that the codes match.

The device then appears in the list with the **Wi-Fi** label, ready to stream. Pairing happens once. To undo it, use **Forget** (asked to confirm first), at the bottom of the options button on the device's row, or on the device itself, on either side, which removes the pairing on both. If the other side is not reachable at that moment, it keeps the pairing until it is next in contact, or until you forget it there too.

How it is protected:

- Everything goes through TLS 1.3, and each side only trusts the certificate it was paired with. Names and addresses on the network are never trusted.
- The device's private key stays on the device: in the Android Keystore, where it cannot be exported, or in the iOS Keychain, restricted to that device.
- The desktop opens no network port. Only the device listens, and it refuses every computer it was not paired with before any data is exchanged.
- The device is only discoverable while Nib is open on its screen. Pairing needs the device's pairing window to be open, which lasts two minutes, and a code both people confirm.

A pairing lets the computer use the device as a screen and play its sound there, and lets the device send its touch, stylus and keyboard input to the computer. The microphone, the camera and the clipboard are separate: nothing is recorded unless you switch **Tablet as microphone** on in the device's options, and the device asks for permission to record the first time; nothing is filmed unless you switch **Tablet as a webcam** on there, and the device asks for permission to use its camera the first time; nothing is shared from the clipboard unless you switch **Share the clipboard** on there, and GNOME's own dialog says so.

What this does not cover: someone who holds a paired device that is unlocked can use it as paired, and a network that isolates its clients from each other (many guest networks) will keep the two from finding each other. In that case use the cable.

### Another computer as the display

Off by default. On the computer that will show the picture:

1. Install Nib, open it, and turn on "Let other computers use this screen". It needs an H.264 decoder, which on Ubuntu and Debian is `gstreamer1.0-libav`, and decodes in software.
2. Press Pair. It stays open for two minutes.

On the computer that shares its screen, open Nib: the other one is in the list with a computer icon. Press Pair next to it, check that both screens show the same six digits, and press Start Stream as with any device. It works over Wi-Fi only.

The picture opens in a full-screen window (Esc or F11 to leave it). The trackpad or mouse moves the other computer's pointer as a mouse does, across all its screens, with the three buttons and scrolling; F8 switches to pointing at a place on the picture, which a finger on a touch screen always does. Keys, sound and, if it is switched on, the clipboard go with it, text and pictures (text wins when a copy has both). "Pointer speed" in the same group sets how fast the pointer moves. In the list of the computer that shares, it has no camera or microphone options.

### Options for each device

The display mode (extend or mirror), the sound on the device, the microphone, the camera, the clipboard and reconnecting by itself are chosen for each device, so a tablet and a phone can work differently. The first time you start a device Nib asks about them, with what each one does. Afterwards they are in the options button on the device's row. The sound, the microphone and the camera change at once, even while it streams; the display mode can only be changed with the stream stopped, and the clipboard takes effect the next time you start it.

### Sound, microphone, camera and typing

**Sound.** When a stream starts, a new output with the name of the device appears in Settings → Sound. Choose it there, for all sound or for one app, and it plays on the device. Switch **Sound on the tablet** off in the device's options to leave it out. It needs PipeWire, which current GNOME desktops already use.

**Typing.** Tap the keyboard button at the top left of the device's screen to bring up its keyboard, and what you type appears on the computer. The button below it shows or hides the extra keys bar, and the choice is remembered. Tap a modifier such as Ctrl and then a key to send a shortcut like Ctrl+C. A keyboard attached to the device works as well, with its shortcuts, arrows and function keys. Typing needs its own permission: the first time, GNOME shows two prompts when a stream starts, one for the screen and one for the keyboard.

**Microphone.** Switch **Tablet as microphone** on in the device's options and the tablet shows up as an input in Settings → Sound. The first time, the device asks for permission to record; until you grant it nothing is sent. While the microphone is being sent, a red "Microphone on" tag shows on the device's screen. Switching the option off, or stopping the stream, ends the recording at once. Android only lets an app record while it is in front, so keep Nib open on the device.

**Camera.** Switch **Tablet as a webcam** on in the device's options, choose the front or the back camera, and the device shows up as a camera named after it in the programs that list cameras. The first time, the device asks for permission to use its camera and, on recent Android, to show a notification; until you grant them nothing is sent. While it films, the device shows a notification and a "Camera on" tag, and it keeps filming with Nib minimized or the screen locked, because Android only lets a foreground service do that; switching the option off, or stopping the stream, ends it at once, and the camera goes from the computer. A program that was using it keeps its last picture, and when you switch the camera on again you choose it again in that program (a video call, for instance: pick the camera in its settings). Changing the camera while it films makes the device connect again to the other one. The picture is always 1280×720 at 30 fps, with black bars if the camera's own shape differs, and the computer asks the device for less video when the link cannot carry it. If the stream ends on its own (a cable pulled out, the link dropping) the camera stays for a minute showing black, and the picture goes on by itself when the device comes back, so a call does not lose it; a stream you stop yourself takes the camera with it at once. While the camera is on, some devices cannot use their camera for anything else: a phone's face unlock, for instance, will not work until you switch it off.

The camera is a PipeWire camera, which programs that support PipeWire cameras list next to the real ones. Chrome and Chromium need you to turn on `chrome://flags/#enable-webrtc-pipewire-camera` and restart them first; it has been tried with Chrome and Google Meet, and other programs may differ. A program that only reads `/dev/video*` does not see it. Decoding needs an H.264 decoder: the `.deb` recommends `gstreamer1.0-libav`, and on Fedora install the OpenH264 one.

**Clipboard.** Switch **Share the clipboard** on in the device's options and the computer and every connected device share one clipboard: the last thing copied anywhere is what all of them paste. It carries plain text, formatted text and PNG images up to 16 MB, and nothing else. It takes effect the next time you start a stream, because GNOME has to be asked for it before the screen-sharing session begins: the first time its dialog shows **Allow Clipboard Access**, and a permission remembered without it does not carry it, so Nib remembers the one with the clipboard apart. Whenever something copied on a device is pasted on the computer, a notification says which device it came from. Android and iOS only let the app in front read the clipboard, so keep Nib open on the device: what you copied elsewhere is sent when you come back to it, and iOS asks you to allow pasting from other apps. It is off by default, and what is copied is never written to disk.

### Locking, sleeping and permissions

GNOME closes the screen-sharing session when the screen locks, and a suspend breaks the link to the device, so the stream ends. Nib notices that this was the lock or the sleep and not you, and starts the stream again once you are back and the device is reachable, without new prompts. If you stop the stream yourself, from Nib or from GNOME's screen-sharing indicator, it stays stopped.

A Wi-Fi link can also drop on its own, for instance when the app on an iPhone goes to the background, and a cable can be pulled out. With "Reconnect by itself" on in the device's options, which is the default, Nib keeps the virtual monitor for up to a minute and puts a new link on it when the device is back, so the windows stay where they are and the video continues. If the device takes longer, or its screen changed size meanwhile, Nib starts the stream again, which moves the windows, and gives up after ten minutes. With a cable the stream is made again from scratch, which moves the windows, and it starts by itself once the device is plugged back in, up to ten minutes later. Turn it off to have to start it yourself. A stream you stop, or stop from GNOME's screen-sharing control, is never restarted.

Windows that were on the tablet's screen are moved to the main screen by GNOME while you are away, and Nib cannot move them back.

The permissions GNOME asks for are remembered in `~/.config/nib/portal-tokens`, a file only your user can read. Delete it to be asked again.

### If something goes wrong

Choose **Diagnostics** in the main menu: it shows the versions, the desktop, the video encoder, how the video is doing (frames sent and dropped, bitrate), what is connected and the recent log, so you can read it and copy it into an [issue](https://github.com/vicajilau/nib/issues). Serial numbers and fingerprints are shortened, and Nib sends nothing anywhere.

### One row per device

A device that can be reached in more than one way (the USB cable and Wi-Fi) appears as a single row. The row always shows how it is connected, and when there is more than one way, that label is a menu: pick another and Nib remembers the choice for that device. The choice can be changed while nothing is streaming.

Without a choice, Nib suggests the first way that is ready, in this order: USB cable, then Wi-Fi. The suggestion is marked **Recommended** in the menu.

To tell that a cable and a Wi-Fi entry are the same device, Nib learns it the first time you stream to the device over the cable. Until then the device shows up once for each way.

---

## Key Features

- **Low-latency video streaming**: Hardware-accelerated H.264 encoding on the host (VA-API / NVENC, with a software fallback) decoded by the device's own video chip (`MediaCodec` on Android, `VideoToolbox` on iOS).
- **Saves power when nobody is looking**: when the tablet's screen is turned off or another app is in front for more than five seconds, the computer stops capturing and encoding video, and starts again from the moment the screen is back. Sound, microphone and typing keep working meanwhile.
- **Keeps going when you lock the computer**: locking the screen or putting the computer to sleep ends the stream, because GNOME closes the screen-sharing session. Nib starts it again by itself once you are back and the device is reachable, without new prompts.
- **Shared clipboard** (off by default): one clipboard for the computer and every connected device, where the last copy anywhere replaces the rest. Copy on the computer and paste on a device, or the other way round: text, formatted text and PNG images, up to 16 MB. It only works while a stream is running, takes effect the next time you start one, and a notification names the device whenever something it copied is pasted on the computer. Android and iOS only let the app that is in front read the clipboard, so copies made on the device while Nib is not on its screen are not seen.
- **Asks for permission once**: the screen and keyboard permissions GNOME asks for are remembered, so its two dialogs only appear the first time.
- **Follows the connection**: when the link falls behind, as Wi-Fi often does, Nib drops whole video frames and lowers the quality instead of lagging further, and raises it again when the link clears.
- **Concurrent multi-device support**: Connect several tablets/phones at once without port collisions: each device gets its own port pair from a pool (`6000 + slot * 2` for video, `6001 + slot * 2` for input).
- **No display settings to get right**: the stream is always the size of the device's own screen; you only choose between extending the desktop and mirroring it.
- **Automatic device classification**: Detects whether a connected device is a tablet or a phone (`tablet-symbolic` vs `phone-symbolic`) from the name and screen size the app reports when the device connects.
- **Touch & stylus**: the tablet is a real multitouch screen to the desktop, so GNOME's own
  touch handling applies: tap, drag, long press. Multi-finger gestures depend on the device, since
  many Android tablets keep three-finger swipes for themselves. The stylus
  acts as a precise pointer; pressure and tilt are not forwarded.
- **Sound on the tablet**: the device is added to your sound outputs, so you can send any app's audio to it from Settings → Sound. It is on by default and can be switched off in the device's options. Your default output is never changed.
- **Tablet as a microphone**: what the device's microphone hears becomes a sound input on the computer, which you can pick in Settings → Sound. It is off by default, the device only records while you have it switched on in its options, and the device's screen shows when it is recording.
- **Tablet as a webcam**: the device's camera, front or back, becomes a camera on the computer that video calls list next to the real ones. It needs no driver and no root, and it is off by default: the device only films while you have it switched on in its options, and it shows a notification and a "Camera on" tag while it does. The iPhone and iPad cannot be a camera yet.
- **Typing from the device**: the keyboard on the tablet, or a keyboard attached to it, types on the computer. Keys are sent as characters, not positions, so accents and symbols come out right whatever layout the computer has. An extra keys bar adds Esc, Tab, Ctrl, Alt, Shift, Super, arrows and more for shortcuts, and can be hidden.
- **Another computer as the display** (off by default): the same app can be the screen of a second GNOME computer over Wi-Fi, with its mouse, keys, sound and clipboard. See [Another computer as the display](#another-computer-as-the-display).
- **Libadwaita toast notifications** for real-time feedback (portal cancellation, connection events, etc.).

---

## Building & Running

### Host app (Linux)

#### Prerequisites
```bash
# Ubuntu / Debian
sudo apt install cargo rustc libgtk-4-dev libadwaita-1-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libpipewire-0.3-dev pipewire-bin

# Fedora
sudo dnf install cargo rust-compiler gtk4-devel libadwaita-devel gstreamer1-devel gstreamer1-plugins-base-devel pipewire-devel pipewire-utils
```

#### Run host
```bash
cargo run
```

### Client app (Android)

```bash
cd nib_client

# Run on a connected Android device / emulator
flutter run

# Build a release APK
flutter build apk --release
```

Every release also carries a signed APK, so most people can just download it from the [latest release](https://github.com/vicajilau/nib/releases/latest) instead of building it. A local release build is signed with the debug key; the release workflow signs it with the project's key.

When the app was installed by hand, it asks GitHub once at start whether a newer release exists and, if so, shows an "Update available" button on its waiting screen that opens the download. That request carries nothing but the usual network data and the name "Nib"; it is skipped when F-Droid, Droid-ify, Obtainium or Google Play installed the app, as they handle updates themselves. The video and touch traffic never leaves your cable or your local network.

### Client app (iOS / iPadOS)

Needs a Mac with Xcode 15 or later and an iPhone or iPad on iOS 15 or later. The simulator can run the app and pair, but has no real local network or video decoder to speak of, so use a device.

```bash
cd nib_client
flutter run -d <your device>   # signed with your own Apple ID in Xcode (Runner > Signing)
```

iOS has no counterpart of Android's USB accessory mode, so the computer reaches the device over Wi-Fi, or over the cable through `usbmuxd` once paired: the app also listens on port 6100 of its own loopback interface, which only that tunnel reaches. iOS does not let the app keep serving once it leaves the screen, so keep it open while you use the display. If you switch away, the stream drops and, with "Reconnect by itself" on in the computer's main window, continues when you come back within a minute, with the windows where they were; after a longer absence they are moved to the main monitor and the stream starts again. The first launch asks for local network access, which the computer needs to find the device, and microphone access is asked for only when you make the device a microphone. The native code lives in `nib_client/ios/Runner/Nib/` and mirrors the Android files one by one. Its tests run with `xcodebuild test -workspace ios/Runner.xcworkspace -scheme Runner -destination 'platform=iOS Simulator,name=<a simulator>'`.

---

## Architecture

Nib turns a device into a display by capturing a virtual monitor on the computer, sending it to the device as H.264 over one multiplexed link (a USB cable or Wi-Fi), and carrying touch, stylus, keys, sound, the microphone and the clipboard back and forth on the same link.

[docs/architecture.md](docs/architecture.md) explains how it is put together, how a stream starts and how the link recovers, and [docs/protocol.md](docs/protocol.md) is the specification of what is sent over it.

### 1. Host application (Linux)

* **Language:** Rust
* **UI framework:** GTK4 & Libadwaita (`gtk4-rs`, `libadwaita-rs`)
* **Display server & portals:** Wayland / Mutter via `org.freedesktop.portal.ScreenCast` and `RemoteDesktop`
* **Video pipeline:** GStreamer (`gstreamer-rs`) with VA-API / NVENC H.264 encoding
* **Input injection:** Freedesktop RemoteDesktop portal (`ashpd`) and libei (`reis`) — no raw `uinput` access needed. Touch and stylus go through libei; typing goes through a portal session of its own, because the portal won't take key presses on a session that uses libei
* **Sound:** PipeWire. A virtual output (`pw-record`) sends what is played into it to the device, and a virtual input (`pw-cat`) is fed with what the device's microphone records. Both show in the sound settings with Nib's icon
* **Camera:** the device codes what its camera films as H.264; the computer decodes it with GStreamer (`avdec_h264` from `gstreamer1.0-libav`, or OpenH264) and publishes it as a PipeWire `Video/Source` node with the role `Camera` (`pipewiresink`), at a fixed 1280×720 and 30 fps so programs never see the size change

### 2. Client application (`nib_client`)

* **Framework:** Flutter (Dart)
* **Android:** Kotlin plugin using `MediaCodec` + `SurfaceTexture` — implemented and working
* **iOS / iPadOS:** Swift code in `nib_client/ios/Runner/Nib/`: `VideoToolbox` + `CVPixelBuffer` into a Flutter texture, over Wi-Fi or the USB cable through `usbmuxd`
* **Protocol:** the video, input and sound sockets are carried over one multiplexed link: the USB accessory pipe (Android), or a TLS 1.3 connection over Wi-Fi or, for an iPhone or iPad, through the cable with `usbmuxd`

---

## Code of Conduct

This project follows the [GNOME Code of Conduct](https://conduct.gnome.org/). By participating, you're expected to uphold it — please report any unacceptable behavior to the [Code of Conduct Committee](https://conduct.gnome.org/reporter-guide).

---

## License

GPL-3.0-or-later. Designed for use with the GNOME desktop.
