# Release checklist

What the automated tests cannot check. Go through it with the build that is about to be
released, on a real computer and a real device, before tagging. It takes about half an hour.
Note anything that fails and fix it before the tag, or say in the release notes that it is known.

Every item says what to do and what should happen.

## Streaming

- [ ] **USB.** Plug the device in, start a stream. Video and touch work.
- [ ] **Wi-Fi.** Start a stream over Wi-Fi from a device that was paired earlier. Video and touch work.
- [ ] **Extend and mirror.** Both modes start, and the picture matches the device's own screen.
- [ ] **Options of each device.** The first start of a device asks for its options, and Cancel starts nothing. Afterwards they are in the button on its row: sound, microphone and camera change at once while streaming, the mode is locked, and two devices keep different options.
- [ ] **Stop and start again** three times in a row. No dialog hangs, and the window does not freeze.
- [ ] **iPhone or iPad on a cable.** With `usbmuxd` running, pair the device over Wi-Fi, plug it in
      and open Nib on it. Its row offers USB as well, and a stream over it shows video and takes touch.
      Unplug it and the stream goes back to waiting for the device.
- [ ] **Start and stop answer at once.** The button shows a spinner and "Starting…" or "Stopping…" from the click, and the window never freezes.
- [ ] **A device that is switched off** is listed under "Paired, not on the network", with its options button (which holds Forget) and nothing to start; at launch nothing is called absent for the first few seconds.
- [ ] **Unplug the cable** while streaming. The stream stops and the row goes back to normal. With
      "Reconnect by itself" off it stays stopped; with it on (the default) the stream starts again
      by itself when the cable is plugged back in.

## Leaving and coming back

- [ ] **Lock the screen** for ten seconds and unlock. The stream starts again by itself, without
      new dialogs.
- [ ] **Suspend** the computer for a minute and wake it. The stream starts again once the device
      is reachable. (This one has only ever been tried by hand.)
- [ ] **Stop from GNOME's sharing indicator.** The stream stays stopped and Nib says so.
- [ ] **Minimise the app on the device** for a minute, then bring it back. The device does not show
      "waiting" while away, and the picture returns at once.
- [ ] **Turn the device's screen off** and on. Same.

## Wi-Fi quality

- [ ] **A weak link.** Move the device far from the router, or use a congested network, and watch a
      moving picture for a minute. The picture may soften but must not lag further and further
      behind, and it recovers when the link improves.
- [ ] **Long idle.** Leave a stream with the device minimised for ten minutes. The computer's CPU
      and GPU use drop, and coming back restores the picture.

## Pairing

- [ ] **Pair a new computer.** Both screens show the same six digits. The dialog on the device closes
      by itself and the screen says who was paired.
- [ ] **A wrong code.** Answer "They're different" on one side. Pairing fails and says so in the dialog.
- [ ] **Forget** from either side. On the computer it is at the bottom of the options button, in red, and asks to confirm; it is not offered while the device streams. The other side stops trusting it, and pairing works again.
- [ ] **Reinstall the app** on the device. The computer offers to replace the old pairing.

## Sound, microphone and typing

- [ ] **Sound on the device** plays the computer's sound, and its volume is its own.
- [ ] **Microphone** records only while it is on, and stopping a stream does not wait for it.
- [ ] **Typing** from the device's keyboard works, accents and shortcuts included.

## Camera

- [ ] **Off by default.** With the option off the device never asks for the camera and no camera is listed.
- [ ] **Front and back.** Switch **Tablet as a webcam** on: the camera is listed in Firefox and in
      Chrome (Chrome with `chrome://flags/#enable-webrtc-pipewire-camera` on), a call shows the picture at
      1280×720 without bars, and the notification and the "Camera on" tag show on the device.
- [ ] **Switch the camera** in the options while it films: the picture changes and the call keeps it.
- [ ] **Rotate the device**: the picture stays upright. **Minimize Nib and lock the screen**: it goes on.
- [ ] **Pull the cable out** and put it back, and start the stream again: the call shows black
      meanwhile and the picture comes back by itself.
- [ ] **Switch it off**, or stop the stream yourself: the notification goes and the camera goes from the list
      at once.
- [ ] **A slow link** (Wi-Fi far from the router): the picture stays in time at a lower quality.

## Clipboard

- [ ] **Off by default**, and with the option off no clipboard dialog appears and nothing is shared.
- [ ] **Computer to device**: text, formatted text and an image copied in the browser paste on the device.
- [ ] **Device to computer**: a text and an image copied on the device, then coming back to Nib, paste on the computer, and a notification names the device.
- [ ] **Last copy wins**: copy different things on the computer and the device in turn; the latest is what both paste.
- [ ] **Second start**: stop the stream and start it again; GNOME does not ask for the clipboard again and it still works.
- [ ] **Link drop**: put Nib in the background and come back; an old copy on the device does not replace a newer one on the computer.
- [ ] **Two devices**: a copy on one reaches the other, and no notification appears unless something is pasted.

## This computer as a display

Needs two GNOME computers on the same network, both with this build, and an H.264 decoder on the
one that shows (`gstreamer1.0-libav` on Ubuntu and Debian).

- [ ] **Off by default.** A fresh install listens on nothing and does not announce itself.
- [ ] **No decoder.** Without a decoder the switch refuses and says why.
- [ ] **Pair.** On the display, press Pair; on the other, press Pair next to it (it has a computer icon and no camera or microphone options). The same six digits show on both, and "They're different" pairs nobody.
- [ ] **Stream.** Start it from the other computer: a full-screen window shows its extra screen. Esc and F11 leave and enter full screen; closing the window ends the stream.
- [ ] **Pointer.** The trackpad moves the sharing computer's pointer as a mouse does, across its screens, and the pointer of this computer stays still and out of sight. The left, middle and right buttons and scrolling work. F8 switches to pointing at a place on the picture and back. Over X11 it points at a place only.
- [ ] **Pointer and keys.** Moving the mouse moves the pointer over there, the left button clicks and drags, and typing (accents, Shift, arrows, Backspace) types there.
- [ ] **Sound.** With sound on in the options of the other computer, its sound plays here, and stopping the stream silences it.
- [ ] **Clipboard.** With the clipboard on over there, a text copied on each side pastes on the other, and does not bounce back.
- [ ] **Busy.** A third computer is told the display is busy while one streams.
- [ ] **Forget** from the display's list: the other stops being served; pairing works again.
- [ ] **CPU.** Note the CPU use of the display at its full resolution (decoding is in software).

## Hardware

Video encoders behave differently, so try the encoder log line at the start of a stream on
whichever of these you have, and note which were tried:

- [ ] NVIDIA (NVENC)
- [ ] Intel (VA-API / QSV)
- [ ] AMD (VA-API)
- [ ] Software fallback (x264 or openh264)

## Packaging

- [ ] **Both architectures** are in the release: `nib_*_amd64.deb`, `nib_*_arm64.deb`, `nib-*.x86_64.rpm` and
      `nib-*.aarch64.rpm`, and the apt index lists `amd64 arm64`.
- [ ] **Fresh install** of the `.deb` on a clean machine from the apt repository. Unplug and plug
      the device once: it is recognised.
- [ ] **The dnf repository** on a clean Fedora: `nib.repo` downloads, `sudo dnf install nib` asks to
      confirm the key, pulls its dependencies in and installs. Nib starts, and a device plugged in
      afterwards is recognised. The `.rpm` on the release page installs with `dnf install ./nib-*.rpm`.
- [ ] **Upgrade** from the previous version keeps the paired devices and the permission the
      portal remembered.
- [ ] **The Android app** installs over the previous version without losing its pairings.
- [ ] **The website's changelog** shows the new release once the site is published.
- [ ] **The checksums.** After the release workflow, `SHA256SUMS` is on the release page and `sha256sum -c --ignore-missing SHA256SUMS` passes on the downloaded files.
