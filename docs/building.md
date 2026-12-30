# Building & Running

## Host app (Linux)

### Prerequisites
```bash
# Ubuntu / Debian
sudo apt install cargo rustc libgtk-4-dev libadwaita-1-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libpipewire-0.3-dev pipewire-bin

# Fedora
sudo dnf install cargo rust-compiler gtk4-devel libadwaita-devel gstreamer1-devel gstreamer1-plugins-base-devel pipewire-devel pipewire-utils
```

### Run host
```bash
cargo run
```

## Client app (Android)

```bash
cd nib_client

# Run on a connected Android device / emulator
flutter run

# Build a release APK
flutter build apk --release
```

Every release also carries a signed APK, so most people can just download it from the [latest release](https://github.com/vicajilau/nib/releases/latest) instead of building it. A local release build is signed with the debug key; the release workflow signs it with the project's key.

When the app was installed by hand, it asks GitHub once at start whether a newer release exists and, if so, shows an "Update available" button on its waiting screen that opens the download. That request carries nothing but the usual network data and the name "Nib"; it is skipped when F-Droid, Droid-ify, Obtainium or Google Play installed the app, as they handle updates themselves. The video and touch traffic never leaves your cable or your local network.

## Client app (iOS / iPadOS)

Needs a Mac with Xcode 15 or later and an iPhone or iPad on iOS 15 or later. The simulator can run the app and pair, but has no real local network or video decoder to speak of, so use a device.

```bash
cd nib_client
flutter run -d <your device>   # signed with your own Apple ID in Xcode (Runner > Signing)
```

iOS has no counterpart of Android's USB accessory mode, so the computer reaches the device over Wi-Fi, or over the cable through `usbmuxd` once paired: the app also listens on port 6100 of its own loopback interface, which only that tunnel reaches. iOS does not let the app keep serving once it leaves the screen, so keep it open while you use the display. If you switch away, the stream drops and, with "Reconnect by itself" on in the computer's main window, continues when you come back within a minute, with the windows where they were; after a longer absence they are moved to the main monitor and the stream starts again. The first launch asks for local network access, which the computer needs to find the device, and microphone access is asked for only when you make the device a microphone. The native code lives in `nib_client/ios/Runner/Nib/` and mirrors the Android files one by one. Its tests run with `xcodebuild test -workspace ios/Runner.xcworkspace -scheme Runner -destination 'platform=iOS Simulator,name=<a simulator>'`.
