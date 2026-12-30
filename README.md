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
> To build the apps yourself, see [Building & Running](docs/building.md).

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

You can also run Nib from source (see [Building & Running](docs/building.md)).

---

## Getting Started

Nib reaches an Android or iOS device over a USB cable or over your Wi-Fi network. Install the Nib app on the device first (see [Client app (Android)](docs/building.md#client-app-android) or [Client app (iOS / iPadOS)](docs/building.md#client-app-ios--ipados)). Once a device is connected, [Using Nib](docs/usage.md) explains its options, the sound, the microphone, the camera, typing and the clipboard.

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

How pairing is protected, and what it does and does not cover, is in [Pairing and what it protects](docs/usage.md#pairing-and-what-it-protects).

### Another computer as the display

Off by default. On the computer that will show the picture:

1. Install Nib, open it, and turn on "Let other computers use this screen". It needs an H.264 decoder, which on Ubuntu and Debian is `gstreamer1.0-libav`, and decodes in software.
2. Press Pair. It stays open for two minutes.

On the computer that shares its screen, open Nib: the other one is in the list with a computer icon. Press Pair next to it, check that both screens show the same six digits, and press Start Stream as with any device. It works over Wi-Fi only.

The picture opens in a full-screen window (Esc or F11 to leave it). The trackpad or mouse moves the other computer's pointer as a mouse does, across all its screens, with the three buttons and scrolling; F8 switches to pointing at a place on the picture, which a finger on a touch screen always does. Keys, sound and, if it is switched on, the clipboard go with it, text and pictures (text wins when a copy has both). "Pointer speed" in the same group sets how fast the pointer moves. In the list of the computer that shares, it has no camera or microphone options.

---

## Key Features

- **Low latency**: hardware H.264 encoding on the computer (VA-API or NVENC, with a software fallback), decoded by the device's own video chip.
- **USB cable or encrypted Wi-Fi**: TLS 1.3, with each side trusting only the certificate it was paired with.
- **Touch and stylus**: the tablet is a real multitouch screen to GNOME; the stylus is a precise pointer (pressure and tilt are not forwarded).
- **Typing from the device**: characters, not key positions, so accents and symbols come out right on any layout; an extra keys bar for shortcuts.
- **Sound, microphone and camera**: the device is a sound output, a microphone and a webcam on the computer (the last two off by default).
- **One shared clipboard** (off by default): text, formatted text and pictures, up to 16 MB.
- **Several devices at once**, each with its own options.
- **Follows the connection**: it lowers the quality instead of lagging further when the link falls behind.
- **Saves power** when nobody is looking, and **keeps going** when you lock the computer or the link drops.
- **Another computer as the display** (off by default): the same app can be the screen of a second GNOME computer over Wi-Fi. See [Another computer as the display](#another-computer-as-the-display).

Each of these, and how to switch it on, is in [Using Nib](docs/usage.md).

---

## Documentation

- [Using Nib](docs/usage.md): options, sound, microphone, camera, typing, clipboard, locking and reconnecting, diagnostics.
- [Building & Running](docs/building.md): the host app, the Android app and the iOS app.
- [Architecture](docs/architecture.md) and [the protocol](docs/protocol.md): how it is put together and what goes over the link.
- [Contributing](CONTRIBUTING.md), [security](SECURITY.md) and the [release checklist](docs/release-checklist.md).

---

## Built with

Rust, GTK4 and Libadwaita on the desktop (GStreamer, PipeWire, the RemoteDesktop and ScreenCast portals, libei), and Flutter with a native Kotlin or Swift half on the device. The details are in [Architecture](docs/architecture.md#what-it-is-built-with).

---

## Code of Conduct

This project follows the [GNOME Code of Conduct](https://conduct.gnome.org/). By participating, you're expected to uphold it — please report any unacceptable behavior to the [Code of Conduct Committee](https://conduct.gnome.org/reporter-guide).

---

## License

GPL-3.0-or-later. Designed for use with the GNOME desktop.
