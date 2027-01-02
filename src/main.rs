//! Nib streams an Android device's display to the desktop as a GNOME virtual monitor (or
//! mirrors an existing one), over PipeWire/GStreamer for video and a binary TCP protocol for
//! touch/stylus input, both carried over the USB accessory link or an encrypted Wi-Fi one. See `daemon` for the streaming
//! pipeline and `ui`/`window` for the GTK4/Libadwaita front end.

mod application;
mod autostart;
mod config;
mod daemon;
mod diagnostics;
mod i18n;
mod indicator;
mod receiver;
mod settings;
mod ui;
mod window;

use application::NibApplication;
use gtk4::prelude::ApplicationExtManual;

/// Main entry point for the Nib host application.
///
/// Initializes logging, instantiates the GTK4/Libadwaita application, and executes the event
/// loop. UI string translation is handled by `crate::i18n`, not gettext (see its doc comment).
fn main() -> glib::ExitCode {
    // Logging shows what happened at `info` and above; `RUST_LOG=nib=debug` asks for more.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(diagnostics::Tee)
        .init();

    tracing::info!("Starting Nib v{}", config::VERSION);

    let app = NibApplication::new();
    app.run()
}
