//! Parsing helpers for `#tags`, `[[wiki-links]]`, preview preprocessing, and snippets.

use std::collections::BTreeSet;
use std::time::SystemTime;

/// A `[[Target]]` or `[[Target|Alias]]` link found in a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WikiLink {
    pub target: String,
    pub label: String,
}

pub const NOTE_URL_PREFIX: &str = "nvrune://note/";

/// Extract sorted, deduplicated lowercase tags from YAML frontmatter and inline `#tag` tokens.
pub fn extract_tags(content: &str) -> Vec<String> {
    let mut tags = BTreeSet::new();
    let body = strip_frontmatter_and_collect_tags(content, &mut tags);

    let mut in_fence = false;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        collect_inline_tags(line, &mut tags);
    }

    tags.into_iter().collect()
}

fn strip_frontmatter_and_collect_tags<'a>(content: &'a str, tags: &mut BTreeSet<String>) -> &'a str {
    let Some(rest) = content.strip_prefix("---\n").or_else(|| content.strip_prefix("---\r\n")) else {
        return content;
    };
    let mut offset = 0;
    let mut in_tag_list = false;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim();
        offset += line.len();
        if trimmed == "---" || trimmed == "..." {
            return &rest[offset..];
        }
        if let Some(after) = trimmed.strip_prefix("tags:") {
            let after = after.trim();
            if after.is_empty() {
                in_tag_list = true;
            } else {
                in_tag_list = false;
                let inner = after.trim_start_matches('[').trim_end_matches(']');
                for part in inner.split(',') {
                    if let Some(tag) = normalize_tag(part) {
                        tags.insert(tag);
                    }
                }
            }
        } else if in_tag_list {
            if let Some(item) = trimmed.strip_prefix('-') {
                if let Some(tag) = normalize_tag(item) {
                    tags.insert(tag);
                }
            } else if !trimmed.is_empty() {
                in_tag_list = false;
            }
        }
    }
    content
}

fn normalize_tag(raw: &str) -> Option<String> {
    let cleaned = raw
        .trim()
        .trim_matches(|c| matches!(c, '"' | '\'' | '#'))
        .trim();
    if cleaned.is_empty() {
        return None;
    }
    let first = cleaned.chars().next()?;
    if !first.is_alphabetic() {
        return None;
    }
    if cleaned.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/')) {
        Some(cleaned.to_ascii_lowercase())
    } else {
        None
    }
}

fn collect_inline_tags(line: &str, tags: &mut BTreeSet<String>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_code = false;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_code = !in_code;
            i += 1;
            continue;
        }
        if !in_code && bytes[i] == b'#' {
            let boundary = i == 0 || bytes[i - 1].is_ascii_whitespace() || matches!(bytes[i - 1], b'(' | b'[' | b',');
            if boundary {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() {
                    let b = bytes[end];
                    if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'/') {
                        end += 1;
                    } else {
                        break;
                    }
                }
                if end > start {
                    let candidate = &line[start..end];
                    if let Some(tag) = normalize_tag(candidate) {
                        tags.insert(tag);
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
}

/// Extract unique `[[wiki-links]]` in order of appearance, skipping fenced code blocks.
pub fn extract_wiki_links(content: &str) -> Vec<WikiLink> {
    let mut out: Vec<WikiLink> = Vec::new();
    let mut in_fence = false;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let mut rest = line;
        while let Some(open) = rest.find("[[") {
            let after_open = &rest[open + 2..];
            let Some(close) = after_open.find("]]") else {
                break;
            };
            let inside = after_open[..close].trim();
            if !inside.is_empty() && !inside.contains('\n') {
                let (target, label) = match inside.split_once('|') {
                    Some((t, l)) => (t.trim(), l.trim()),
                    None => (inside, inside),
                };
                if !target.is_empty()
                    && !out.iter().any(|w| w.target.eq_ignore_ascii_case(target))
                {
                    out.push(WikiLink {
                        target: target.to_owned(),
                        label: if label.is_empty() { target.to_owned() } else { label.to_owned() },
                    });
                }
            }
            rest = &after_open[close + 2..];
        }
    }
    out
}

/// Convert `[[Target]]` and `[[Target|Label]]` into clickable Markdown links targeting
/// `nvrune://note/<encoded>` for rendered preview mode.
pub fn preprocess_wiki_links_for_preview(content: &str) -> String {
    let mut out = String::with_capacity(content.len() + 32);
    let mut in_fence = false;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            out.push_str(line);
            continue;
        }
        if in_fence || !line.contains("[[") {
            out.push_str(line);
            continue;
        }
        let mut rest = line;
        while let Some(open) = rest.find("[[") {
            out.push_str(&rest[..open]);
            let after_open = &rest[open + 2..];
            let Some(close) = after_open.find("]]") else {
                out.push_str("[[");
                rest = after_open;
                break;
            };
            let inside = after_open[..close].trim();
            if inside.is_empty() {
                out.push_str("[[]]");
            } else {
                let (target, label) = match inside.split_once('|') {
                    Some((t, l)) => (t.trim(), l.trim()),
                    None => (inside, inside),
                };
                let display = if label.is_empty() { target } else { label };
                out.push('[');
                out.push_str(display);
                out.push_str("](");
                out.push_str(NOTE_URL_PREFIX);
                out.push_str(&percent_encode(target));
                out.push(')');
            }
            rest = &after_open[close + 2..];
        }
        out.push_str(rest);
    }
    out
}

/// Decode a `nvrune://note/<encoded>` URL back into the target note title.
pub fn decode_note_url(url: &str) -> Option<String> {
    let encoded = url.strip_prefix(NOTE_URL_PREFIX)?;
    Some(percent_decode(encoded))
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            let hi = b >> 4;
            let lo = b & 0x0f;
            out.push(hex_digit(hi));
            out.push(hex_digit(lo));
        }
    }
    out
}

fn hex_digit(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        _ => (b'A' + (n - 10)) as char,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (from_hex(bytes[i + 1]), from_hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn from_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Extract a concise single-line preview snippet from a note body, skipping a leading
/// Markdown heading that merely repeats `title`.
pub fn snippet(content: &str, title: &str) -> String {
    let mut dummy = BTreeSet::new();
    let body = strip_frontmatter_and_collect_tags(content, &mut dummy);
    for line in body.lines() {
        let raw = line.trim();
        let trimmed = raw
            .trim_start_matches('#')
            .trim_start_matches(['-', '*', '>'])
            .trim();
        if trimmed.is_empty() || trimmed.starts_with("```") || trimmed.starts_with("---") {
            continue;
        }
        if raw.starts_with('#') && trimmed.eq_ignore_ascii_case(title.trim()) {
            continue;
        }
        let cleaned = trimmed.replace("[[", "").replace("]]", "");
        if cleaned.chars().count() > 110 {
            let short: String = cleaned.chars().take(109).collect();
            return format!("{short}…");
        }
        return cleaned;
    }
    "Empty note".to_owned()
}

/// Format a modification time relative to now (`just now`, `4m ago`, `2h ago`, `3d ago`).
pub fn format_relative_time(modified: SystemTime) -> String {
    let Ok(elapsed) = SystemTime::now().duration_since(modified) else {
        return "just now".to_owned();
    };
    let secs = elapsed.as_secs();
    if secs < 60 {
        "just now".to_owned()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else if secs < 86_400 * 14 {
        format!("{}d ago", secs / 86_400)
    } else if secs < 86_400 * 60 {
        format!("{}w ago", secs / (86_400 * 7))
    } else {
        format!("{}mo ago", secs / (86_400 * 30))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_inline_and_frontmatter_tags_ignoring_headings_and_code() {
        let md = "\
---
tags: [Work, rust-lang]
---
# Heading Should Not Be A Tag
Notes on #nvrune and #macOS/ui.
Ignore `#inline-code` and #123.
```rust
// #not-a-tag
```
";
        let tags = extract_tags(md);
        assert_eq!(tags, vec!["macos/ui", "nvrune", "rust-lang", "work"]);
    }

    #[test]
    fn extracts_and_preprocesses_wiki_links() {
        let md = "See [[Keyboard Shortcuts]] and [[Architecture Notes|the architecture]].";
        let links = extract_wiki_links(md);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].target, "Keyboard Shortcuts");
        assert_eq!(links[1].target, "Architecture Notes");
        assert_eq!(links[1].label, "the architecture");

        let rendered = preprocess_wiki_links_for_preview(md);
        assert!(rendered.contains("[Keyboard Shortcuts](nvrune://note/Keyboard%20Shortcuts)"));
        assert!(rendered.contains("[the architecture](nvrune://note/Architecture%20Notes)"));
        assert_eq!(
            decode_note_url("nvrune://note/Keyboard%20Shortcuts").as_deref(),
            Some("Keyboard Shortcuts")
        );
    }
}
