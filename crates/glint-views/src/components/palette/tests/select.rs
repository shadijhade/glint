//! Selecting by a name, a pattern or plain words.

use super::super::select::{MOST_AT_ONCE, Wanted};
use super::*;
use glint_model::entries::FileEntry;
use std::path::PathBuf;

/// What `text` asks for, and how it was read.
fn asked(text: &str) -> Option<(String, String)> {
    let wanted = Wanted::of(text, &["Red"], NOW)?;
    Some((wanted.query, wanted.read_as.to_string()))
}

#[test]
fn the_verb_or_a_pattern_asks_for_items_and_nothing_else_does() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    for (text, query, read_as) in [
        ("select *.tmp", "*.tmp", "*.tmp"),
        (" Select  my report ", "my report", "my report"),
        ("*.tmp", "*.tmp", "*.tmp"),
        ("ext:pdf", "ext:pdf", "ext:pdf"),
        ("label:red", "label:red", "label:red"),
    ] {
        assert_eq!(asked(text), Some((query.into(), read_as.into())), "{text}");
    }
    let (query, read_as) = asked("select pdfs over 5 mb").expect("plain words");
    assert_eq!(query, "ext:pdf size:>5mb file:");
    assert!(read_as.contains(" · "), "{read_as}");
    for text in ["select", "select ", "report", "selected x", "C:\\*.tmp", "~\\*"] {
        assert_eq!(asked(text), None, "{text}");
    }
    speaking(Language::De, || {
        assert_eq!(asked("auswählen *.tmp"), Some(("*.tmp".into(), "*.tmp".into())));
    });
}

impl World {
    /// A window on a folder with these entries.
    fn on(cx: &mut TestAppContext, entries: Vec<FileEntry>) -> World {
        let mut w = world(cx);
        w.disk.folder(PLACE, entries);
        let place = Location::from_path(PLACE);
        let explorer = w.explorer.clone();
        explorer.update(&mut w.cx, |e, cx| e.navigate(place, NavOptions::default(), cx));
        w.settle(|w| w.path() == PLACE);
        w
    }

    fn selected(&mut self) -> Vec<String> {
        let paths = self.explorer.read_with(&self.cx, |e, _| e.selected_paths());
        let name = |path: &PathBuf| path.file_name().map(|name| into_text(name.to_os_string()));
        paths.iter().filter_map(name).collect()
    }
}

const PLACE: &str = "C:\\place";

#[gpui_kit::test]
fn enter_selects_what_was_asked_for_and_the_second_line_adds_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let entries = vec![
        folder(PLACE, "album.jpg"),
        file(PLACE, "a.jpg", 5, 1),
        file(PLACE, "b.tmp", 5, 1),
        file(PLACE, "c.tmp", 5, 1),
    ];
    let mut w = World::on(cx, entries);
    w.open();
    w.type_text("select *.tmp");
    assert_eq!(w.results()[0], "Select 2 items");
    assert!(!w.results().iter().any(|line| line.starts_with("Add ")));
    assert_eq!(w.first_is().as_deref(), Some("*.tmp"));
    w.press("enter");
    assert!(!w.is_open());
    assert_eq!(w.selected(), ["b.tmp", "c.tmp"]);

    // The folder that is called like a photo stays out.
    w.open();
    w.type_text("select photos");
    assert_eq!(w.results()[..2], ["Select 1 item", "Add 1 item to the selection"]);
    w.press("down");
    w.press("enter");
    assert_eq!(w.selected(), ["a.jpg", "b.tmp", "c.tmp"]);

    // What fits nothing, or needs the files or their marks read, has no line. A command keeps its own name.
    w.open();
    let palette = w.palette();
    for (text, first) in [
        ("select *.nothing", None),
        ("select width:>10", None),
        ("select label:red", None),
        ("select a", Some("Select all")),
    ] {
        w.cx.update(|window, cx| type_query(text, window, cx));
        w.cx.run_until_parked();
        if first.is_some() {
            assert_eq!(w.results().first().map(String::as_str), first);
        } else {
            assert!(palette.read_with(&w.cx, |p, _| p.selects.is_empty()), "{text}");
        }
    }
}

#[gpui_kit::test]
fn a_big_folder_is_counted_in_the_background_for_the_newest_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let ending = |at: usize| if at < 3 { "tmp" } else { "txt" };
    let entries = (0..=MOST_AT_ONCE).map(|at| file(PLACE, &format!("{at}.{}", ending(at)), 1, 1));
    let entries = entries.collect();
    let mut w = World::on(cx, entries);
    w.open();
    w.cx.update(|window, cx| type_query("select *.txt", window, cx));
    w.cx.update(|window, cx| type_query("select *.tmp", window, cx));
    assert!(!w.results().iter().any(|line| line.starts_with("Select ")));
    w.settle(|w| !w.results().is_empty());
    assert_eq!(w.results()[0], "Select 3 items");
    w.press("enter");
    assert_eq!(w.selected(), ["0.tmp", "1.tmp", "2.tmp"]);
}
