//! What to send along with a bug report.
//!
//! A person who finds a bug rarely has a terminal open. The recent log is kept in memory, and
//! "Diagnostics" in the menu shows it together with what is usually asked for first (versions,
//! desktop, video encoder, what is connected), to be read and copied. Long identifiers such as
//! device serials and fingerprints are shortened, and nothing is sent anywhere by Nib.

use crate::daemon::sync::lock;
use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::Mutex;
use tracing_subscriber::fmt::MakeWriter;

/// How many log lines are kept.
const MAX_LINES: usize = 300;

/// The shortest run of hexadecimal digits taken for an identifier to shorten.
const IDENTIFIER_LEN: usize = 12;

static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// The log's writer: it goes to the terminal as before, and the lines are also kept.
pub struct Tee;

impl<'a> MakeWriter<'a> for Tee {
    type Writer = TeeWriter;

    fn make_writer(&'a self) -> TeeWriter {
        TeeWriter
    }
}

pub struct TeeWriter;

impl Write for TeeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // A closed terminal must not stop the log being kept.
        let _ = io::stderr().write_all(buf);
        remember(&mut lock(&LOG), &String::from_utf8_lossy(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

/// Adds the lines of `text` to `log`, without the colours the terminal gets, dropping the
/// oldest past `MAX_LINES`.
fn remember(log: &mut VecDeque<String>, text: &str) {
    for line in strip_ansi(text).lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        if log.len() == MAX_LINES {
            log.pop_front();
        }
        log.push_back(line.to_string());
    }
}

/// The text without terminal colour sequences (`ESC [ ... letter`).
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The text with every long run of hexadecimal digits (a serial number, a fingerprint, a
/// token) cut to its first four, and the home folder written as `~`.
fn redact(text: &str, home: Option<&str>) -> String {
    let text = match home.filter(|h| h.len() > 1) {
        Some(home) => text.replace(home, "~"),
        None => text.to_string(),
    };
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if run.len() >= IDENTIFIER_LEN {
            out.push_str(&run[..4]);
            out.push('…');
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in text.chars() {
        if c.is_ascii_hexdigit() {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

fn os_name() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .map(|v| v.trim_matches('"').to_string())
        })
        .unwrap_or_else(|| "unknown".into())
}

fn kernel() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unknown".into())
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| "unknown".into())
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

/// How the devices reachable now are counted: by kind, never by name or serial.
fn devices() -> String {
    let keys = crate::daemon::list_devices();
    let count = |wanted: &dyn Fn(&str) -> bool| keys.iter().filter(|k| wanted(k)).count();
    format!(
        "{} by cable, {} paired over Wi-Fi, {} waiting to be paired",
        count(&|k| crate::daemon::Connection::of(k) == crate::daemon::Connection::Usb),
        count(&crate::daemon::wifi::service::is_paired_key),
        count(&crate::daemon::wifi::service::is_pair_key),
    )
}

/// The text to show and copy: what is usually asked for in a bug report, then the recent log.
pub fn report() -> String {
    let _ = gstreamer::init();
    let remembered = |purpose| yes_no(crate::daemon::permission::load(purpose).is_some());
    let home = std::env::var("HOME").ok();
    let log: Vec<String> = lock(&LOG).iter().cloned().collect();
    let text = format!(
        "Nib {version}\n\
         System: {os}, kernel {kernel}\n\
         Session: {session} on {desktop}\n\
         GStreamer: {gst}\n\
         Video encoder: {encoder}\n\
         Display mode: {mode:?}; sound on the device: {speaker}; microphone: {mic}\n\
         Devices: {devices}\n\
         Permission remembered: extend {extend}, mirror {mirror}, keyboard {keyboard}\n\
         \n\
         Recent log:\n\
         {log}\n",
        version = crate::config::VERSION,
        os = os_name(),
        kernel = kernel(),
        session = env("XDG_SESSION_TYPE"),
        desktop = env("XDG_CURRENT_DESKTOP"),
        gst = gstreamer::version_string(),
        encoder = crate::daemon::screencast::ScreencastPipeline::preferred_encoder(),
        mode = crate::settings::load_display_mode(),
        speaker = yes_no(crate::settings::load_speaker()),
        mic = yes_no(crate::settings::load_microphone()),
        devices = devices(),
        extend = remembered("display-extend"),
        mirror = remembered("display-mirror"),
        keyboard = remembered("keyboard"),
        log = log.join("\n"),
    );
    redact(&text, home.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_stripped_from_the_log() {
        assert_eq!(
            strip_ansi("\u{1b}[32m INFO\u{1b}[0m started"),
            " INFO started"
        );
    }

    #[test]
    fn only_the_newest_lines_are_kept() {
        let mut log = VecDeque::new();
        for n in 0..MAX_LINES + 5 {
            remember(&mut log, &format!("line {n}\n"));
        }
        assert_eq!(log.len(), MAX_LINES);
        assert_eq!(log.front().unwrap(), "line 5");
        assert_eq!(log.back().unwrap(), &format!("line {}", MAX_LINES + 4));
    }

    #[test]
    fn blank_lines_are_not_kept() {
        let mut log = VecDeque::new();
        remember(&mut log, "a\n\n  \nb\n");
        assert_eq!(log, ["a", "b"]);
    }

    #[test]
    fn long_identifiers_are_cut() {
        let fingerprint = "5457eaacbf36a6f1".repeat(4);
        let out = redact(&format!("device usb:c10dd0800e5c wifi:{fingerprint}"), None);
        assert_eq!(out, "device usb:c10d… wifi:5457…");
    }

    #[test]
    fn short_hex_and_ordinary_words_are_left_alone() {
        let text = "port 6000 face deadbeef 2026-12-24 decoded";
        assert_eq!(redact(text, None), text);
    }

    #[test]
    fn the_home_folder_is_written_as_a_tilde() {
        let out = redact("saved in /home/someone/.config/nib", Some("/home/someone"));
        assert_eq!(out, "saved in ~/.config/nib");
    }

    #[test]
    fn a_root_home_is_not_replaced_everywhere() {
        let text = "a/b/c";
        assert_eq!(redact(text, Some("/")), text);
    }
}
