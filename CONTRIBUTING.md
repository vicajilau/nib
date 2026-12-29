# Contributing to Nib

Thanks for considering a contribution. Nib is a small project with two codebases in one repo —
a Rust/GTK4 host app and a Flutter client — so a few conventions keep them consistent.

## Getting set up

Follow [Building & Running](README.md#building--running) in the README for prerequisites and how
to run the host app (`cargo run`) and client app (`flutter run`).
The host logs at `info`; `RUST_LOG=nib=debug cargo run` shows more of what it does.

## Where things live

[docs/architecture.md](docs/architecture.md) explains how the pieces fit together, and
[docs/protocol.md](docs/protocol.md) says what the computer and the device send each other.
Both must stay true when you change the code they describe. In short:

- `src/daemon/` — the streaming. `mod.rs` orchestrates one device's stream (`NibDaemon`);
  `link/`, `mux/`, `usb_transport/`, `usbmuxd.rs` and `wifi/` carry it to the device;
  `virtual_monitor/`, `eis.rs`, `keyboard.rs` and `screencast/` are the display, the input
  and the video; `channels/`, `audio.rs`, `mic.rs`, `camera/` and `clipboard/` are the
  sound, the microphone, the camera and the clipboard; `hold.rs`, `reconnect/`, `presence/` and `monitor_layout/`
  keep it going through interruptions.
- `src/ui/` — GTK4/Libadwaita: the main window and its device list (`status_page/`).
- `nib-core/` — the protocol and the secure link, with nothing of the desktop in it: the
  multiplexer, TLS and pairing, finding peers on the network, and the messages of the channels.
  The host and the receiver both use it.
- `src/receiver/` — this computer as the display of another one: it receives and decodes the
  video, and sends back the input, the sound and the clipboard. The viewer window is
  `src/ui/receiving.rs`, and `src/ui/pointer_lock.rs` holds the pointer over it on Wayland.
  See `docs/linux-client.md`.
- `src/i18n/` — the app's translations, one file per language, looked up with `tr(key)`; see
  `src/i18n.rs` for why this exists instead of gettext. A new string goes in all of them.
- `nib_client/` — the Flutter app (`lib/`) and its native halves, which mirror each other:
  `android/app/src/main/kotlin/dev/victorcarreras/nib/` and `ios/Runner/Nib/`. A change to what
  goes over the link usually touches the Rust, the Kotlin and the Swift.
- `test-vectors/` — messages with the exact bytes they must have (pairing codes, input packets,
  clipboard messages). The Rust, Kotlin, Swift and Dart tests all read the same file, so a change
  to the protocol on one side fails the tests of the others until they agree.
- `site-src/`, `site/` — the website, built in every language by `scripts/build-site.py`.
- `data/` — the desktop entry, the metainfo with the release notes, the icons and the screenshot.

## Conventions

- **Errors**: daemon-side fallible functions return `Result<_, daemon::DaemonError>` (see
  `src/daemon/error.rs`), not `String`. Prefer `?` with `DaemonError`'s `From` impls
  (`ashpd::Error`, `std::io::Error`) over hand-rolled `.map_err(|e| e.to_string())`.
  If you need to detect a specific failure (e.g. a cancelled portal request), add a method like
  `DaemonError::is_cancelled()` rather than matching on the message string.
- **Panics**: avoid `.unwrap()`/`.expect()`/`panic!()` on anything reachable at runtime (portal
  calls, D-Bus replies, GStreamer state changes, mutex locks). It's fine in `main()`-time setup
  that truly can't recover, and in `#[cfg(test)]` code.
- **Language style guides come first**: where an official guide says how something is done
  (Effective Dart, the Kotlin coding conventions, the Swift API Design Guidelines, the Rust API
  Guidelines), follow it over a habit of ours. For instance, functions that belong to no type are
  top-level functions in Dart and Rust, not static methods of a class that is never instantiated.
- **One public type per file**: each public class, struct, interface, protocol or enum lives in
  its own file named after it (`ClipItem.kt`, `pair_control.dart`, `Computer.swift`). The
  exceptions are a widget with its `State` class, and private helper types, which stay next to
  the code that uses them. Split a file that grows a second public type. In Rust, a module that
  holds several becomes a directory: `mod.rs` keeps the module's main type and re-exports the
  others, so the paths used elsewhere do not change.
- **Interfaces and enums**: document the type, and every method of an interface and every
  variant of an enum, saying what it means and when it happens. They are the contract between
  parts of the code, so the reader should not have to read the implementations to learn it.
- **Docs**: every `pub` item should have a `///` doc comment explaining *why*, not just *what* —
  run `RUSTFLAGS="-W missing_docs" cargo check` to catch gaps. Comments on tricky bits (portal
  quirks, GStreamer caps negotiation) should explain the constraint that
  forced the code to look the way it does, since that context isn't visible from the diff alone.

## Before opening a PR

CI checks formatting, lints, builds and tests both the host and the client, and that the version
is declared the same everywhere. A separate workflow checks the Rust dependencies for known
vulnerabilities when `Cargo.lock` changes and every Monday; Dependabot proposes the updates.
Run these locally first:

```bash
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test

cd nib_client
dart format .
flutter analyze
flutter test
```

## Making a release

1. `scripts/bump-version.py 0.4.0` changes the version in `Cargo.toml`, `Cargo.lock` and the
   Android app's `pubspec.yaml`, and adds the release to the metainfo with a `TODO` for its notes.
2. Write the notes in the metainfo, from the user's side: what changes for the person using Nib,
   not tests or refactoring. The website's changelog shows them.
3. Open a pull request, and once it is merged tag the merge commit `v0.4.0`. CI refuses a tag
   whose declarations disagree or whose notes still say `TODO`.
4. Before tagging, go through [the release checklist](docs/release-checklist.md).

## Security problems

Do not open an issue for a vulnerability: see [the security policy](SECURITY.md).

## Code of Conduct

This project follows the [GNOME Code of Conduct](https://conduct.gnome.org/).
