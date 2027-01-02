//! Starting Nib when the user logs in, which GNOME does for every `.desktop` file in
//! `~/.config/autostart`. That file is the only record: the switches in the window read it and
//! write it, so that what they show is never out of step with what the desktop will do, even if
//! the user deletes the file by hand.
//!
//! Whether the window opens is kept in the command the file runs: `--background` starts Nib with
//! its window hidden, in the top bar.

use gtk4::glib;
use std::io;
use std::path::{Path, PathBuf};

const FILE_NAME: &str = "dev.victorcarreras.Nib.desktop";
const GROUP: &str = "Desktop Entry";

/// The option that starts Nib without showing its window.
pub const BACKGROUND_FLAG: &str = "--background";

/// What the user has chosen for the start of the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Startup {
    /// Whether Nib starts when the user logs in.
    pub enabled: bool,
    /// Whether its window opens when it does. Only means something when `enabled`.
    pub shows_window: bool,
}

/// Where the desktop looks for what to start.
fn directory() -> PathBuf {
    glib::user_config_dir().join("autostart")
}

/// What the file says now.
pub fn current() -> Startup {
    current_in(&directory())
}

/// Makes the file say this: removed when Nib is not to start, and otherwise naming the running
/// program, so that it keeps working wherever it is installed.
pub fn apply(enabled: bool, shows_window: bool) -> io::Result<()> {
    apply_in(
        &directory(),
        &std::env::current_exe()?,
        enabled,
        shows_window,
    )
}

/// Whether the command line asks for Nib to start without its window.
pub fn wants_background(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().any(|arg| arg == BACKGROUND_FLAG)
}

fn current_in(dir: &Path) -> Startup {
    let off = Startup {
        enabled: false,
        shows_window: true,
    };
    let file = glib::KeyFile::new();
    if file
        .load_from_file(dir.join(FILE_NAME), glib::KeyFileFlags::NONE)
        .is_err()
    {
        return off;
    }
    // The two keys a desktop looks at to skip an entry it has been told not to start.
    let hidden = file.boolean(GROUP, "Hidden").unwrap_or(false);
    let disabled = !file
        .boolean(GROUP, "X-GNOME-Autostart-enabled")
        .unwrap_or(true);
    if hidden || disabled {
        return off;
    }
    let background = file
        .string(GROUP, "Exec")
        .map(|exec| wants_background(exec.split_whitespace().map(str::to_string)))
        .unwrap_or(false);
    Startup {
        enabled: true,
        shows_window: !background,
    }
}

fn apply_in(dir: &Path, exe: &Path, enabled: bool, shows_window: bool) -> io::Result<()> {
    let path = dir.join(FILE_NAME);
    if !enabled {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(path, entry(exe, shows_window))
}

/// The file's text.
fn entry(exe: &Path, shows_window: bool) -> String {
    let flag = if shows_window {
        String::new()
    } else {
        format!(" {BACKGROUND_FLAG}")
    };
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Nib\n\
         Icon=dev.victorcarreras.Nib\n\
         Exec={}{flag}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n\
         # Gives the top bar time to be ready, so that Nib's icon finds it.\n\
         X-GNOME-Autostart-Delay=5\n",
        quote(&exe.to_string_lossy())
    )
}

/// A program path as the Exec key of a desktop file takes it: in double quotes, with the
/// characters that are special inside them escaped, and `%` doubled since it starts a field code.
fn quote(path: &str) -> String {
    let mut out = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nib-autostart-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    const EXE: &str = "/usr/bin/nib";

    #[test]
    fn without_the_file_nib_does_not_start() {
        let d = dir("none");
        assert_eq!(
            current_in(&d),
            Startup {
                enabled: false,
                shows_window: true
            }
        );
    }

    #[test]
    fn it_starts_with_the_window_or_in_the_background() {
        let d = dir("both");
        apply_in(&d, Path::new(EXE), true, true).unwrap();
        assert_eq!(
            current_in(&d),
            Startup {
                enabled: true,
                shows_window: true
            }
        );
        apply_in(&d, Path::new(EXE), true, false).unwrap();
        assert_eq!(
            current_in(&d),
            Startup {
                enabled: true,
                shows_window: false
            }
        );
        let text = std::fs::read_to_string(d.join(FILE_NAME)).unwrap();
        assert!(text.contains("Exec=\"/usr/bin/nib\" --background\n"));
    }

    #[test]
    fn turning_it_off_removes_the_file_and_can_be_repeated() {
        let d = dir("off");
        apply_in(&d, Path::new(EXE), true, false).unwrap();
        apply_in(&d, Path::new(EXE), false, false).unwrap();
        assert!(!d.join(FILE_NAME).exists());
        apply_in(&d, Path::new(EXE), false, false).unwrap();
        assert!(!current_in(&d).enabled);
    }

    #[test]
    fn a_file_the_desktop_would_skip_is_off() {
        let d = dir("skipped");
        std::fs::create_dir_all(&d).unwrap();
        for extra in ["Hidden=true", "X-GNOME-Autostart-enabled=false"] {
            std::fs::write(
                d.join(FILE_NAME),
                format!("[Desktop Entry]\nType=Application\nExec=nib\n{extra}\n"),
            )
            .unwrap();
            assert!(!current_in(&d).enabled, "{extra}");
        }
    }

    #[test]
    fn a_path_with_spaces_and_symbols_is_quoted_for_the_desktop() {
        assert_eq!(quote("/opt/my apps/nib"), "\"/opt/my apps/nib\"");
        assert_eq!(quote("/a\"b$c`d\\e%f"), "\"/a\\\"b\\$c\\`d\\\\e%%f\"");
    }

    #[test]
    fn a_broken_file_is_off_and_not_a_crash() {
        let d = dir("broken");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(FILE_NAME), "not a desktop file\n\u{0}").unwrap();
        assert!(!current_in(&d).enabled);
    }

    #[test]
    fn the_flag_is_found_among_the_arguments() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(wants_background(args(&["nib", "--background"])));
        assert!(!wants_background(args(&["nib"])));
        assert!(!wants_background(args(&["nib", "--background-x"])));
    }
}
