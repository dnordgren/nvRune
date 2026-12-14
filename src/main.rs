//! nvRune — A fast macOS Notational Velocity / nvAlt clone built with Rust and Rune.

#![forbid(unsafe_code)]

mod app;
mod config;
mod markdown;
mod store;

use std::path::PathBuf;

use rune::{App, AppSpec, Chrome};

use crate::app::{AppState, LayoutMode, ViewMode, on_key_capture, view};
use crate::store::NoteStore;

const APP_ICON_ICNS: &[u8] = include_bytes!("../macos/AppIcon.icns");

fn resolve_notes_dir() -> (PathBuf, bool) {
    let args = rune::extra_args();
    if let Some(pos) = args.iter().position(|a| a == "--dir") {
        if let Some(dir) = args.get(pos + 1) {
            return (PathBuf::from(dir), true);
        }
    }
    if let Ok(dir) = std::env::var("NVRU_NOTES_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return (PathBuf::from(trimmed), true);
        }
    }
    if let Some(saved) = config::load_notes_dir() {
        return (saved, false);
    }
    (NoteStore::default_dir(), true)
}

fn main() {
    let _ = rune::set_app_icon(APP_ICON_ICNS);

    let chrome = Chrome {
        full_size_content: true,
        traffic_lights: Some((16.0, 24.0)),
        drag_regions: true,
    };

    let mut spec = AppSpec::new(
        "nvRune",
        (1080.0, 680.0),
        || {
            let (dir, seed) = resolve_notes_dir();
            AppState::new(dir, seed)
        },
        view,
    );
    spec.setup = Some(|s: &mut AppState, waker| {
        s.attach_watcher(waker);
    });
    spec.poll = Some(|s: &mut AppState, _, _| s.poll_watcher());
    spec.scenes = &[
        ("default", |_| {}),
        ("split", |s| {
            s.view_mode = ViewMode::Split;
            if let Some(idx) = s.store.find_by_title("Markdown Showcase") {
                s.select_note_by_store_index(idx);
            }
        }),
        ("horizontal", |s| {
            s.layout = LayoutMode::Horizontal;
            s.view_mode = ViewMode::Split;
        }),
        ("preview", |s| {
            s.view_mode = ViewMode::Preview;
            if let Some(idx) = s.store.find_by_title("Markdown Showcase") {
                s.select_note_by_store_index(idx);
            }
        }),
    ];

    App::new(spec).on_key_capture(on_key_capture).chrome(chrome).run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, Runtime, TextEdit};

    fn fresh_temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nvrune-ui-{name}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn omnibox_filters_creates_and_switches_layout() {
        let dir = fresh_temp_dir("flow");
        let state = AppState::new(dir.clone(), true);
        let env = Env { system_dark: true, scale: 2.0 };
        let mut rt = Runtime::new(state, view, (1080.0, 680.0), env);
        rt.frame(0.0);

        assert_eq!(rt.state.store.notes.len(), 4);
        assert_eq!(rt.state.layout, LayoutMode::Vertical);

        // Toggle layout via the toolbar button
        let (x, y) = rt.find("layout-toggle").expect("layout-toggle button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.layout, LayoutMode::Horizontal);

        // Click a tag pill to filter
        let (tx, ty) = rt.find("tag-ideas").expect("tag-ideas pill");
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.filtered.len(), 1);

        // Clear tag filter
        let (ax, ay) = rt.find("tag-all").expect("tag-all pill");
        rt.pointer_down(ax, ay);
        rt.pointer_up(ax, ay);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.filtered.len(), 4);

        // Create a brand new note via the omnibox
        rt.state.omnibox = TextEdit::new("Meeting Notes");
        rt.state.refresh_search(true);
        assert!(rt.state.filtered.is_empty());
        rt.frame(1.0 / 60.0);

        let _ = Key::Enter;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_picker_switches_notes_directory() {
        let dir1 = fresh_temp_dir("dir1");
        let dir2 = fresh_temp_dir("dir2");
        std::fs::write(dir2.join("Picked Folder Note.md"), "# Hello from dir2\n").unwrap();

        let state = AppState::new(dir1.clone(), true);
        let env = Env { system_dark: true, scale: 2.0 };
        let mut rt = Runtime::new(state, view, (1080.0, 680.0), env);
        rt.frame(0.0);

        let (x, y) = rt.find("open-folder").expect("open-folder button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert_eq!(
            rt.file_dialog().map(|(kind, _)| kind),
            Some(rune::FileDialogKind::Folder)
        );
        rt.resolve_file_dialog(Some(dir2.clone())).unwrap();
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.store.root, dir2);
        assert_eq!(rt.state.store.notes.len(), 1);
        assert_eq!(rt.state.store.notes[0].title, "Picked Folder Note");

        let _ = std::fs::remove_dir_all(&dir1);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn tag_bar_clips_and_scrolls_without_overlapping_folder_button() {
        let dir = fresh_temp_dir("many-tags");
        let tags = [
            "covid19",
            "in-the-news",
            "ychs-eng-hiring-managers",
            "fan-leaders",
            "proj-fan-front-row",
            "team-fan-strategy",
            "delegate",
            "fan-product-leaders",
            "quarterly-planning",
            "architecture-review",
        ];
        let body = tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ");
        std::fs::write(dir.join("Tags Note.md"), format!("# Tags Note\n\n{body}\n")).unwrap();

        let state = AppState::new(dir.clone(), true);
        let env = Env { system_dark: true, scale: 2.0 };
        let mut rt = Runtime::new(state, view, (900.0, 680.0), env);
        rt.frame(0.0);

        let rect_of = |rt: &Runtime<AppState>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing element {key}"))
                .rect
        };

        let scroll_rect = rect_of(&rt, "tag-pills-scroll");
        let pills_rect = rect_of(&rt, "tag-pills");
        let folder_rect = rect_of(&rt, "open-folder");
        let all_pill_rect = rect_of(&rt, "tag-all");

        // The scroll viewport ends strictly before the folder button (separated by the 12pt gap).
        assert!(
            scroll_rect[0] + scroll_rect[2] <= folder_rect[0] - 11.5,
            "tag-pills-scroll ({scroll_rect:?}) overlapped or crowded open-folder ({folder_rect:?})"
        );
        // The pills strip actually overflows the viewport width and is horizontally scrollable.
        assert!(
            pills_rect[2] > scroll_rect[2],
            "expected tag-pills ({pills_rect:?}) to be wider than tag-pills-scroll ({scroll_rect:?})"
        );
        // Pills remain vertically centered inside the 34pt tag bar.
        let scroll_center_y = scroll_rect[1] + scroll_rect[3] * 0.5;
        let pill_center_y = all_pill_rect[1] + all_pill_rect[3] * 0.5;
        assert!(
            (scroll_center_y - pill_center_y).abs() < 1.5,
            "tag-all ({all_pill_rect:?}) not vertically centered in tag-pills-scroll ({scroll_rect:?})"
        );

        // Clicking open-folder triggers the folder picker rather than an overflowing tag pill.
        let (fx, fy) = rt.find("open-folder").expect("open-folder button");
        rt.pointer_down(fx, fy);
        rt.pointer_up(fx, fy);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.file_dialog().map(|(kind, _)| kind),
            Some(rune::FileDialogKind::Folder)
        );
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(1.0 / 60.0);

        // Horizontal scrolling moves the tag pills inside the clipped viewport.
        let initial_x = rect_of(&rt, "tag-all")[0];
        rt.update(|_, tx| tx.scroll_to_x("tag-pills-scroll", 120.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let scrolled_x = rect_of(&rt, "tag-all")[0];
        assert!(
            scrolled_x < initial_x - 20.0,
            "expected tag-all to scroll left: {initial_x} -> {scrolled_x}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
