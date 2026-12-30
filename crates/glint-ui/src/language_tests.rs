//! Another language chosen while a window is open: from then on it is as one that was made in that language.

use crate::a11y_tests::{Files, go, open_workspace_on, select, settle, shows};
use crate::components::settings;
use crate::components::shown::Shown;
use crate::explorer::fake::file;
use crate::explorer::{self, Explorer, Wider};
use crate::workspace::Workspace;
use crate::{actions, i18n, state, testing};
use glint_model::groups::GroupBy;
use glint_model::i18n::Language;
use glint_model::paths::{GALLERY, RECENT, RECYCLE_BIN, THIS_PC};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{ElementId, Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;

/// Another direction as well as other words.
const OTHER: Language = Language::Ar;

/// The parts that say how long something took.
const TIMED: [&str; 2] = ["status-bar-details", "disk-usage-status"];

/// `words` without the numbers in them, and with one unit for every time, so that "3.2 ms", "41 ms" and "1.23 s" leave the
/// same.
fn without_numbers(words: &str) -> String {
    let between_digits = words.split(|c: char| c.is_ascii_digit());
    // One character alone between two digits is part of their number, such as its decimal point.
    let kept: String = between_digits.filter(|piece| piece.chars().count() != 1).collect();
    kept.replace(" ms", " s")
}

/// Every part on screen: where it is, and the words that a screen reader has of it. Words drawn with no name of their own
/// are seen by how wide they are. How long something took is never the same twice: numbers are left out of the words, and
/// the place of the parts that say such a time ([`TIMED`]).
fn said(cx: &mut VisualTestContext) -> Vec<String> {
    let mut said: Vec<String> = cx.update(|window, cx| {
        window.render_frame(cx);
        let parts = window.elements().into_iter().map(|part| {
            let id = part.path().iter().rfind(|id| !matches!(id, ElementId::View(_)));
            let words = without_numbers(&format!(
                "{id:?} {:?} | {} | {} | {} | {}",
                part.role(),
                part.label().unwrap_or_default(),
                part.description().unwrap_or_default(),
                part.placeholder().unwrap_or_default(),
                part.value().unwrap_or_default()
            ));
            let timed = TIMED.iter().any(|name| id == Some(&(*name).into()));
            let place = (!timed).then(|| part.bounds());
            format!("{words} | {place:?}")
        });
        parts.collect()
    });
    said.sort();
    said
}

/// What `all` has that `others` doesn't, as often as it has it more.
fn besides(all: &[String], others: &[String]) -> Vec<String> {
    let mut others = others.to_vec();
    all.iter()
        .filter(|one| match others.iter().position(|other| other == *one) {
            Some(at) => {
                others.swap_remove(at);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

#[track_caller]
fn same(view: &str, says: &[String], wanted: &[String]) {
    let (stale, missing) = (besides(says, wanted), besides(wanted, says));
    assert!(
        stale.is_empty() && missing.is_empty(),
        "{view} says\n  {}\nand not\n  {}",
        stale.join("\n  "),
        missing.join("\n  ")
    );
}

fn speak(cx: &mut VisualTestContext, language: Option<Language>) {
    cx.update(|_, cx| state::update(cx, |settings| settings.language = language));
    cx.run_until_parked();
    cx.update(TestWindowExt::render_frame);
    cx.run_until_parked();
}

/// Opens a window twice and brings it to each of `views` with `show`: one window changes to the other language and back
/// on every view, and one is made in it. Fails where they aren't the same.
#[track_caller]
fn follows<W, V>(
    views: &[(&str, V)],
    mut open: impl FnMut() -> (VisualTestContext, W),
    show: impl Fn(&mut VisualTestContext, &W, &V),
) {
    let (mut cx, window) = open();
    let mut changed = Vec::new();
    for (name, view) in views {
        show(&mut cx, &window, view);
        let before = said(&mut cx);
        assert!(before.len() > 20, "{name}: the window has something to say");
        speak(&mut cx, Some(OTHER));
        changed.push(said(&mut cx));
        speak(&mut cx, None);
        same(&format!("{name}, back in English,"), &said(&mut cx), &before);
    }

    glint_model::i18n::speak(Some(OTHER));
    let (mut cx, window) = open();
    speak(&mut cx, Some(OTHER));
    for ((name, view), changed) in views.iter().zip(changed) {
        show(&mut cx, &window, view);
        same(name, &changed, &said(&mut cx));
    }
    speak(&mut cx, None);
    assert_eq!(i18n::language(), Language::En);
}

type Show = fn(&mut VisualTestContext, &Entity<Workspace>, &Files);

/// [`follows`] for the whole window with `files`' folder in it, and a file in each of the places that list some.
#[track_caller]
fn window_follows(cx: &mut TestAppContext, files: &Files, views: &[(&str, Show)]) {
    let open = || {
        let (cx, workspace, disk) = open_workspace_on(cx, files, false);
        for place in [RECYCLE_BIN, RECENT, GALLERY] {
            disk.folder(place, vec![file(&files.path(), "pic.bmp", 246, 0)]);
        }
        (cx, workspace)
    };
    follows(views, open, |cx, workspace, show| show(cx, workspace, files));
}

fn group_by(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, by: GroupBy) {
    cx.update(|_, cx| state::update(cx, |settings| settings.group_by = by));
    settle(cx, workspace, "the groups shown", |_| true);
}

#[gpui_kit::test]
fn a_folders_views_follow_the_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    window_follows(
        cx,
        &Files::new("speaks-views"),
        &[
            ("a text file chosen", |cx, workspace, files| {
                select(cx, workspace, files, &["notes.txt"]);
            }),
            ("a picture chosen", |cx, workspace, files| {
                select(cx, workspace, files, &["pic.bmp"]);
            }),
            ("several chosen", |cx, workspace, files| {
                select(cx, workspace, files, &["notes.txt", "pic.bmp"]);
            }),
            ("grouped by type", |cx, workspace, _| {
                group_by(cx, workspace, GroupBy::Type);
            }),
            ("grouped by date", |cx, workspace, _| {
                group_by(cx, workspace, GroupBy::Date);
            }),
            ("grouped by size", |cx, workspace, _| {
                group_by(cx, workspace, GroupBy::Size);
            }),
            ("the grid", |cx, workspace, _| {
                cx.dispatch_action(actions::GridView);
                settle(cx, workspace, "the grid shown", shows(Shown::Grid));
            }),
            // Of a folder in it: what is beside its own folder is the disk's, where other tests come and go.
            ("the columns", |cx, workspace, files| {
                go(cx, workspace, &files.join("src"));
                cx.dispatch_action(actions::ColumnsView);
                settle(cx, workspace, "the columns shown", |cx| {
                    shows(Shown::Columns)(cx) && !testing::has_id(cx, "columns-loading")
                });
            }),
            ("two panes", |cx, workspace, _| {
                cx.dispatch_action(actions::DualPane);
                settle(cx, workspace, "the second pane shown", |cx| {
                    testing::has_id(cx, ("pane", 1usize))
                });
            }),
            ("two panes compared", |cx, workspace, _| {
                cx.dispatch_action(actions::ComparePanes);
                settle(cx, workspace, "the panes compared", |_| true);
            }),
        ],
    );
}

#[gpui_kit::test]
fn the_places_follow_the_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    window_follows(
        cx,
        &Files::new("speaks-places"),
        &[
            ("a search", |cx, workspace, _| {
                cx.update(|_, cx| {
                    explorer::explorer(cx).update(cx, |explorer, cx| {
                        explorer.set_filter("notes", None, cx);
                        explorer.run_find("notes", &Wider::default(), cx).detach();
                    });
                });
                settle(cx, workspace, "what was found", |cx| testing::has(cx, "notes.txt"));
            }),
            ("the disk map", |cx, workspace, _| {
                cx.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::clear_find));
                settle(cx, workspace, "the folder again", |cx| testing::has(cx, "src"));
                cx.dispatch_action(actions::DiskUsage);
                // Another program measures, or can't here. It takes its time, and then other words are shown.
                settle(cx, workspace, "the folder measured", |cx| {
                    shows(Shown::DiskUsage)(cx) && !testing::has_id(cx, "disk-usage-working")
                });
            }),
            ("Time Machine", |cx, workspace, _| {
                cx.dispatch_action(actions::ToggleTimeMachine);
                settle(cx, workspace, "Time Machine shown", shows(Shown::TimeMachine));
            }),
            ("This PC", |cx, workspace, _| {
                // Time Machine is on for the tab, not the window: off again.
                cx.dispatch_action(actions::ToggleTimeMachine);
                go(cx, workspace, THIS_PC);
            }),
            ("the Recycle Bin", |cx, workspace, _| go(cx, workspace, RECYCLE_BIN)),
            ("the recent files", |cx, workspace, _| go(cx, workspace, RECENT)),
            ("the Gallery", |cx, workspace, _| go(cx, workspace, GALLERY)),
        ],
    );
}

#[gpui_kit::test]
fn every_page_of_settings_follows_the_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let pages = settings::Page::ALL.map(|page| (page.slot(), page));
    let open = || settings::tests::open_settings(cx, &Arc::new(settings::tests::Fake::new()), None);
    follows(&pages, open, |cx, view, page| {
        cx.update(|window, cx| view.update(cx, |view, cx| view.show_page(*page, window, cx)));
        cx.run_until_parked();
        if *page == settings::Page::Labels {
            // Another thread reads whether there was one.
            let read = i18n::translate("Nothing was imported in the last 30 days");
            testing::settle(cx, "the last import read", |cx| {
                cx.update(|window, cx| {
                    window.render_frame(cx);
                    window.elements().iter().any(|part| part.description() == Some(&*read))
                })
            });
        }
    });
}
