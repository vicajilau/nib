# Using Nib

How to use what Nib does once a device is connected. The [README](../README.md) says what Nib is, how to install it and how to connect a device; [Building & Running](building.md) is for building it yourself.

## Pairing and what it protects

Pairing a device over Wi-Fi is described in the [README](../README.md#over-wi-fi). This is what protects it, and what it allows.

How it is protected:

- Everything goes through TLS 1.3, and each side only trusts the certificate it was paired with. Names and addresses on the network are never trusted.
- The device's private key stays on the device: in the Android Keystore, where it cannot be exported, or in the iOS Keychain, restricted to that device.
- The desktop opens no network port. Only the device listens, and it refuses every computer it was not paired with before any data is exchanged.
- The device is only discoverable while Nib is open on its screen. Pairing needs the device's pairing window to be open, which lasts two minutes, and a code both people confirm.

A pairing lets the computer use the device as a screen and play its sound there, and lets the device send its touch, stylus and keyboard input to the computer. The microphone, the camera and the clipboard are separate: nothing is recorded unless you switch **Tablet as microphone** on in the device's options, and the device asks for permission to record the first time; nothing is filmed unless you switch **Tablet as a webcam** on there, and the device asks for permission to use its camera the first time; nothing is shared from the clipboard unless you switch **Share the clipboard** on there, and GNOME's own dialog says so.

What this does not cover: someone who holds a paired device that is unlocked can use it as paired, and a network that isolates its clients from each other (many guest networks) will keep the two from finding each other. In that case use the cable.

## Options for each device

The display mode (extend or mirror), the sound on the device, the microphone, the camera, the clipboard and reconnecting by itself are chosen for each device, so a tablet and a phone can work differently. The first time you start a device Nib asks about them, with what each one does. Afterwards they are in the options button on the device's row. The sound, the microphone and the camera change at once, even while it streams; the display mode can only be changed with the stream stopped, and the clipboard takes effect the next time you start it.

## Sound, microphone, camera and typing

**Sound.** When a stream starts, a new output with the name of the device appears in Settings → Sound. Choose it there, for all sound or for one app, and it plays on the device. Switch **Sound on the tablet** off in the device's options to leave it out. It needs PipeWire, which current GNOME desktops already use.

**Typing.** Tap the keyboard button at the top left of the device's screen to bring up its keyboard, and what you type appears on the computer. The button below it shows or hides the extra keys bar, and the choice is remembered. Tap a modifier such as Ctrl and then a key to send a shortcut like Ctrl+C. A keyboard attached to the device works as well, with its shortcuts, arrows and function keys. Typing needs its own permission: the first time, GNOME shows two prompts when a stream starts, one for the screen and one for the keyboard.

**Microphone.** Switch **Tablet as microphone** on in the device's options and the tablet shows up as an input in Settings → Sound. The first time, the device asks for permission to record; until you grant it nothing is sent. While the microphone is being sent, a red "Microphone on" tag shows on the device's screen. Switching the option off, or stopping the stream, ends the recording at once. Android only lets an app record while it is in front, so keep Nib open on the device.

**Camera.** Switch **Tablet as a webcam** on in the device's options, choose the front or the back camera, and the device shows up as a camera named after it in the programs that list cameras. The first time, the device asks for permission to use its camera and, on recent Android, to show a notification; until you grant them nothing is sent. While it films, the device shows a notification and a "Camera on" tag, and it keeps filming with Nib minimized or the screen locked, because Android only lets a foreground service do that; switching the option off, or stopping the stream, ends it at once, and the camera goes from the computer. A program that was using it keeps its last picture, and when you switch the camera on again you choose it again in that program (a video call, for instance: pick the camera in its settings). Changing the camera while it films makes the device connect again to the other one. The picture is always 1280×720 at 30 fps, with black bars if the camera's own shape differs, and the computer asks the device for less video when the link cannot carry it. If the stream ends on its own (a cable pulled out, the link dropping) the camera stays for a minute showing black, and the picture goes on by itself when the device comes back, so a call does not lose it; a stream you stop yourself takes the camera with it at once. While the camera is on, some devices cannot use their camera for anything else: a phone's face unlock, for instance, will not work until you switch it off.

The camera is a PipeWire camera, which programs that support PipeWire cameras list next to the real ones. Chrome and Chromium need you to turn on `chrome://flags/#enable-webrtc-pipewire-camera` and restart them first; it has been tried with Chrome and Google Meet, and other programs may differ. A program that only reads `/dev/video*` does not see it. Decoding needs an H.264 decoder: the `.deb` recommends `gstreamer1.0-libav`, and on Fedora install the OpenH264 one.

**Clipboard.** Switch **Share the clipboard** on in the device's options and the computer and every connected device share one clipboard: the last thing copied anywhere is what all of them paste. It carries plain text, formatted text and PNG images up to 16 MB, and nothing else. It takes effect the next time you start a stream, because GNOME has to be asked for it before the screen-sharing session begins: the first time its dialog shows **Allow Clipboard Access**, and a permission remembered without it does not carry it, so Nib remembers the one with the clipboard apart. Whenever something copied on a device is pasted on the computer, a notification says which device it came from. Android and iOS only let the app in front read the clipboard, so keep Nib open on the device: what you copied elsewhere is sent when you come back to it, and iOS asks you to allow pasting from other apps. It is off by default, and what is copied is never written to disk.

## Locking, sleeping and permissions

GNOME closes the screen-sharing session when the screen locks, and a suspend breaks the link to the device, so the stream ends. Nib notices that this was the lock or the sleep and not you, and starts the stream again once you are back and the device is reachable, without new prompts. If you stop the stream yourself, from Nib or from GNOME's screen-sharing indicator, it stays stopped.

A Wi-Fi link can also drop on its own, for instance when the app on an iPhone goes to the background, and a cable can be pulled out. With "Reconnect by itself" on in the device's options, which is the default, Nib keeps the virtual monitor for up to a minute and puts a new link on it when the device is back, so the windows stay where they are and the video continues. If the device takes longer, or its screen changed size meanwhile, Nib starts the stream again, which moves the windows, and gives up after ten minutes. With a cable the stream is made again from scratch, which moves the windows, and it starts by itself once the device is plugged back in, up to ten minutes later. Turn it off to have to start it yourself. A stream you stop, or stop from GNOME's screen-sharing control, is never restarted.

Windows that were on the tablet's screen are moved to the main screen by GNOME while you are away, and Nib cannot move them back.

The permissions GNOME asks for are remembered in `~/.config/nib/portal-tokens`, a file only your user can read. Delete it to be asked again.

## If something goes wrong

Choose **Diagnostics** in the main menu: it shows the versions, the desktop, the video encoder, how the video is doing (frames sent and dropped, bitrate), what is connected and the recent log, so you can read it and copy it into an [issue](https://github.com/vicajilau/nib/issues). Serial numbers and fingerprints are shortened, and Nib sends nothing anywhere.

## One row per device

A device that can be reached in more than one way (the USB cable and Wi-Fi) appears as a single row. The row always shows how it is connected, and when there is more than one way, that label is a menu: pick another and Nib remembers the choice for that device. The choice can be changed while nothing is streaming.

Without a choice, Nib suggests the first way that is ready, in this order: USB cable, then Wi-Fi. The suggestion is marked **Recommended** in the menu.

To tell that a cable and a Wi-Fi entry are the same device, Nib learns it the first time you stream to the device over the cable. Until then the device shows up once for each way.

## Several devices at once

Several tablets and phones can be connected at the same time, each with its own options. Nib tells tablets from phones (and shows the right icon) from the name and screen size the app reports. The ports each one uses are in [the architecture notes](architecture.md).

## Saving power

When a device's screen is off, or another app is in front, for more than five seconds, the computer stops capturing and encoding video, and starts again when the screen is back. Sound, microphone and typing keep working meanwhile.

## Touch and stylus

The device is a real multitouch screen to the desktop, so GNOME's own touch handling applies. Multi-finger gestures depend on the device, since many Android tablets keep three-finger swipes for themselves. The stylus acts as a precise pointer; pressure and tilt are not forwarded.

## Starting with your session

In the main window, under "Startup", **Start Nib when I log in** makes Nib start by itself every time you log in to GNOME. It is off until you turn it on. Below it, **Open the window when it starts** chooses whether the window opens or Nib waits in the top bar until you open it from its icon. If your desktop shows no top bar icons, the window always opens, since it would be the only sign that Nib is running.

What the switches do is write a small file, `~/.config/autostart/dev.victorcarreras.Nib.desktop`, and read it back, so deleting that file by hand turns the first switch off.

