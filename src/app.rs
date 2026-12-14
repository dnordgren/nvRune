//! nvRune application state, keyboard-first controller, and Rune UI view.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use notify::RecommendedWatcher;
use rune::{
    Cx, El, FileDialogOptions, Icon, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el,
    icon, row, text, text_input,
};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, Divider, IconButton,
    IconButtonVariant, Kit, Markdown, SegmentedControl, TextInput,
};

use crate::config;

use crate::markdown::{
    decode_note_url, format_relative_time, preprocess_wiki_links_for_preview,
};
use crate::store::{NoteStore, start_watcher};

static SEARCH_ICON: Icon = Icon {
    name: "nvrune-search",
    view: 16.0,
    body: r#"<circle cx="7" cy="7" r="4" stroke="currentColor" stroke-width="1.3" fill="none"/><path d="M10.2 10.2L13.2 13.2" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#,
};

static LAYOUT_VERTICAL_ICON: Icon = Icon {
    name: "nvrune-layout-vertical",
    view: 16.0,
    body: r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M6.5 3V13" stroke="currentColor" stroke-width="1.2"/>"#,
};

static LAYOUT_HORIZONTAL_ICON: Icon = Icon {
    name: "nvrune-layout-horizontal",
    view: 16.0,
    body: r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M2.5 7.5H13.5" stroke="currentColor" stroke-width="1.2"/>"#,
};

static PLUS_ICON: Icon = Icon {
    name: "nvrune-plus",
    view: 16.0,
    body: r#"<path d="M8 3.5V12.5M3.5 8H12.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#,
};

static LINK_ICON: Icon = Icon {
    name: "nvrune-link",
    view: 16.0,
    body: r#"<path d="M6.5 9.5L9.5 6.5M5.5 7.5L4.3 8.7A2.2 2.2 0 1 0 7.4 11.8L8.6 10.6M10.5 8.5L11.7 7.3A2.2 2.2 0 1 0 8.6 4.2L7.4 5.4" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

static SUN_MOON_ICON: Icon = Icon {
    name: "nvrune-theme",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="4.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M8 3.5A4.5 4.5 0 0 1 8 12.5Z" fill="currentColor"/>"#,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutMode {
    /// Sidebar note list on left, editor/preview on right (nvAlt / nvUltra default).
    Vertical,
    /// Note list on top, editor/preview below (classic Notational Velocity).
    Horizontal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Edit,
    Split,
    Preview,
}

impl ViewMode {
    pub fn as_index(self) -> usize {
        match self {
            ViewMode::Edit => 0,
            ViewMode::Split => 1,
            ViewMode::Preview => 2,
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => ViewMode::Split,
            2 => ViewMode::Preview,
            _ => ViewMode::Edit,
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            ViewMode::Edit => ViewMode::Split,
            ViewMode::Split => ViewMode::Preview,
            ViewMode::Preview => ViewMode::Edit,
        }
    }
}

pub struct AppState {
    pub store: NoteStore,
    pub omnibox: TextEdit,
    pub editor: TextEdit,
    pub rename_edit: TextEdit,
    pub filtered: Vec<usize>,
    pub selected_id: Option<String>,
    pub active_tag: Option<String>,
    pub layout: LayoutMode,
    pub view_mode: ViewMode,
    pub dark_override: Option<bool>,
    pub renaming: bool,
    pub confirm_delete: bool,
    pub status_message: Option<String>,
    watcher_rx: Option<mpsc::Receiver<()>>,
    watcher_waker: Option<Arc<dyn Fn() + Send + Sync>>,
    _watcher: Option<RecommendedWatcher>,
}

impl AppState {
    pub fn new(notes_dir: PathBuf, seed: bool) -> Self {
        let store = if seed {
            NoteStore::open_or_seed(notes_dir)
        } else {
            NoteStore::open_existing(notes_dir)
        };
        let mut omnibox = TextEdit::new("");
        omnibox.focused = true;
        let mut state = Self {
            store,
            omnibox,
            editor: TextEdit::new(""),
            rename_edit: TextEdit::new(""),
            filtered: Vec::new(),
            selected_id: None,
            active_tag: None,
            layout: LayoutMode::Vertical,
            view_mode: ViewMode::Edit,
            dark_override: None,
            renaming: false,
            confirm_delete: false,
            status_message: None,
            watcher_rx: None,
            watcher_waker: None,
            _watcher: None,
        };
        state.refresh_search(true);
        state
    }

    /// Attach the macOS FSEvents watcher once Rune provides the UI waker.
    pub fn attach_watcher(&mut self, waker: Arc<dyn Fn() + Send + Sync>) {
        let (tx, rx) = mpsc::channel();
        self._watcher = start_watcher(&self.store.root, tx, Arc::clone(&waker));
        self.watcher_rx = Some(rx);
        self.watcher_waker = Some(waker);
    }

    /// Switch the active notes directory live, restart the FSEvents watcher, and optionally
    /// persist the chosen path to `config.json`.
    pub fn switch_folder(&mut self, dir: PathBuf, persist: bool) {
        if persist {
            config::save_notes_dir(&dir);
        }
        let folder_label = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Notes")
            .to_owned();
        self.store = NoteStore::open_existing(dir);
        self.omnibox = TextEdit::new("");
        self.active_tag = None;
        self.selected_id = None;
        self.renaming = false;
        self.confirm_delete = false;
        self.refresh_search(true);
        self.sync_editor_to_selection();
        if let Some(waker) = self.watcher_waker.clone() {
            let (tx, rx) = mpsc::channel();
            self._watcher = start_watcher(&self.store.root, tx, waker);
            self.watcher_rx = Some(rx);
        }
        self.status_message = Some(format!("Opened folder \"{folder_label}\""));
    }

    /// Open the native macOS folder picker (`NSOpenPanel`) to choose a notes directory.
    pub fn open_folder_picker(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Choose Notes Folder".into(),
            directory: Some(self.store.root.clone()),
            ..FileDialogOptions::default()
        };
        tx.open_folder(options, |s: &mut AppState, res, tx| match res {
            Ok(Some(dir)) => {
                s.switch_folder(dir, true);
                s.focus_omnibox(tx);
            }
            Ok(None) => {}
            Err(err) => {
                s.status_message = Some(format!("Folder picker error: {err}"));
            }
        });
    }

    /// Drain pending filesystem events and reload externally modified notes.
    pub fn poll_watcher(&mut self) -> bool {
        let Some(rx) = &self.watcher_rx else {
            return false;
        };
        let mut saw_event = false;
        while rx.try_recv().is_ok() {
            saw_event = true;
        }
        if !saw_event {
            return false;
        }
        if !self.store.reload_from_disk() {
            return false;
        }
        let prev_id = self.selected_id.clone();
        self.refresh_search(false);
        if let Some(id) = prev_id {
            if let Some(idx) = self.store.find_by_id(&id) {
                let disk_body = self.store.notes[idx].body.clone();
                if self.editor.text != disk_body {
                    self.editor = TextEdit::new(disk_body);
                    self.status_message = Some("Reloaded external edit".into());
                }
            } else {
                self.sync_editor_to_selection();
            }
        }
        true
    }

    pub fn selected_store_index(&self) -> Option<usize> {
        let id = self.selected_id.as_deref()?;
        self.store.find_by_id(id)
    }

    pub fn refresh_search(&mut self, prefer_top: bool) {
        self.filtered = self.store.search(&self.omnibox.text, self.active_tag.as_deref());
        let current_still_visible = self
            .selected_store_index()
            .is_some_and(|idx| self.filtered.contains(&idx));

        if prefer_top || !current_still_visible {
            if let Some(&first_idx) = self.filtered.first() {
                let next_id = self.store.notes[first_idx].id.clone();
                let changed = self.selected_id.as_deref() != Some(next_id.as_str());
                self.selected_id = Some(next_id);
                if changed {
                    self.sync_editor_to_selection();
                }
            } else {
                self.selected_id = None;
                self.editor = TextEdit::new("");
            }
        }
        self.confirm_delete = false;
    }

    fn sync_editor_to_selection(&mut self) {
        self.renaming = false;
        self.confirm_delete = false;
        if let Some(idx) = self.selected_store_index() {
            let body = self.store.notes[idx].body.clone();
            self.editor = TextEdit::new(body);
        } else {
            self.editor = TextEdit::new("");
        }
    }

    pub fn select_note_by_store_index(&mut self, store_idx: usize) {
        let Some(note) = self.store.notes.get(store_idx) else {
            return;
        };
        if self.selected_id.as_deref() == Some(note.id.as_str()) {
            return;
        }
        self.selected_id = Some(note.id.clone());
        self.sync_editor_to_selection();
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            return;
        }
        let cur_pos = self
            .selected_store_index()
            .and_then(|idx| self.filtered.iter().position(|&i| i == idx))
            .unwrap_or(0);
        let len = self.filtered.len() as isize;
        let next_pos = (cur_pos as isize + delta).clamp(0, len - 1) as usize;
        let next_idx = self.filtered[next_pos];
        self.select_note_by_store_index(next_idx);
    }

    /// Classic NV/nvAlt Enter-in-omnibox behavior:
    /// - If the query matches an existing note title exactly, open it and focus the editor.
    /// - If the query is non-empty and no exact title matches, create a new note with that title!
    /// - If the query is empty and a note is selected, focus the editor.
    pub fn submit_omnibox(&mut self, tx: &mut Tx) {
        let raw = self.omnibox.text.trim().to_owned();
        if raw.is_empty() {
            if self.selected_store_index().is_some() {
                self.focus_editor(tx);
            }
            return;
        }

        // Strip leading `#tag` filters if the user is just searching by tag.
        if raw.starts_with('#') && !raw.contains(' ') {
            if self.selected_store_index().is_some() {
                self.focus_editor(tx);
            }
            return;
        }

        if let Some(existing_idx) = self.store.find_by_title(&raw) {
            self.select_note_by_store_index(existing_idx);
            self.focus_editor(tx);
            return;
        }

        // Create a brand new note titled with the omnibox text.
        let initial = format!("# {raw}\n\n");
        match self.store.create_note(&raw, &initial) {
            Ok(new_idx) => {
                let id = self.store.notes[new_idx].id.clone();
                self.active_tag = None;
                self.selected_id = Some(id);
                self.refresh_search(false);
                self.sync_editor_to_selection();
                let end = self.editor.text.len();
                self.editor.set_caret(end);
                self.status_message = Some(format!("Created \"{raw}\""));
                self.focus_editor(tx);
            }
            Err(err) => {
                self.status_message = Some(format!("Create failed: {err}"));
            }
        }
    }

    pub fn open_or_create_wiki_link(&mut self, target: &str, tx: &mut Tx) {
        let target = target.trim();
        if target.is_empty() {
            return;
        }
        self.active_tag = None;
        self.omnibox = TextEdit::new("");
        if let Some(idx) = self.store.find_by_title(target) {
            self.selected_id = Some(self.store.notes[idx].id.clone());
            self.refresh_search(false);
            self.sync_editor_to_selection();
            self.status_message = Some(format!("Opened [[{target}]]"));
            self.focus_editor(tx);
        } else {
            let initial = format!("# {target}\n\n");
            if let Ok(idx) = self.store.create_note(target, &initial) {
                self.selected_id = Some(self.store.notes[idx].id.clone());
                self.refresh_search(false);
                self.sync_editor_to_selection();
                let end = self.editor.text.len();
                self.editor.set_caret(end);
                self.status_message = Some(format!("Created [[{target}]]"));
                self.focus_editor(tx);
            }
        }
    }

    pub fn save_current_editor(&mut self) {
        let Some(idx) = self.selected_store_index() else {
            return;
        };
        let body = self.editor.text.clone();
        match self.store.save_note(idx, &body) {
            Ok(()) => {
                self.status_message = Some("Saved".into());
            }
            Err(err) => {
                self.status_message = Some(format!("Save error: {err}"));
            }
        }
    }

    pub fn start_rename(&mut self, tx: &mut Tx) {
        let Some(idx) = self.selected_store_index() else {
            return;
        };
        let title = self.store.notes[idx].title.clone();
        self.rename_edit = TextEdit::new(title);
        self.rename_edit.anchor = 0;
        self.rename_edit.focused = true;
        self.renaming = true;
        self.confirm_delete = false;
        tx.focus("rename-input/input", false);
    }

    pub fn commit_rename(&mut self, tx: &mut Tx) {
        if !self.renaming {
            return;
        }
        let new_title = self.rename_edit.text.trim().to_owned();
        self.renaming = false;
        if let Some(idx) = self.selected_store_index() {
            match self.store.rename_note(idx, &new_title) {
                Ok(true) => {
                    self.selected_id = Some(self.store.notes[idx].id.clone());
                    self.refresh_search(false);
                    self.status_message = Some(format!("Renamed to \"{new_title}\""));
                }
                Ok(false) => {}
                Err(err) => {
                    self.status_message = Some(format!("Rename failed: {err}"));
                }
            }
        }
        self.focus_editor(tx);
    }

    pub fn delete_selected(&mut self) {
        let Some(idx) = self.selected_store_index() else {
            return;
        };
        let title = self.store.notes[idx].title.clone();
        if let Err(err) = self.store.delete_note(idx) {
            self.status_message = Some(format!("Delete failed: {err}"));
            return;
        }
        self.selected_id = None;
        self.confirm_delete = false;
        self.refresh_search(true);
        self.status_message = Some(format!("Deleted \"{title}\""));
    }

    pub fn focus_omnibox(&mut self, tx: &mut Tx) {
        self.renaming = false;
        self.confirm_delete = false;
        self.omnibox.anchor = 0;
        self.omnibox.focus = self.omnibox.text.len();
        self.omnibox.focused = true;
        tx.focus("omnibox/input", false);
    }

    pub fn focus_editor(&mut self, tx: &mut Tx) {
        self.renaming = false;
        if self.view_mode == ViewMode::Preview {
            self.view_mode = ViewMode::Edit;
        }
        self.editor.focused = true;
        tx.focus("editor-input", false);
    }

    pub fn toggle_layout(&mut self) {
        self.layout = match self.layout {
            LayoutMode::Vertical => LayoutMode::Horizontal,
            LayoutMode::Horizontal => LayoutMode::Vertical,
        };
    }

    pub fn toggle_tag(&mut self, tag: &str) {
        if self.active_tag.as_deref() == Some(tag) {
            self.active_tag = None;
        } else {
            self.active_tag = Some(tag.to_owned());
        }
        self.refresh_search(true);
    }
}

/// Global keyboard shortcuts (active even when a text field has focus via `on_key_capture`).
pub fn on_key_capture(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // ⌘L or ⌘K -> jump to Search/Create omnibox & select all (classic NV/nvAlt)
    if (ev.is_command('l') || ev.is_command('k')) && !ev.mods.shift && !ev.mods.alt {
        s.focus_omnibox(tx);
        return true;
    }
    // ⌘O -> open native macOS folder picker
    if ev.is_command('o') && !ev.mods.shift && !ev.mods.alt {
        s.open_folder_picker(tx);
        return true;
    }
    // ⌘N -> clear omnibox & focus it to type a new note title
    if ev.is_command('n') && !ev.mods.shift && !ev.mods.alt {
        s.omnibox = TextEdit::new("");
        s.active_tag = None;
        s.refresh_search(true);
        s.focus_omnibox(tx);
        return true;
    }
    // ⌘⇧L -> toggle Vertical / Horizontal layout
    if ev.is_command('l') && ev.mods.shift {
        s.toggle_layout();
        return true;
    }
    // ⌘⇧P -> cycle Edit / Split / Preview
    if ev.is_command('p') && ev.mods.shift {
        s.view_mode = s.view_mode.cycle();
        return true;
    }
    // ⌘R -> rename selected note
    if ev.is_command('r') && !ev.mods.shift && !ev.mods.alt {
        s.start_rename(tx);
        return true;
    }
    // Escape -> cancel rename or return to omnibox
    if ev.key == Key::Escape {
        if s.renaming {
            s.renaming = false;
            s.focus_editor(tx);
        } else {
            s.focus_omnibox(tx);
        }
        return true;
    }
    false
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let dark = s.dark_override.unwrap_or_else(|| cx.system_dark());
    let k = Kit::neutral(dark);
    let c = &k.c;

    let top_bar = build_top_bar(s, &k, cx.titlebar_inset());
    let tag_bar = build_tag_bar(s, &k);
    let list_pane = build_note_list(s, &k);
    let content_pane = build_content_pane(s, &k);

    let workspace = match s.layout {
        LayoutMode::Vertical => row()
            .key("workspace-vertical")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                col()
                    .key("sidebar-pane")
                    .w(284.0)
                    .h_full()
                    .min_h(0.0)
                    .fill(c.layer_01)
                    .child(list_pane),
            )
            .child(Divider::vertical().build(&k))
            .child(
                col()
                    .key("main-pane")
                    .grow(1.0)
                    .h_full()
                    .min_w(0.0)
                    .min_h(0.0)
                    .fill(c.bg_base)
                    .child(content_pane),
            ),
        LayoutMode::Horizontal => col()
            .key("workspace-horizontal")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                col()
                    .key("top-list-pane")
                    .w_full()
                    .h(208.0)
                    .min_h(0.0)
                    .fill(c.layer_01)
                    .child(list_pane),
            )
            .child(Divider::horizontal().build(&k))
            .child(
                col()
                    .key("bottom-main-pane")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .fill(c.bg_base)
                    .child(content_pane),
            ),
    };

    col()
        .key("nvrune-root")
        .w_full()
        .h_full()
        .fill(c.bg_base)
        .child(top_bar)
        .child(Divider::horizontal().build(&k))
        .child(tag_bar)
        .child(Divider::horizontal().build(&k))
        .child(workspace)
}

fn build_top_bar(s: &AppState, k: &Kit, titlebar_inset: f32) -> El {
    let c = &k.c;
    let query = s.omnibox.text.trim();
    let will_create = !query.is_empty()
        && !(query.starts_with('#') && !query.contains(' '))
        && s.store.find_by_title(query).is_none();

    let count_badge = if will_create {
        Badge::new("↵ Create").variant(BadgeVariant::Accent).build(k)
    } else {
        let label = format!(
            "{} {}",
            s.filtered.len(),
            if s.filtered.len() == 1 { "note" } else { "notes" }
        );
        Badge::new(label).variant(BadgeVariant::Neutral).build(k)
    };

    let omnibox = TextInput::new(&s.omnibox)
        .label("Search or create note")
        .placeholder("Search or create note… (⌘L)")
        .leading_icon(&SEARCH_ICON)
        .trailing(count_badge)
        .clear_button()
        .width(None)
        .large()
        .on_edit(|s: &mut AppState| &mut s.omnibox)
        .on_change(|s: &mut AppState, _| {
            s.refresh_search(true);
        })
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| match ev.key {
            Key::Down => {
                s.move_selection(1);
                true
            }
            Key::Up => {
                s.move_selection(-1);
                true
            }
            Key::Enter => {
                s.submit_omnibox(tx);
                true
            }
            _ => false,
        })
        .build(k)
        .key("omnibox");

    let layout_icon = match s.layout {
        LayoutMode::Vertical => &LAYOUT_HORIZONTAL_ICON,
        LayoutMode::Horizontal => &LAYOUT_VERTICAL_ICON,
    };
    let layout_help = match s.layout {
        LayoutMode::Vertical => "Switch to horizontal top-list layout",
        LayoutMode::Horizontal => "Switch to vertical sidebar layout",
    };

    let layout_btn = IconButton::new(layout_icon)
        .variant(IconButtonVariant::Ghost)
        .help(layout_help)
        .shortcut("⌘⇧L")
        .on_press(|s: &mut AppState| s.toggle_layout())
        .build(k)
        .key("layout-toggle");

    let view_seg = SegmentedControl::new(&["Edit", "Split", "Preview"], Some(s.view_mode.as_index()))
        .label("Editor view mode")
        .fit()
        .on_pick(|s: &mut AppState, i: usize, _| {
            s.view_mode = ViewMode::from_index(i);
        })
        .build(k)
        .key("view-mode");

    let new_btn = IconButton::new(&PLUS_ICON)
        .variant(IconButtonVariant::Ghost)
        .help("New note")
        .shortcut("⌘N")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.omnibox = TextEdit::new("");
            s.active_tag = None;
            s.refresh_search(true);
            s.focus_omnibox(tx);
        })
        .build(k)
        .key("new-note");

    let theme_btn = IconButton::new(&SUN_MOON_ICON)
        .variant(IconButtonVariant::Ghost)
        .help("Toggle light / dark theme")
        .on_press(|s: &mut AppState| {
            s.dark_override = Some(match s.dark_override {
                Some(d) => !d,
                None => false,
            });
        })
        .build(k)
        .key("theme-toggle");

    let left_pad = if titlebar_inset > 0.0 { titlebar_inset + 12.0 } else { 14.0 };

    row()
        .key("top-bar")
        .w_full()
        .h(48.0)
        .pl(left_pad)
        .pr(14.0)
        .gap(10.0)
        .center_y()
        .fill(c.layer_01)
        .window_drag()
        .child(el().grow(1.0).min_w(180.0).child(omnibox))
        .child(view_seg)
        .child(layout_btn)
        .child(new_btn)
        .child(theme_btn)
}

fn build_tag_bar(s: &AppState, k: &Kit) -> El {
    let c = &k.c;
    let all_tags = s.store.all_tags();
    let folder_name = s
        .store
        .root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Notes");

    let mut pills = row().key("tag-pills").gap(6.0).center_y().h_full();

    let all_selected = s.active_tag.is_none();
    pills = pills.child(
        row()
            .key("tag-all")
            .role("button")
            .label("All notes")
            .px(8.0)
            .py(3.0)
            .radius(999.0)
            .fill(if all_selected { c.text_accent.alpha(0.18) } else { c.layer_02 })
            .border(
                1.0,
                if all_selected { c.text_accent.alpha(0.45) } else { c.border_weak },
            )
            .on_press(|s: &mut AppState| {
                s.active_tag = None;
                s.refresh_search(true);
            })
            .child(
                text(format!("All ({})", s.store.notes.len()))
                    .font(k.ty.small_medium)
                    .color(if all_selected { c.text_accent } else { c.text_muted }),
            ),
    );

    for (tag, count) in all_tags.into_iter().take(10) {
        let active = s.active_tag.as_deref() == Some(tag.as_str());
        let tag_for_click = tag.clone();
        pills = pills.child(
            row()
                .key(format!("tag-{tag}"))
                .role("button")
                .label(format!("Filter by #{tag}"))
                .px(8.0)
                .py(3.0)
                .radius(999.0)
                .fill(if active { c.text_accent.alpha(0.18) } else { c.layer_02 })
                .border(1.0, if active { c.text_accent.alpha(0.45) } else { c.border_weak })
                .on_press(move |s: &mut AppState| s.toggle_tag(&tag_for_click))
                .child(
                    text(format!("#{tag} · {count}"))
                        .font(k.ty.small)
                        .color(if active { c.text_accent } else { c.text_muted }),
                ),
        );
    }

    let folder_btn = Button::new(format!("Folder: {folder_name}"))
        .control_size(ControlSize::Small)
        .variant(ButtonVariant::Ghost)
        .help("Choose notes folder (⌘O)")
        .shortcut("⌘O")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| s.open_folder_picker(tx))
        .build(k)
        .key("open-folder");

    let pills_scroll = col()
        .key("tag-pills-scroll")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .scroll_x()
        .scroll_edge_fade(16.0)
        .child(pills);

    row()
        .key("tag-bar")
        .w_full()
        .h(34.0)
        .px(14.0)
        .gap(12.0)
        .center_y()
        .fill(c.bg_base)
        .child(pills_scroll)
        .child(folder_btn)
}

fn build_note_list(s: &AppState, k: &Kit) -> El {
    let c = &k.c;
    if s.filtered.is_empty() {
        let query = s.omnibox.text.trim();
        let hint = if query.is_empty() {
            "No notes yet. Type a title above and press Enter."
        } else {
            "No matching notes. Press Enter to create it."
        };
        return col()
            .key("note-list-empty")
            .w_full()
            .grow(1.0)
            .center()
            .padding(20.0)
            .child(text(hint).font(k.ty.small).color(c.text_muted).wrap());
    }

    let mut list = col().key("note-list-items").w_full().padding(8.0).gap(4.0);
    for &store_idx in &s.filtered {
        let note = &s.store.notes[store_idx];
        let selected = s.selected_id.as_deref() == Some(note.id.as_str());
        let rel_time = format_relative_time(note.modified);

        let item = match s.layout {
            LayoutMode::Vertical => {
                let mut meta = row().w_full().gap(6.0).center_y();
                meta = meta.child(
                    text(note.snippet.clone())
                        .font(k.ty.small)
                        .color(c.text_muted)
                        .truncate()
                        .grow(1.0),
                );
                let mut card = col()
                    .key(format!("note-row-{}", note.id))
                    .role("option")
                    .label(note.title.clone())
                    .w_full()
                    .px(10.0)
                    .py(8.0)
                    .gap(3.0)
                    .radius(k.radius.md)
                    .fill(if selected { c.text_accent.alpha(0.14) } else { c.layer_01 })
                    .border(
                        1.0,
                        if selected { c.text_accent.alpha(0.38) } else { c.border_weak.alpha(0.0) },
                    )
                    .hover(if selected { c.text_accent.alpha(0.18) } else { c.hover })
                    .on_press(move |s: &mut AppState| s.select_note_by_store_index(store_idx))
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .center_y()
                            .child(
                                text(note.title.clone())
                                    .font(k.ty.ui_medium)
                                    .color(if selected { c.text_base } else { c.text_base })
                                    .truncate()
                                    .grow(1.0),
                            )
                            .child(text(rel_time).font(k.ty.small).color(c.text_faint)),
                    )
                    .child(meta);

                if note.rel_dir.is_some() || !note.tags.is_empty() {
                    let mut meta_row = row().w_full().gap(6.0).center_y();
                    if let Some(dir) = &note.rel_dir {
                        meta_row = meta_row.child(
                            text(format!("{dir}/"))
                                .font(k.ty.small)
                                .color(c.text_faint)
                                .truncate(),
                        );
                    }
                    for t in note.tags.iter().take(3) {
                        meta_row = meta_row.child(
                            text(format!("#{t}"))
                                .font(k.ty.small)
                                .color(c.text_accent.alpha(0.85)),
                        );
                    }
                    card = card.child(meta_row);
                }
                card
            }
            LayoutMode::Horizontal => {
                let mut tag_row = row().gap(5.0).center_y();
                for t in note.tags.iter().take(2) {
                    tag_row = tag_row.child(
                        text(format!("#{t}"))
                            .font(k.ty.small)
                            .color(c.text_accent.alpha(0.85)),
                    );
                }
                let display_title = match &note.rel_dir {
                    Some(dir) => format!("{dir}/{}", note.title),
                    None => note.title.clone(),
                };
                row()
                    .key(format!("note-row-{}", note.id))
                    .role("option")
                    .label(note.title.clone())
                    .w_full()
                    .h(30.0)
                    .px(10.0)
                    .gap(12.0)
                    .center_y()
                    .radius(k.radius.sm)
                    .fill(if selected { c.text_accent.alpha(0.16) } else { c.layer_01 })
                    .hover(if selected { c.text_accent.alpha(0.20) } else { c.hover })
                    .on_press(move |s: &mut AppState| s.select_note_by_store_index(store_idx))
                    .child(
                        text(display_title)
                            .font(k.ty.ui_medium)
                            .color(c.text_base)
                            .w(230.0)
                            .truncate(),
                    )
                    .child(
                        text(note.snippet.clone())
                            .font(k.ty.small)
                            .color(c.text_muted)
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(tag_row)
                    .child(text(rel_time).font(k.ty.small).color(c.text_faint))
            }
        };
        list = list.child(item);
    }

    col()
        .key("note-list-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(list)
}

fn build_content_pane(s: &AppState, k: &Kit) -> El {
    let c = &k.c;
    let Some(idx) = s.selected_store_index() else {
        return col()
            .key("no-note-selected")
            .w_full()
            .grow(1.0)
            .center()
            .gap(8.0)
            .child(
                text("No note selected")
                    .font(k.ty.body_medium)
                    .color(c.text_base),
            )
            .child(
                text("Type a title in the omnibox above and press Enter to create a note.")
                    .font(k.ty.small)
                    .color(c.text_muted),
            );
    };

    let note = &s.store.notes[idx];
    let header = build_note_header(
        s,
        note.title.as_str(),
        note.rel_dir.as_deref(),
        note.word_count(),
        k,
    );

    let editor_el = build_editor_pane(s, k);
    let preview_el = build_preview_pane(&s.editor.text, k);

    let body = match s.view_mode {
        ViewMode::Edit => editor_el,
        ViewMode::Preview => preview_el,
        ViewMode::Split => row()
            .key("split-editor-preview")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(col().grow(1.0).h_full().min_w(0.0).min_h(0.0).child(editor_el))
            .child(Divider::vertical().build(k))
            .child(col().grow(1.0).h_full().min_w(0.0).min_h(0.0).child(preview_el)),
    };

    let links_bar = build_wiki_links_bar(&note.wiki_links, k);

    let mut pane = col()
        .key("content-pane")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header)
        .child(Divider::horizontal().build(k))
        .child(body);

    if let Some(bar) = links_bar {
        pane = pane.child(Divider::horizontal().build(k)).child(bar);
    }
    pane
}

fn build_note_header(
    s: &AppState,
    title: &str,
    rel_dir: Option<&str>,
    words: usize,
    k: &Kit,
) -> El {
    let c = &k.c;

    let title_area = if s.renaming {
        TextInput::new(&s.rename_edit)
            .label("Rename note")
            .width(Some(300.0))
            .on_edit(|s: &mut AppState| &mut s.rename_edit)
            .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                Key::Enter => {
                    s.commit_rename(tx);
                    true
                }
                Key::Escape => {
                    s.renaming = false;
                    s.focus_editor(tx);
                    true
                }
                _ => false,
            })
            .build(k)
            .key("rename-input")
    } else {
        let mut r = row()
            .key("note-title")
            .gap(10.0)
            .center_y()
            .grow(1.0)
            .min_w(0.0)
            .child(
                text(title.to_owned())
                    .font(k.ty.body_medium)
                    .color(c.text_base)
                    .truncate(),
            );
        if let Some(dir) = rel_dir {
            r = r.child(Badge::new(dir).variant(BadgeVariant::Neutral).build(k));
        }
        r.child(
            text(format!("{words} words"))
                .font(k.ty.small)
                .color(c.text_faint),
        )
    };

    let status_text = s.status_message.as_deref().unwrap_or("Auto-save on");
    let rename_btn = if s.renaming {
        Button::new("Save Title")
            .control_size(ControlSize::Small)
            .variant(ButtonVariant::Contrast)
            .on_press_tx(|s: &mut AppState, tx: &mut Tx| s.commit_rename(tx))
            .build(k)
            .key("rename-save")
    } else {
        Button::new("Rename")
            .control_size(ControlSize::Small)
            .variant(ButtonVariant::Ghost)
            .on_press_tx(|s: &mut AppState, tx: &mut Tx| s.start_rename(tx))
            .build(k)
            .key("rename-btn")
    };

    let delete_btn = if s.confirm_delete {
        Button::new("Confirm Delete")
            .control_size(ControlSize::Small)
            .variant(ButtonVariant::Danger)
            .on_press(|s: &mut AppState| s.delete_selected())
            .build(k)
            .key("delete-confirm")
    } else {
        Button::new("Delete")
            .control_size(ControlSize::Small)
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut AppState| s.confirm_delete = true)
            .build(k)
            .key("delete-btn")
    };

    row()
        .key("note-header")
        .w_full()
        .h(42.0)
        .px(18.0)
        .gap(10.0)
        .center_y()
        .fill(c.bg_base)
        .child(title_area)
        .child(text(status_text.to_owned()).font(k.ty.small).color(c.text_faint))
        .child(rename_btn)
        .child(delete_btn)
}

fn build_editor_pane(s: &AppState, k: &Kit) -> El {
    let c = &k.c;
    let editor_style = TextStyle::new(14.5, 400.0).lh(23.0).mono();
    let editor = text_input(&s.editor, editor_style)
        .key("editor-input")
        .label("Note editor")
        .placeholder("Start writing in Markdown… Use [[Note Title]] for wiki-links and #tags.", c.text_faint)
        .color(c.text_base)
        .caret(c.text_accent, k.selection())
        .wrap()
        .return_inserts_newline(true)
        .w_full()
        .min_h(360.0)
        .on_edit(|s: &mut AppState| &mut s.editor)
        .on_input_change(|s: &mut AppState, _| {
            s.save_current_editor();
        });

    col()
        .key("editor-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(20.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(editor)
}

fn build_preview_pane(source: &str, k: &Kit) -> El {
    let processed = preprocess_wiki_links_for_preview(source);
    let md = Markdown::new(&processed)
        .selectable(true)
        .on_link_tx(|s: &mut AppState, url: &str, tx: &mut Tx| {
            if let Some(target) = decode_note_url(url) {
                s.open_or_create_wiki_link(&target, tx);
            }
        })
        .build(k)
        .key("markdown-preview");

    col()
        .key("preview-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(24.0)
        .clip_soft(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(col().w_full().max_w(720.0).child(md))
}

fn build_wiki_links_bar(links: &[crate::markdown::WikiLink], k: &Kit) -> Option<El> {
    if links.is_empty() {
        return None;
    }
    let c = &k.c;
    let mut strip = row()
        .key("wiki-links-bar")
        .w_full()
        .h(36.0)
        .px(16.0)
        .gap(8.0)
        .center_y()
        .fill(c.layer_01)
        .child(icon(&LINK_ICON, 13.0).color(c.text_faint))
        .child(text("Links:").font(k.ty.small).color(c.text_faint));

    for link in links {
        let target = link.target.clone();
        let label = link.label.clone();
        strip = strip.child(
            row()
                .key(format!("wikilink-{target}"))
                .role("link")
                .label(format!("Open {target}"))
                .px(8.0)
                .py(3.0)
                .radius(k.radius.sm)
                .fill(c.layer_02)
                .border(1.0, c.border_weak)
                .hover(c.hover)
                .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
                    s.open_or_create_wiki_link(&target, tx);
                })
                .child(text(format!("[[{label}]]")).font(k.ty.small_medium).color(c.text_accent)),
        );
    }

    Some(strip)
}
