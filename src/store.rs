//! Plain-text / Markdown note store, instant search index, auto-save, and FSEvents watcher.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::SystemTime;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use rune_kit::search::Fold;

use crate::markdown::{WikiLink, extract_tags, extract_wiki_links, snippet};

const SUPPORTED_EXTS: &[&str] = &["md", "markdown", "txt"];
const IGNORED_DIRS: &[&str] = &["node_modules", "target"];

#[derive(Clone, Debug)]
pub struct Note {
    /// Stable relative path within the notes directory (e.g. `"work/2026/Plan.md"`).
    pub id: String,
    /// Display title (filename stem).
    pub title: String,
    /// Relative parent subdirectory (e.g. `Some("work/2026")`), or `None` at the root.
    pub rel_dir: Option<String>,
    pub path: PathBuf,
    pub body: String,
    pub tags: Vec<String>,
    pub wiki_links: Vec<WikiLink>,
    pub snippet: String,
    pub modified: SystemTime,
}

impl Note {
    fn from_parts(root: &Path, path: PathBuf, body: String, modified: SystemTime) -> Option<Self> {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let id = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let rel_dir = rel.parent().and_then(|p| {
            let s = p
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            (!s.is_empty()).then_some(s)
        });
        let title = path.file_stem()?.to_string_lossy().into_owned();
        let tags = extract_tags(&body);
        let wiki_links = extract_wiki_links(&body);
        let snippet = snippet(&body, &title);
        Some(Self { id, title, rel_dir, path, body, tags, wiki_links, snippet, modified })
    }

    pub fn word_count(&self) -> usize {
        self.body.split_whitespace().count()
    }
}

pub struct NoteStore {
    pub root: PathBuf,
    pub notes: Vec<Note>,
    /// Tracks recent self-writes by path -> body len & content hash so FSEvents echoes are ignored.
    recent_hashes: HashMap<PathBuf, u64>,
}

impl NoteStore {
    /// Default notes folder: `$NVRU_NOTES_DIR` or `~/Notes`.
    pub fn default_dir() -> PathBuf {
        if let Ok(dir) = std::env::var("NVRU_NOTES_DIR") {
            let trimmed = dir.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join("Notes");
        }
        PathBuf::from("Notes")
    }

    /// Open a notes folder, creating it and seeding starter notes if it is brand-new and empty.
    pub fn open_or_seed(root: PathBuf) -> Self {
        let _ = fs::create_dir_all(&root);
        let mut store = Self::open_existing(root);
        if store.notes.is_empty() {
            store.seed_starter_notes();
        }
        store
    }

    /// Open an existing directory without seeding sample notes.
    pub fn open_existing(root: PathBuf) -> Self {
        let mut store = Self { root, notes: Vec::new(), recent_hashes: HashMap::new() };
        store.reload_from_disk();
        store
    }

    fn seed_starter_notes(&mut self) {
        let samples: &[(&str, &str)] = &[
            (
                "Welcome to nvRune",
                "# Welcome to nvRune\n\n\
A fast, keyboard-first Notational Velocity / nvAlt clone for macOS, built in Rust with **Rune** (native Apple Metal).\n\n\
## How it works\n\
1. **Type in the omnibox** at the top to filter your notes instantaneously.\n\
2. Press **Enter** to jump into the selected note—or create a new note if no title matches.\n\
3. Everything **auto-saves** directly to plain `.md` files in your notes folder and watches for external edits.\n\n\
## Try these links\n\
- Read [[Keyboard Shortcuts]] to fly without touching the mouse.\n\
- Check out [[Markdown Showcase]] and toggle **Preview** (`⌘⇧P`) to see GFM tables, tasks, and syntax-highlighted code.\n\
- Jump to [[Project Ideas]] to see tag filtering in action.\n\n\
#welcome #nvrune #getting-started\n",
            ),
            (
                "Keyboard Shortcuts",
                "# Keyboard Shortcuts\n\n\
| Shortcut | Action |\n\
| --- | --- |\n\
| `⌘L` / `⌘K` | Focus the Search / Create omnibox & select all |\n\
| `Esc` | Return focus to the omnibox |\n\
| `↓` / `↑` (in omnibox) | Move selection through matching notes |\n\
| `Enter` (in omnibox) | Open matched note or create a new note |\n\
| `⌘N` | Create a new note |\n\
| `⌘O` | Choose notes folder |\n\
| `⌘⇧L` | Toggle Vertical Sidebar / Horizontal Top-List layout |\n\
| `⌘⇧P` | Cycle Edit / Split / Preview modes |\n\
| `⌘R` | Rename the selected note |\n\
\n\
Back to [[Welcome to nvRune]].\n\n\
#reference #shortcuts #nvrune\n",
            ),
            (
                "Markdown Showcase",
                "# Markdown Showcase\n\n\
Press **`⌘⇧P`** or click **Split** / **Preview** in the toolbar to see live GPU-rendered Markdown.\n\n\
## Code Highlighting\n\
```rust\n\
fn search_notes(notes: &[Note], query: &str) -> Vec<usize> {\n\
    notes.iter().enumerate()\n\
        .filter(|(_, n)| n.title.to_lowercase().contains(&query.to_lowercase()))\n\
        .map(|(i, _)| i)\n\
        .collect()\n\
}\n\
```\n\n\
## Tasks & Quotes\n\
- [x] Instant search-or-create omnibox\n\
- [x] Toggleable vertical & horizontal split layouts\n\
- [x] Live FSEvents folder sync\n\
- [ ] Write your next big idea\n\n\
> Plain-text files outlive every app.\n\n\
See also [[Welcome to nvRune]] and [[Keyboard Shortcuts]].\n\n\
#markdown #demo #nvrune\n",
            ),
            (
                "Project Ideas",
                "# Project Ideas\n\n\
- Fast local-first note taking with [[Welcome to nvRune|nvRune]]\n\
- Daily journal template with `#journal` tags\n\
- Backlinks panel showing every note that links here\n\n\
#ideas #work\n",
            ),
        ];

        for (title, body) in samples {
            let _ = self.create_note(title, body);
        }
        // Keep "Welcome to nvRune" at the top of the list initially.
        if let Some(pos) = self.notes.iter().position(|n| n.title == "Welcome to nvRune") {
            let note = self.notes.remove(pos);
            self.notes.insert(0, note);
        }
    }

    /// Rescan the notes directory recursively for external edits, additions, or deletions.
    /// Returns `true` if the in-memory list changed.
    pub fn reload_from_disk(&mut self) -> bool {
        if !self.root.is_dir() {
            return false;
        }

        let mut on_disk: Vec<PathBuf> = Vec::new();
        collect_note_files(&self.root, &mut on_disk);

        let mut existing: HashMap<PathBuf, Note> =
            self.notes.drain(..).map(|n| (n.path.clone(), n)).collect();
        let mut changed = false;
        let mut next = Vec::with_capacity(on_disk.len());

        for path in on_disk {
            let Ok(meta) = fs::metadata(&path) else { continue };
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let Ok(body) = fs::read_to_string(&path) else { continue };
            let hash = hash_str(&body);

            if let Some(old) = existing.remove(&path) {
                if old.body != body {
                    changed = true;
                    if let Some(updated) = Note::from_parts(&self.root, path.clone(), body, modified) {
                        self.recent_hashes.insert(path, hash);
                        next.push(updated);
                    }
                } else {
                    next.push(old);
                }
            } else {
                changed = true;
                if let Some(note) = Note::from_parts(&self.root, path.clone(), body, modified) {
                    self.recent_hashes.insert(path, hash);
                    next.push(note);
                }
            }
        }

        if !existing.is_empty() {
            changed = true;
        }

        next.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.title.cmp(&b.title)));
        self.notes = next;
        changed
    }

    /// Filter and rank notes matching `query` (multi-term AND + inline `#tag` filters)
    /// and an optional selected `active_tag` pill.
    pub fn search(&self, query: &str, active_tag: Option<&str>) -> Vec<usize> {
        let fold = Fold::default();
        let mut required_tags: Vec<String> = Vec::new();
        if let Some(tag) = active_tag {
            required_tags.push(tag.to_ascii_lowercase());
        }
        let mut terms: Vec<&str> = Vec::new();
        for token in query.split_whitespace() {
            if let Some(tag) = token.strip_prefix('#') {
                if !tag.is_empty() {
                    required_tags.push(tag.to_ascii_lowercase());
                    continue;
                }
            }
            terms.push(token);
        }

        let full_query = terms.join(" ");
        let mut scored: Vec<(i32, usize)> = Vec::new();

        for (idx, note) in self.notes.iter().enumerate() {
            // Every required #tag must match (prefix match so typing `#sh` matches `#shortcuts`).
            if !required_tags
                .iter()
                .all(|req| note.tags.iter().any(|t| t.starts_with(req)))
            {
                continue;
            }

            if terms.is_empty() {
                scored.push((0, idx));
                continue;
            }

            let mut score = 0i32;
            let mut all_matched = true;

            if !full_query.is_empty() {
                if note.title.eq_ignore_ascii_case(&full_query) {
                    score += 1000;
                } else if note.title.to_ascii_lowercase().starts_with(&full_query.to_ascii_lowercase()) {
                    score += 500;
                } else if fold.contains(&note.title, &full_query) {
                    score += 250;
                }
            }

            for term in &terms {
                let in_title = fold.contains(&note.title, term);
                let in_dir = note.rel_dir.as_deref().is_some_and(|d| fold.contains(d, term));
                let in_tags = note.tags.iter().any(|t| fold.contains(t, term));
                let in_body = fold.contains(&note.body, term);
                if !(in_title || in_dir || in_tags || in_body) {
                    all_matched = false;
                    break;
                }
                if in_title {
                    score += 80;
                }
                if in_dir {
                    score += 50;
                }
                if in_tags {
                    score += 40;
                }
                if in_body {
                    score += 10;
                }
            }

            if all_matched {
                scored.push((score, idx));
            }
        }

        scored.sort_by(|(sa, ia), (sb, ib)| {
            sb.cmp(sa)
                .then_with(|| self.notes[*ib].modified.cmp(&self.notes[*ia].modified))
                .then_with(|| self.notes[*ia].title.cmp(&self.notes[*ib].title))
        });

        scored.into_iter().map(|(_, idx)| idx).collect()
    }

    pub fn find_by_title(&self, title: &str) -> Option<usize> {
        let trimmed = title.trim();
        self.notes.iter().position(|n| n.title.eq_ignore_ascii_case(trimmed))
    }

    pub fn find_by_id(&self, id: &str) -> Option<usize> {
        self.notes.iter().position(|n| n.id == id)
    }

    pub fn create_note(&mut self, raw_title: &str, initial_body: &str) -> io::Result<usize> {
        let clean = sanitize_title(raw_title);
        let title = if clean.is_empty() { "Untitled Note".to_owned() } else { clean };

        // Avoid overwriting an existing file if the exact title exists.
        if let Some(existing) = self.find_by_title(&title) {
            return Ok(existing);
        }

        let _ = fs::create_dir_all(&self.root);
        let filename = format!("{title}.md");
        let path = self.root.join(&filename);
        let body = initial_body.to_owned();
        fs::write(&path, &body)?;
        let modified = SystemTime::now();
        self.recent_hashes.insert(path.clone(), hash_str(&body));

        let note = Note::from_parts(&self.root, path, body, modified)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid note path"))?;
        self.notes.insert(0, note);
        Ok(0)
    }

    pub fn save_note(&mut self, idx: usize, new_body: &str) -> io::Result<()> {
        let Some(note) = self.notes.get_mut(idx) else {
            return Ok(());
        };
        if note.body == new_body {
            return Ok(());
        }
        fs::write(&note.path, new_body)?;
        let modified = SystemTime::now();
        note.body = new_body.to_owned();
        note.tags = extract_tags(new_body);
        note.wiki_links = extract_wiki_links(new_body);
        note.snippet = snippet(new_body, &note.title);
        note.modified = modified;
        self.recent_hashes.insert(note.path.clone(), hash_str(new_body));
        Ok(())
    }

    pub fn rename_note(&mut self, idx: usize, new_raw_title: &str) -> io::Result<bool> {
        let clean = sanitize_title(new_raw_title);
        if clean.is_empty() {
            return Ok(false);
        }
        let Some(note) = self.notes.get(idx) else {
            return Ok(false);
        };
        if note.title == clean {
            return Ok(false);
        }
        let parent = note.path.parent().unwrap_or(&self.root).to_path_buf();
        let ext = note.path.extension().and_then(|e| e.to_str()).unwrap_or("md").to_owned();
        let new_filename = format!("{clean}.{ext}");
        let new_path = parent.join(&new_filename);
        if new_path.exists() {
            return Ok(false);
        }
        let note = &mut self.notes[idx];
        fs::rename(&note.path, &new_path)?;
        self.recent_hashes.remove(&note.path);
        self.recent_hashes.insert(new_path.clone(), hash_str(&note.body));
        let rel = new_path.strip_prefix(&self.root).unwrap_or(&new_path);
        note.id = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        note.title = clean;
        note.path = new_path;
        note.modified = SystemTime::now();
        Ok(true)
    }

    pub fn delete_note(&mut self, idx: usize) -> io::Result<()> {
        if idx >= self.notes.len() {
            return Ok(());
        }
        let note = self.notes.remove(idx);
        self.recent_hashes.remove(&note.path);
        if note.path.exists() {
            fs::remove_file(&note.path)?;
        }
        Ok(())
    }

    /// Return all tags across the vault sorted by frequency desc, then name asc.
    pub fn all_tags(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for note in &self.notes {
            for tag in &note.tags {
                *counts.entry(tag.clone()).or_insert(0) += 1;
            }
        }
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    }
}

fn collect_note_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        let path = entry.path();
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if !is_ignored_dir(&path) {
                collect_note_files(&path, out);
            }
        } else if ft.is_file() && is_note_file(&path) {
            out.push(path);
        }
    }
}

fn is_ignored_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    name.starts_with('.') || IGNORED_DIRS.iter().any(|&ignored| ignored == name)
}

fn path_has_ignored_component(root: &Path, path: &Path) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        s.starts_with('.') || IGNORED_DIRS.iter().any(|&ignored| ignored == s)
    })
}

pub fn is_note_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
    {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| SUPPORTED_EXTS.iter().any(|s| s.eq_ignore_ascii_case(ext)))
}

pub fn sanitize_title(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '\0' | '\n' | '\r' => '-',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn hash_str(s: &str) -> u64 {
    // Simple FNV-1a 64-bit hash for change detection.
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in s.as_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Start a recursive macOS FSEvents filesystem watcher on `dir`, pushing notifications to `tx`
/// and waking the Rune UI loop via `waker`.
pub fn start_watcher(
    dir: &Path,
    tx: mpsc::Sender<()>,
    waker: std::sync::Arc<dyn Fn() + Send + Sync>,
) -> Option<RecommendedWatcher> {
    let root = dir.to_path_buf();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let Ok(ev) = res else { return };
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        let relevant = ev.paths.is_empty()
            || ev.paths.iter().any(|p| {
                !path_has_ignored_component(&root, p)
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|ext| SUPPORTED_EXTS.iter().any(|s| s.eq_ignore_ascii_case(ext)))
            });
        if relevant {
            let _ = tx.send(());
            waker();
        }
    })
    .ok()?;
    watcher.watch(dir, RecursiveMode::Recursive).ok()?;
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nvrune-test-{name}-{}",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn crud_search_and_external_reload() {
        let dir = temp_dir("crud");
        let mut store = NoteStore::open_existing(dir.clone());
        let i1 = store.create_note("Rust Notes", "Learning Rune on #macos with [[Metal]].").unwrap();
        let _i2 = store.create_note("Shopping List", "Coffee and oats #errands").unwrap();

        assert_eq!(store.notes.len(), 2);
        let hits = store.search("rust metal", None);
        assert_eq!(hits.len(), 1);
        assert_eq!(store.notes[hits[0]].title, "Rust Notes");

        let tag_hits = store.search("#errands", None);
        assert_eq!(tag_hits.len(), 1);
        assert_eq!(store.notes[tag_hits[0]].title, "Shopping List");

        // Save edit and verify persistence
        let rust_idx = store.find_by_title("Rust Notes").unwrap();
        store.save_note(rust_idx, "Updated body #rust").unwrap();
        assert_eq!(fs::read_to_string(&store.notes[rust_idx].path).unwrap(), "Updated body #rust");

        // Rename
        assert!(store.rename_note(rust_idx, "Rust & Rune").unwrap());
        assert!(store.find_by_title("Rust & Rune").is_some());

        // External file creation detected on reload
        fs::write(dir.join("External Note.md"), "Added outside #sync").unwrap();
        assert!(store.reload_from_disk());
        assert!(store.find_by_title("External Note").is_some());

        // Delete
        let del_idx = store.find_by_title("Shopping List").unwrap();
        store.delete_note(del_idx).unwrap();
        assert!(store.find_by_title("Shopping List").is_none());

        let _ = fs::remove_dir_all(&dir);
        let _ = i1;
    }

    #[test]
    fn traverses_subdirectories_skips_hidden_and_preserves_nested_rename() {
        let dir = temp_dir("nested");
        fs::create_dir_all(dir.join("work/2026")).unwrap();
        fs::create_dir_all(dir.join("personal")).unwrap();
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join(".obsidian")).unwrap();

        fs::write(dir.join("work/2026/README.md"), "# Work Roadmap\nQ4 goals #work").unwrap();
        fs::write(dir.join("personal/README.md"), "# Personal\nReading list #books").unwrap();
        fs::write(dir.join(".git/COMMIT_EDITMSG.md"), "ignored").unwrap();
        fs::write(dir.join(".obsidian/notes.md"), "ignored").unwrap();

        let mut store = NoteStore::open_existing(dir.clone());
        assert_eq!(store.notes.len(), 2);

        // Both README.md files have distinct relative IDs and rel_dir
        let work_idx = store.find_by_id("work/2026/README.md").expect("work README");
        assert_eq!(store.notes[work_idx].rel_dir.as_deref(), Some("work/2026"));
        let personal_idx = store.find_by_id("personal/README.md").expect("personal README");
        assert_eq!(store.notes[personal_idx].rel_dir.as_deref(), Some("personal"));

        // Searching by subfolder path finds the nested note
        let hits = store.search("work/2026", None);
        assert_eq!(hits, vec![work_idx]);

        // Renaming keeps the file in its own subdirectory
        assert!(store.rename_note(work_idx, "Roadmap").unwrap());
        assert!(dir.join("work/2026/Roadmap.md").exists());
        assert!(store.find_by_id("work/2026/Roadmap.md").is_some());

        let _ = fs::remove_dir_all(&dir);
    }
}
