//! Remembering what the user allowed the portal to do.
//!
//! The portal can hand back a token with the first grant that lets a later session skip its
//! dialog. The tokens are kept in a file only the user can read; deleting the file, or
//! revoking the permission in the system settings, brings the dialogs back.

use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

fn path() -> PathBuf {
    gtk4::glib::user_config_dir()
        .join("nib")
        .join("portal-tokens")
}

fn parse(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .collect()
}

fn render(tokens: &BTreeMap<String, String>) -> String {
    tokens.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
}

fn read() -> BTreeMap<String, String> {
    std::fs::read_to_string(path())
        .map(|text| parse(&text))
        .unwrap_or_default()
}

/// The token remembered for `purpose`, if any.
pub fn load(purpose: &str) -> Option<String> {
    read().remove(purpose)
}

/// Remembers `token` for `purpose`, or forgets what was remembered if there is none.
pub fn save(purpose: &str, token: Option<&str>) {
    let mut tokens = read();
    let changed = match token {
        Some(token) => {
            tokens
                .insert(purpose.to_string(), token.to_string())
                .as_deref()
                != Some(token)
        }
        None => tokens.remove(purpose).is_some(),
    };
    if !changed {
        return;
    }
    let path = path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut file| file.write_all(render(&tokens).as_bytes()));
    if let Err(e) = written {
        tracing::warn!("Could not remember the permission for {purpose}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_survive_being_written_and_read() {
        let mut tokens = BTreeMap::new();
        tokens.insert("keyboard".to_string(), "abc-123".to_string());
        tokens.insert("display-extend".to_string(), "def".to_string());
        assert_eq!(parse(&render(&tokens)), tokens);
    }

    #[test]
    fn lines_without_a_value_are_ignored() {
        let parsed = parse("keyboard=\nnonsense\n=x\ndisplay=ok\n");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed["display"], "ok");
    }
}
