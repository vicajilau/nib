//! What to send along with a bug report.
//!
//! A person who finds a bug rarely has a terminal open. The recent log is kept in memory, and
//! "Diagnostics" in the menu shows it together with what is usually asked for first (versions,
//! desktop, video encoder, what is connected), to be read and copied. Long identifiers such as
//! device serials and fingerprints are shortened, and nothing is sent anywhere by Nib.

use crate::daemon::sync::lock;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

mod tee;
mod tee_writer;
pub use tee::Tee;
pub use tee_writer::TeeWriter;

/// How many log lines are kept.
const MAX_LINES: usize = 300;

/// The shortest run of hexadecimal digits taken for an identifier to shorten.
const IDENTIFIER_LEN: usize = 12;

static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// The latest account of how the video is doing, and when it was made. The sender gives one
/// every few seconds, so a report that is old means there is no stream.
static VIDEO: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// After this long without a report the video is taken to be stopped.
const VIDEO_STALE: Duration = Duration::from_secs(15);

/// Keeps how the video is doing, to show it in the report.
pub fn note_video(summary: String) {
    *lock(&VIDEO) = Some((Instant::now(), summary));
}

/// The video's line of the report, from the latest account and how long ago it was made.
fn describe_video(last: Option<(Duration, &str)>) -> String {
    match last {
        None => "no video has been sent yet".to_string(),
        Some((age, summary)) if age <= VIDEO_STALE => {
            format!("{summary} ({} s ago)", age.as_secs())
        }
        Some((age, summary)) => format!(
            "no stream now; the last one reported {} s ago: {summary}",
            age.as_secs()
        ),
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
         Video: {video}\n\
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
        video = describe_video(
            lock(&VIDEO)
                .as_ref()
                .map(|(at, summary)| (at.elapsed(), summary.as_str())),
        ),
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

    #[test]
    fn the_video_line_says_how_long_ago_it_was_measured() {
        let line = describe_video(Some((Duration::from_secs(3), "30.0 fps sent")));
        assert_eq!(line, "30.0 fps sent (3 s ago)");
    }

    #[test]
    fn an_old_report_means_there_is_no_stream() {
        let line = describe_video(Some((Duration::from_secs(120), "30.0 fps sent")));
        assert!(line.starts_with("no stream now"), "{line}");
        assert!(
            line.contains("120 s ago") && line.contains("30.0 fps sent"),
            "{line}"
        );
    }

    #[test]
    fn before_any_stream_nothing_is_claimed() {
        assert_eq!(describe_video(None), "no video has been sent yet");
    }
}
