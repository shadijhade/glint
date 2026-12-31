//! Tests of the plugins' dialogs, over plugins whose code is the test's own.

use super::*;
use crate::explorer::{self, Explorer, fake::FakeDisk};
use crate::persistence;
use crate::plugins::fake::{Code, FOLDER, Fake, fake, lock};
use crate::plugins::reads_svgs;
use crate::plugins::settles::SETTLES;
use crate::testing::{self, Host, has_id};
use glint_core::plugins::{Event, Stopped, Wish};
use glint_model::plugins::wire::Press;
use glint_model::store::AppState;
use gpui_kit::test::{ElementSnapshot, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext, point};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

mod engine;
mod fields;
mod keys;
mod making;
mod menu;
mod page;
mod question;
mod shown;
mod sides;
mod table;
mod tiles;
mod wishes;

/// Beside a dialog, and below the title bar, where a press never closes one.
const BESIDE: Point<Pixels> = point(px(2.), px(300.));

/// "sorts" has the commands "Sort 1" to "Sort 50", "reader" and "pages" have code, and the others run the lines "Halve"
/// and "Sort".
fn plugins() -> Arc<Fake> {
    let sorts = Vec::from_iter((1..=50).map(|n| format!(r#"{{"label": "Sort {n}", "run": "sort.exe {{paths}}"}}"#)));
    let runs = r#"{"commands": [
        {"label": "Halve", "run": "powershell.exe -File {plugin}/half.ps1 {paths}", "types": ["png"]},
        {"label": "Sort", "run": "sort.exe {paths}"}]}"#;
    fake(&[
        ("sorts", &format!(r#"{{"commands": [{}]}}"#, sorts.join(","))),
        ("reader", &reader("")),
        (
            "pages",
            r#"{"name": "Seiten", "main": "main.js", "words": {"en": {"Seiten": "Pages"}}, "commands": [
                {"label": "Show", "call": "show"}, {"label": "Tell", "call": "tell"}]}"#,
        ),
        ("picture-tools", runs),
        ("word-tools", runs),
    ])
}

/// The manifest of "reader", which may do this `more`.
fn reader(more: &str) -> String {
    format!(
        r#"{{"name": "Reader", "main": "main.js", "commands": [{{"label": "Look", "call": "look"}}],
            "may": [{{"read": "chosen", "why": "To show what is in them"}}{more}]}}"#
    )
}

fn window(cx: &mut TestAppContext, is_downloaded: bool) -> (VisualTestContext, Arc<Fake>) {
    let fake = plugins();
    fake.is_downloaded.store(is_downloaded, Ordering::Relaxed);
    cx.update(|cx| {
        testing::init(cx);
        let allowed_plugins = BTreeMap::from([("pages".to_owned(), Agreed::default())]);
        let app = AppState {
            allowed_plugins,
            ..AppState::default()
        };
        persistence::init_with(cx, app);
        reads_svgs(cx);
        fake.install(cx);
    });
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    (visual, fake)
}

/// A window with an explorer in the folder at `path`.
fn explorer_at(cx: &mut VisualTestContext, path: &str) -> Entity<Explorer> {
    cx.update(|_, cx| {
        let disk = FakeDisk::new();
        disk.folder(path, Vec::new());
        explorer::init_with(cx, disk.source());
        explorer::explorer(cx)
    })
}

/// Chooses `label` of `plugin` in a menu.
fn choose_of(cx: &mut VisualTestContext, plugin: &str, label: &str) {
    cx.update(|window, cx| {
        let title = label.to_owned().into();
        run(plugin.into(), label.into(), title, Arc::new([]), window, cx);
    });
    cx.run_until_parked();
}

/// A window in which "Show" of "Pages" was chosen, and the code that runs for it.
fn chosen(cx: &mut TestAppContext) -> (VisualTestContext, Arc<Code>) {
    let (mut visual, fake) = window(cx, false);
    choose_of(&mut visual, "pages", "Show");
    (visual, fake.code())
}

/// A window with the page that `json` is, which nothing keeps a press from any more.
fn page(cx: &mut TestAppContext, json: &str) -> (VisualTestContext, Arc<Code>) {
    let (mut visual, code) = chosen(cx);
    code.shows_first(json, &mut visual);
    (visual, code)
}

fn has_dialog(cx: &mut VisualTestContext) -> bool {
    cx.update(Window::has_active_dialog)
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    has_id(cx, "plugin-page")
}

/// The elements called `id`, if there are any.
fn found(cx: &mut VisualTestContext, id: &'static str) -> Option<ElementSnapshot> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id)
    })
}

/// What a screen reader is told the element is called.
fn label_of(cx: &mut VisualTestContext, id: &'static str) -> Option<String> {
    found(cx, id).and_then(|element| element.label().map(str::to_owned))
}

/// Types `text` where the keyboard is.
fn types(cx: &mut VisualTestContext, text: &str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.input(text, cx);
    });
    cx.run_until_parked();
}
