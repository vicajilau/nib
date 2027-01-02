//! Lightweight in-code UI translations, an alternative to gettext.
//!
//! Each language lives in its own module as a table of `(key, text)` pairs. English is the
//! reference: every other table must define every English key (enforced by a test), and a
//! lookup that misses falls back to English.

use gtk4::glib;

mod ar;
mod ca;
mod de;
mod en;
mod es;
mod fr;
mod it;
mod ja;
mod ko;
mod pt;
mod ru;
mod zh;

/// Supported languages: the locale prefix to match, and the strings to use.
const LANGUAGES: &[(&str, &[(&str, &str)])] = &[
    ("ar", ar::STRINGS),
    ("ca", ca::STRINGS),
    ("de", de::STRINGS),
    ("es", es::STRINGS),
    ("fr", fr::STRINGS),
    ("it", it::STRINGS),
    ("ja", ja::STRINGS),
    ("ko", ko::STRINGS),
    ("pt", pt::STRINGS),
    ("ru", ru::STRINGS),
    ("zh", zh::STRINGS),
];

/// Picks the strings for the first of the user's locales that we support, else English.
fn pick(locales: &[impl AsRef<str>]) -> &'static [(&'static str, &'static str)] {
    for locale in locales {
        let locale = locale.as_ref();
        for (prefix, strings) in LANGUAGES {
            let matches = locale
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['_', '-', '.', '@']));
            if matches {
                return strings;
            }
        }
    }
    en::STRINGS
}

fn lookup(strings: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    strings.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// Translates a UI string key into the language of the current system locale.
///
/// Returns an empty string for unknown keys.
pub fn tr(key: &str) -> &'static str {
    let locales: Vec<String> = glib::language_names()
        .iter()
        .map(|l| l.to_string())
        .collect();
    lookup(pick(&locales), key)
        .or_else(|| lookup(en::STRINGS, key))
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_every_key() {
        for (prefix, strings) in LANGUAGES {
            for (key, _) in en::STRINGS {
                let text =
                    lookup(strings, key).unwrap_or_else(|| panic!("{prefix}: missing key {key}"));
                assert!(!text.trim().is_empty(), "{prefix}: empty {key}");
            }
            assert_eq!(strings.len(), en::STRINGS.len(), "{prefix}: extra keys");
        }
    }

    #[test]
    fn forget_title_keeps_its_placeholder() {
        for (prefix, strings) in LANGUAGES {
            let text = lookup(strings, "forget_title").unwrap();
            assert_eq!(text.matches("{}").count(), 1, "{prefix}");
        }
    }

    #[test]
    fn spoken_names_keep_their_placeholders() {
        for (prefix, strings) in LANGUAGES {
            for key in [
                "a11y_forget",
                "a11y_replace",
                "a11y_start",
                "a11y_stop",
                "a11y_pair",
                "a11y_selected",
            ] {
                let text = lookup(strings, key).unwrap();
                assert_eq!(text.matches("{}").count(), 1, "{prefix}: {key}");
            }
            let ports = lookup(strings, "ports_in_use").unwrap();
            assert!(
                ports.contains("{video}") && ports.contains("{input}"),
                "{prefix}"
            );
        }
    }

    #[test]
    fn every_startup_text_is_there_and_is_not_the_key() {
        for (prefix, strings) in LANGUAGES {
            for key in [
                "startup_group_title",
                "settings_tab_display",
                "settings_tab_touch",
                "startup_login_title",
                "startup_login_subtitle",
                "startup_window_title",
                "startup_window_subtitle",
                "startup_no_tray",
                "startup_failed",
            ] {
                let text = lookup(strings, key).unwrap();
                assert_ne!(text, key, "{prefix}: {key}");
            }
        }
    }

    #[test]
    fn markup_titles_are_valid_markup() {
        // GTK parses this title as Pango markup, so a bare ampersand would break it.
        for (prefix, strings) in LANGUAGES {
            let text = lookup(strings, "gestures_group_title").unwrap();
            assert!(!text.replace("&amp;", "").contains('&'), "{prefix}");
        }
    }

    fn quit_for(locales: &[&str]) -> &'static str {
        lookup(pick(locales), "tray_quit").unwrap()
    }

    #[test]
    fn picks_the_first_supported_locale() {
        assert_eq!(quit_for(&["fr_FR.UTF-8", "es"]), "Quitter");
        assert_eq!(quit_for(&["pt_BR"]), "Sair");
        assert_eq!(quit_for(&["zh-Hans"]), "退出");
        assert_eq!(quit_for(&["C", "en_US"]), "Quit");
        // A prefix must be a whole language code, not just the start of another one.
        assert_eq!(quit_for(&["esperanto"]), "Quit");
    }

    #[test]
    fn unknown_key_is_empty() {
        assert_eq!(tr("no_such_key"), "");
    }
}
