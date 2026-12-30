# Security policy

## Reporting a vulnerability

Please report it privately, not in a public issue or pull request:

**[Report a vulnerability](https://github.com/vicajilau/nib/security/advisories/new)**
(the *Security* tab of the repository, then *Report a vulnerability*).

Only the maintainer can see the report. Include what you can of:

- the version of Nib and of the device's app, and the distribution and desktop you run it on;
- whether the device was connected by USB, over Wi-Fi, or through the cable with `usbmuxd`;
- the steps to reproduce it, and what an attacker gains from it.

Nib is maintained by one person, so there is no fixed response time. Reports are read and
answered as soon as possible, and a confirmed problem is fixed in a new release and credited to
whoever found it, unless they prefer not to be named. Please give a reasonable time to fix it
before talking about it in public.

## Supported versions

Only the latest release gets security fixes. Nib is distributed as a `.deb` (and the Android
app from the same release), so updating to the newest one is the way to receive them.

## What is in scope

How Nib is meant to protect the user is described in the
[Using Nib](docs/usage.md#pairing-and-what-it-protects) and in [the architecture notes](docs/architecture.md)
("Who trusts whom" and "Why a token"), and the exact bytes in [the protocol](docs/protocol.md).
A report is welcome when it breaks one of these:

- a computer or a program that was not paired gets video, sound, input or the clipboard of a
  device, or can make the computer do something, over Wi-Fi, USB or the cable;
- pairing can be completed, or a pairing kept, without both people confirming the code;
- another program on the same computer reaches the streams on the loopback ports without the
  stream's token;
- data coming from the network or the device (frames, camera frames, packets, clipboard, pairing messages)
  crashes the program, uses memory without limit or runs code;
- the clipboard, the microphone or the camera is shared when the user has not switched it on;
- the packages or the apt repository can be tampered with without the signature showing it.

## What is not

- Someone who already holds a paired device that is unlocked, or who has control of the
  computer's user account or of `root`: they can use what the pairing allows. That includes
  typing and, from a computer that shows the picture, moving the pointer over the whole desktop
  (see "What a pairing allows" in [the architecture notes](docs/architecture.md)).
- A network that stops devices from finding each other, which is not a security issue.
- Problems in GNOME, the portals, PipeWire, GStreamer or another dependency that Nib only uses.
  Please report them to that project, and tell Nib too if its use of them makes things worse;
  the dependency is updated as soon as there is a fix. Known vulnerabilities in the Rust
  dependencies are checked on every change to `Cargo.lock` and every Monday, and Dependabot
  proposes the updates.
