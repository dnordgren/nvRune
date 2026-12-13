//! Minimal persisted configuration in `~/Library/Application Support/nvRune/config.json`.

use std::fs;
use std::path::{Path, PathBuf};

fn config_path() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("nvRune")
            .join("config.json"),
    )
}

/// Load the previously chosen notes directory, if saved and still present on disk.
pub fn load_notes_dir() -> Option<PathBuf> {
    let path = config_path()?;
    load_notes_dir_from(&path)
}

/// Save the chosen notes directory so future launches open it automatically.
pub fn save_notes_dir(dir: &Path) {
    #[cfg(not(test))]
    if let Some(path) = config_path() {
        let _ = save_notes_dir_to(&path, dir);
    }
    #[cfg(test)]
    let _ = dir;
}

fn load_notes_dir_from(config_file: &Path) -> Option<PathBuf> {
    let raw = fs::read_to_string(config_file).ok()?;
    let value = extract_json_string(&raw, "notes_dir")?;
    let dir = PathBuf::from(value);
    dir.is_dir().then_some(dir)
}

fn save_notes_dir_to(config_file: &Path, dir: &Path) -> std::io::Result<()> {
    if let Some(parent) = config_file.parent() {
        fs::create_dir_all(parent)?;
    }
    let escaped = escape_json_string(&dir.to_string_lossy());
    let json = format!("{{\n  \"notes_dir\": \"{escaped}\"\n}}\n");
    fs::write(config_file, json)
}

fn escape_json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    let mut chars = after_colon.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for c in chars {
        if escaped {
            match c {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_notes_dir_in_config_json() {
        let base = std::env::temp_dir().join(format!(
            "nvrune-cfg-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let notes = base.join("My \"Notes\" Folder");
        fs::create_dir_all(&notes).unwrap();
        let cfg = base.join("config.json");

        save_notes_dir_to(&cfg, &notes).unwrap();
        assert_eq!(load_notes_dir_from(&cfg), Some(notes));

        let _ = fs::remove_dir_all(&base);
    }
}
