//! A file as a plugin shows it, over plugins whose code is the test's own.

use super::*;
use crate::components::preview::player::fake::plays_all;
use crate::persistence;
use crate::plugins::fake::{Code, Fake as Plugins, fake as plugins, lock};
use crate::plugins::making::fake::fake as maker;
use crate::plugins::reads_svgs;
use crate::plugins::settles::SETTLES;
use glint_core::plugins::{Event as Says, Stopped};
use glint_kit::testing::passes_on;
use glint_model::plugins::page::By;
use glint_model::plugins::wire::Spot;
use glint_model::plugins::{Agreed, Plugin};
use glint_model::store::AppState;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

/// "data" shows the rows of three types, which it has to read, and "sums" the columns of a table.
const DATA: &str = r#"{"name": "Data", "main": "main.js", "may": [{"read": "chosen", "why": "To show it"}],
    "previews": [{"label": "Rows", "call": "rows", "types": ["parquet", "zzqq", "csv", "mp4", "bmp"]}]}"#;
const SUMS: &str = r#"{"name": "Sums", "main": "main.js",
    "previews": [{"label": "Columns", "call": "columns", "types": ["csv"]}]}"#;

const WORDS: &str = r#"{"text": "Three rows"}"#;

/// The preview over these plugins, of which the person agreed to "data" if `is_agreed`.
fn env_with(cx: &mut TestAppContext, is_agreed: bool) -> (Env, Arc<Plugins>) {
    let mut env = setup(cx);
    let there = plugins(&[("data", DATA), ("sums", SUMS)]);
    env.visual.update(|window, cx| {
        window.activate_window();
        let data = Plugin::read("data", DATA).expect("a manifest without a fault");
        let agreed = is_agreed.then(|| (data.id.clone(), Agreed::to(&data.may, None)));
        let app = AppState {
            allowed_plugins: BTreeMap::from_iter(agreed),
            ..AppState::default()
        };
        persistence::init_with(cx, app);
        reads_svgs(cx);
        there.install(cx);
        // The item that is shown was looked at before there were any.
        let explorer = explorer::explorer(cx);
        explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
    });
    env.settle();
    (env, there)
}

/// Selects the file called `name`, and has the code that shows it begin.
fn begins(env: &mut Env, plugins: &Arc<Plugins>, name: &str) -> Arc<Code> {
    let path = env.path(name);
    let before = lock(&plugins.codes).len();
    env.explorer.update(&mut env.visual, |explorer, cx| {
        explorer.select_only(Some(Path::new(&path)), cx);
    });
    env.until("the plugin's code begins", |_| lock(&plugins.codes).len() > before);
    let code = plugins.code();
    assert_eq!(code.targets[0].path, Path::new(&path));
    code
}

#[gpui_kit::test]
fn a_plugin_shows_a_file_that_glint_has_no_preview_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    let code = begins(&mut env, &plugins, "rows.parquet");
    env.until("something says that it takes a while", |env| {
        env.has_id("preview-waiting")
    });
    code.shows(WORDS, &mut env.visual);
    env.settle();
    assert!(env.has_id("plugin-page") && !env.has_id("preview-waiting"));
    assert_eq!(views(&mut env), "Rows*, File, Hex");
    // The way to what Windows has for it, which is kept for other files too, and back.
    env.click("preview-views-1");
    assert_eq!(env.body(), Some(Body::Shell));
    assert!(code.is_over(), "nobody looks at it any more");
    env.select("blob.zzqq");
    assert_eq!(env.body(), Some(Body::Text));
    env.click("preview-views-0");
    env.until("its code runs again", |_| lock(&plugins.codes).len() == 2);
}

/// What is on the page goes first. The menu of the file that is shown opens where the page has none.
#[gpui_kit::test]
fn a_row_on_the_page_has_its_own_menu_and_not_that_of_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    let code = begins(&mut env, &plugins, "rows.parquet");
    let page = r#"[{"id": "words", "text": "Three rows"}, {"id": "files", "table": {"columns": ["Name", "Size"],
        "rows": [[{"file": "b.txt", "path": "C:\\Data\\b.txt"}, "5"]]}}]"#;
    code.shows(page, &mut env.visual);
    env.settle();
    let of_the_row = ["Open", "Open file location", "Copy path", "Copy name"];
    let entries = |env: &mut Env| -> Vec<String> {
        let entries = env.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find_all_by_role(Role::MenuItem)
        });
        let names = entries.iter().filter_map(|entry| entry.label().map(str::to_owned));
        names.collect()
    };
    let cell = testing::element(&mut env.visual, "b.txt").expect("it is in the table");
    env.right_click_on(&cell);
    assert_eq!(entries(&mut env), of_the_row);
    assert!(env.rows().is_empty(), "there is one menu");
    env.press("escape");
    env.right_click("preview-name");
    assert_ne!(env.rows(), Vec::<String>::new());
    env.press("escape");
    // With the keyboard on the row, and with none on it.
    env.visual.simulate_click(cell.bounds().center(), Modifiers::default());
    for key in ["menu", "shift-f10"] {
        env.press(key);
        assert_eq!(entries(&mut env), of_the_row, "{key}");
        env.press("escape");
    }
    env.focus_first();
    env.press("shift-f10");
    assert_ne!(env.rows(), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_view_of_a_plugin_stands_behind_those_of_glint(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    env.select("table.csv");
    assert_eq!(env.body(), Some(Body::Table));
    assert_eq!(views(&mut env), "Table*, Text, Hex, Rows, Columns");
    assert!(lock(&plugins.codes).is_empty());
    env.click("preview-views-3");
    env.until("its code runs", |_| !lock(&plugins.codes).is_empty());
    plugins.code().shows(WORDS, &mut env.visual);
    env.settle();
    assert_eq!(views(&mut env), "Table, Text, Hex, Rows*, Columns");
}

/// Glint downloads nothing before somebody says yes to it.
#[gpui_kit::test]
fn without_what_runs_it_a_plugin_offers_to_download_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    plugins.has_engine.store(false, Ordering::Relaxed);
    env.visual.update(|_, cx| crate::plugins::look_again(cx));
    env.select("rows.parquet");
    assert_eq!(env.body(), Some(Body::Shell), "it doesn't come first");
    env.click("preview-views-2");
    env.settle();
    assert!(env.has("The plugin “Data” needs Deno, which runs its code."));
    env.click("preview-plugin-allow");
    env.visual.executor().advance_clock(SETTLES);
    env.click("plugin-allow");
    assert!(plugins.engine_ends(Ok(())));
    env.until("its code runs", |_| !lock(&plugins.codes).is_empty());
}

/// The file is shown by the new code, and what there was stays until then.
#[gpui_kit::test]
fn who_makes_a_plugin_sees_what_a_change_comes_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    let maker = env.visual.update(|_, cx| maker("data", DATA, cx));
    let before = begins(&mut env, &plugins, "rows.parquet");
    before.shows(WORDS, &mut env.visual);
    env.settle();
    maker.saves("data", &mut env.visual);
    assert!(before.is_over() && env.has_id("plugin-page"));
    let spot = Spot {
        file: "main.ts".into(),
        line: 4,
        column: 1,
    };
    let broken = Stopped::BrokenAt(spot.clone(), "rows is not defined".into());
    plugins.code().says(Says::Over(Err(broken)), &mut env.visual);
    env.settle();
    assert!(env.has("Three rows"), "it is still there to look at");
    env.click("plugin-edit");
    assert_eq!(maker.edited(), [("data".to_owned(), Some(spot))]);
    maker.saves("data", &mut env.visual);
    plugins.code().shows(r#"{"text": "Four rows"}"#, &mut env.visual);
    env.settle();
    assert!(env.has("Four rows") && !env.has("Three rows") && !env.has_id("plugin-edit"));
    assert_eq!(lock(&plugins.codes).len(), 3);
}

/// Nobody who goes through a folder is asked anything, and nothing runs that they didn't agree to.
#[gpui_kit::test]
fn a_plugin_nobody_agreed_to_asks_with_a_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, false);
    env.select("rows.parquet");
    assert_eq!(env.body(), Some(Body::Shell));
    assert_eq!(plugins.asked(), []);
    env.click("preview-views-2");
    env.settle();
    assert!(env.has("The plugin “Data” shows this file once you allow it."));
    assert_eq!(env.element("Allow…").role(), Some(Role::Button));
    assert!(!env.dialog_open());
    env.click("preview-plugin-allow");
    assert!(env.has_id("plugin-question"));
    let allow = |env: &mut Env| {
        testing::by_id(&mut env.visual, "plugin-allow")
            .label()
            .map(str::to_owned)
    };
    assert_eq!(allow(&mut env).as_deref(), Some("Allow"), "nothing waits to run");
    let settles = |env: &mut Env| {
        testing::frames(&mut env.visual);
        env.executor.advance_clock(SETTLES);
    };
    settles(&mut env);
    env.press("escape");
    assert!(!env.dialog_open() && env.has_id("preview-plugin-asks"));
    env.click("preview-plugin-allow");
    settles(&mut env);
    env.click("plugin-allow");
    env.until("its code runs", |_| !lock(&plugins.codes).is_empty());
    plugins.code().shows(WORDS, &mut env.visual);
    env.settle();
    assert!(env.has_id("plugin-page") && !env.dialog_open());
}

#[gpui_kit::test]
fn what_went_wrong_is_said_and_can_be_tried_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    let code = begins(&mut env, &plugins, "rows.parquet");
    code.says(Says::Over(Err(Stopped::Said("It is damaged.".into()))), &mut env.visual);
    env.settle();
    assert!(env.has("Can't show this file · It is damaged."));
    env.click("preview-try-again");
    env.until("its code runs again", |_| lock(&plugins.codes).len() == 2);
    plugins.code().says(Says::Over(Ok(())), &mut env.visual);
    env.settle();
    assert!(env.has("Can't show this file · There was nothing to show."));
}

/// The keys go to the page and to its rows, and Escape gives the keyboard back before the window hears of it.
#[gpui_kit::test]
fn the_keys_of_the_pane_reach_a_plugins_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    let code = begins(&mut env, &plugins, "rows.parquet");
    let rows: Vec<String> = (0..300).map(|n| format!(r#"["{n}"]"#)).collect();
    let fields = r#"{"id": "f", "form": [{"id": "name", "label": "Called", "kind": "text"}]}"#;
    let table = format!(
        r#"{{"id": "t", "table": {{"columns": ["Name"], "rows": [{}]}}}}"#,
        rows.join(",")
    );
    code.shows(&format!("[{fields}, {table}]"), &mut env.visual);
    code.says(Says::Done, &mut env.visual);
    env.settle();
    let view = env.entry_view().expect("an item is shown");
    let page = |env: &mut Env, page| view.update(&mut env.visual, |view, cx| view.page(page, cx));
    assert!(!page(&mut env, Page::Up));
    assert!(page(&mut env, Page::Down), "the rows go on");
    assert!(page(&mut env, Page::Up));
    let has_keyboard = |env: &mut Env| testing::element(&mut env.visual, "Called").and_then(|field| field.focused());
    testing::click_label(&mut env.visual, "Called");
    assert_eq!(has_keyboard(&mut env), Some(true));
    assert!(!passes_on(&mut env.visual, "escape"));
    assert_eq!(has_keyboard(&mut env), Some(false));
    assert!(passes_on(&mut env.visual, "escape"), "nothing on the page needs it");
    for key in STEPS {
        assert!(
            passes_on(&mut env.visual, key),
            "{key} leads to another file in Quick Look alone"
        );
    }
    assert_eq!(env.header().as_deref(), Some("rows.parquet"));
    // From where the keyboard is, once a button has the key.
    let button = r#"{"buttons": [{"label": "Back", "press": "back", "keys": "Escape"}]}"#;
    code.shows(&format!("[{fields}, {table}, {button}]"), &mut env.visual);
    env.settle();
    env.visual.executor().advance_clock(SETTLES);
    testing::click_label(&mut env.visual, "Called");
    assert_eq!(has_keyboard(&mut env), Some(true));
    assert!(!passes_on(&mut env.visual, "escape"));
    assert_eq!(code.pressed(), ["back"]);
}

/// A plugin preview can be toggled right on top of a live video or picture without replacing it, persists across media
/// files, expands into the full view, and closes cleanly.
#[gpui_kit::test]
fn a_plugin_preview_toggles_over_video_and_picture_previews(cx: &mut TestAppContext) {
    use super::super::player::Kind;

    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    env.select("movie.mp4");
    assert_eq!(env.body(), Some(Body::Player(Kind::Video)));
    assert!(env.has_id("preview-overlay"));
    assert!(!env.has_id("preview-overlay-card"));
    assert!(lock(&plugins.codes).is_empty(), "off by default");

    // Toggle overlay on top of the video player.
    env.click("preview-overlay");
    env.until("the overlay's code runs", |_| !lock(&plugins.codes).is_empty());
    plugins.code().shows(WORDS, &mut env.visual);
    env.settle();
    assert_eq!(env.body(), Some(Body::Player(Kind::Video)), "player stays mounted");
    assert!(env.has_id("preview-overlay-card"));
    assert!(env.has("Three rows"));

    // Overlay persists across another supported media file (a picture), hides on plain text, and returns on video.
    let before = lock(&plugins.codes).len();
    env.select("photo.bmp");
    env.until("overlay runs for the picture", |_| lock(&plugins.codes).len() > before);
    plugins.code().shows(WORDS, &mut env.visual);
    env.settle();
    assert_eq!(env.body(), Some(Body::Picture));
    assert!(env.has_id("preview-overlay-card"));

    env.select("notes.txt");
    assert_eq!(env.body(), Some(Body::Text));
    assert!(!env.has_id("preview-overlay"));
    assert!(!env.has_id("preview-overlay-card"));

    let before = lock(&plugins.codes).len();
    env.select("movie.mp4");
    env.until("overlay returns on video", |_| lock(&plugins.codes).len() > before);
    plugins.code().shows(WORDS, &mut env.visual);
    env.settle();
    assert!(env.has_id("preview-overlay-card"));

    // Expand from overlay into the full plugin tab, then toggle back to overlay over video.
    let before = lock(&plugins.codes).len();
    env.click("preview-overlay-expand");
    env.until("full view runs", |_| lock(&plugins.codes).len() > before);
    plugins.code().shows(WORDS, &mut env.visual);
    env.settle();
    assert!(matches!(env.body(), Some(Body::Plugin(_))));
    assert!(!env.has_id("preview-overlay-card"));

    let before = lock(&plugins.codes).len();
    env.click("preview-overlay");
    env.until("overlay runs again over video", |_| lock(&plugins.codes).len() > before);
    plugins.code().shows(WORDS, &mut env.visual);
    env.settle();
    assert_eq!(env.body(), Some(Body::Player(Kind::Video)));
    assert!(env.has_id("preview-overlay-card"));

    // Closing from inside the card leaves the video unobstructed.
    env.click("preview-overlay-close");
    env.settle();
    assert_eq!(env.body(), Some(Body::Player(Kind::Video)));
    assert!(!env.has_id("preview-overlay-card"));
}

/// Issue #155: the video plays in the place of its cover, under what the plugin says of it.
#[gpui_kit::test]
fn a_plugin_preview_stays_over_a_video_whose_cover_is_pressed(cx: &mut TestAppContext) {
    use super::super::player::Kind;

    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    let _stop = env.visual.update(|_, cx| plays_all(cx));
    env.show_as(View::Cover);
    env.select("movie.mp4");
    env.click("preview-overlay");
    env.until("the overlay's code runs", |_| !lock(&plugins.codes).is_empty());
    plugins.code().shows(WORDS, &mut env.visual);
    env.settle();
    assert_eq!(env.body(), Some(Body::Cover), "the view chosen for videos stays");
    assert!(env.has("Three rows"));

    env.click("player-play");
    env.settle();
    assert_eq!(env.body(), Some(Body::Player(Kind::Video)));
    assert!(env.has("Three rows"));
    assert_eq!(lock(&plugins.codes).len(), 1, "its code went on");
    env.click("preview-overlay");
    env.settle();
    assert!(!env.has_id("preview-overlay-card"));
    assert_eq!(env.body(), Some(Body::Player(Kind::Video)), "and so did the video");
}

/// Pressing I in Quick Look toggles the plugin preview overlay over the active picture or video.
#[gpui_kit::test]
fn quick_look_toggles_the_plugin_overlay_with_i(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    env.select("photo.bmp");
    env.look();
    assert!(env.has_id("quick-look-overlay"));
    assert!(!env.has_id("quick-look-overlay-card"));

    env.press("i");
    env.until("overlay runs in Quick Look", |_| !lock(&plugins.codes).is_empty());
    plugins.code().shows(WORDS, &mut env.visual);
    env.settle();
    assert!(env.has_id("quick-look-overlay-card"));
    assert!(env.has("Three rows"));

    env.press("i");
    env.settle();
    assert!(!env.has_id("quick-look-overlay-card"));
}

/// The keys that Quick Look goes through the files with.
const STEPS: [&str; 6] = ["left", "right", "up", "down", "home", "end"];

/// Quick Look on the first of five files, of which a plugin shows the third one.
fn look_at_five(cx: &mut TestAppContext) -> (Env, Arc<Plugins>) {
    let (mut env, plugins) = env_with(cx, true);
    env.open_folder("five", |dir| {
        ["a.txt", "b.txt", "c.parquet", "d.txt", "e.txt"]
            .map(|name| file(dir, name, 10, 1))
            .to_vec()
    });
    env.select("a.txt");
    env.look();
    (env, plugins)
}

/// Goes to the third file, of which the plugin shows this `page`.
fn goes_to_page(env: &mut Env, plugins: &Arc<Plugins>, page: &str) {
    let code = begins(env, plugins, "c.parquet");
    code.shows_with(page, &[255; 32], &mut env.visual);
    code.says(Says::Done, &mut env.visual);
    env.settle();
}

/// Goes with Tab to the first thing on the page.
fn tabs_onto_page(env: &mut Env) {
    env.until("the keyboard is on the page", |env| {
        env.press("tab");
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            window.context_stack().iter().any(|part| part.contains("PluginPage"))
        })
    });
}

/// A field called `name` with so many choices that they are in a list which opens.
fn choices(name: &str, count: usize) -> String {
    let each: Vec<String> = (1..=count).map(|n| format!(r#""{name} {n}""#)).collect();
    format!(
        r#"{{"id": "{name}", "kind": "choice", "value": "{name} 2", "of": [{}]}}"#,
        each.join(",")
    )
}

/// What is in this picture can be dragged.
const MAP: &str = r#"{"picture": {"bytes": [0, 32], "width": 4, "height": 2, "drag": "drag"}}"#;

/// Issue 14 of glint-plugins: a press on the page gives it the keyboard, and is no wish to stay on the file.
#[gpui_kit::test]
fn quick_look_goes_on_from_a_plugins_page_that_was_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = look_at_five(cx);
    for (key, leads_to) in [("right", "d.txt"), ("home", "a.txt")] {
        goes_to_page(&mut env, &plugins, WORDS);
        env.click("plugin-page");
        let page = testing::by_id(&mut env.visual, "plugin-page");
        assert_eq!(page.focused(), Some(true));
        assert_eq!(env.after(key).as_deref(), Some(leads_to), "{key}");
    }
    assert_eq!(env.after("escape"), None, "the box has the keyboard again");
}

#[gpui_kit::test]
fn what_has_no_use_for_a_key_on_a_plugins_page_leaves_it_to_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = look_at_five(cx);
    let tabs = r#"{"tabs": {"open": 0, "each": [{"label": "One"}, {"label": "Two"}], "change": "tab"}}"#;
    let switch = r#"{"form": [{"id": "f", "kind": "switch", "value": true}]}"#;
    let line = r#"{"form": [{"id": "f", "kind": "text", "value": "ab"}]}"#;
    let list = format!(r#"{{"form": [{}]}}"#, choices("Few", 8));
    for (page, key, leads_to) in [
        (switch, "right", "d.txt"),
        (tabs, "left", "b.txt"),
        (&list, "home", "a.txt"),
        (MAP, "end", "e.txt"),
        // There is nothing above or below a line of text.
        (line, "up", "b.txt"),
        (line, "down", "d.txt"),
    ] {
        goes_to_page(&mut env, &plugins, page);
        tabs_onto_page(&mut env);
        assert_eq!(env.after(key).as_deref(), Some(leads_to), "{key} on {page}");
    }
}

#[gpui_kit::test]
fn what_has_a_use_for_a_key_on_a_plugins_page_keeps_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = look_at_five(cx);
    let page = format!(
        r#"[{{"form": [
            {{"id": "size", "kind": "slider", "value": 50, "min": 0, "max": 100}},
            {{"id": "line", "kind": "text", "value": "ab"}},
            {}, {}
        ]}},
        {{"tiles": {{"each": [{{"title": "1"}}, {{"title": "2"}}], "open": "look"}}}},
        {MAP},
        {{"table": {{"columns": ["Name"], "rows": [["One"], ["Two"]]}}}},
        {{"form": [{{"id": "lines", "kind": "text", "lines": 3, "value": "a\nb"}}]}}]"#,
        choices("Few", 8),
        choices("Many", 20)
    );
    goes_to_page(&mut env, &plugins, &page);
    tabs_onto_page(&mut env);
    let list = ["down", "left", "right", "home", "end", "up", "down", "escape"];
    for (role, keys) in [
        (Role::Slider, STEPS.as_slice()),
        // At the ends of its text too.
        (Role::TextInput, &["home", "left", "end", "right"]),
        // The first key opens it, and the last one closes it. The longer one has a box to find a choice in.
        (Role::ComboBox, &list),
        (Role::ComboBox, &list),
        (Role::ListBox, &STEPS),
        (Role::Image, &["left", "right", "up", "down"]),
        (Role::Grid, &STEPS),
        (
            Role::MultilineTextInput,
            &["up", "home", "left", "down", "end", "right"],
        ),
    ] {
        let has_keyboard = env.visual.update(|window, cx| {
            window.render_frame(cx);
            let each = window.find_all_by_role(role);
            each.iter().any(ElementSnapshot::has_keyboard)
        });
        // A picture doesn't tell that it has the keyboard. What comes after it does.
        assert!(has_keyboard || role == Role::Image, "{role:?}");
        for key in keys {
            assert_eq!(env.after(key).as_deref(), Some("c.parquet"), "{key} on {role:?}");
        }
        env.press("tab");
    }
}

#[gpui_kit::test]
fn the_other_keys_of_quick_look_do_on_a_plugins_page_what_they_did(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = look_at_five(cx);
    let rows: Vec<String> = (0..300).map(|n| format!(r#"["{n}"]"#)).collect();
    let page = format!(
        r#"[{{"note": "Above the rows"}}, {{"table": {{"columns": ["Name"], "rows": [{}]}}}}]"#,
        rows.join(",")
    );
    goes_to_page(&mut env, &plugins, &page);
    let note = env.element("Above the rows").bounds().center();
    env.visual.simulate_click(note, Modifiers::default());
    for key in ["enter", "space"] {
        assert!(passes_on(&mut env.visual, key), "{key}");
        assert_eq!(env.looked_at().as_deref(), Some("c.parquet"), "{key}");
    }
    for key in ["pagedown", "pagedown", "pageup"] {
        env.press(key);
    }
    let looked = env.looked();
    let mut goes_up = || looked.update(&mut env.visual, |view, cx| view.page(Page::Up, cx));
    assert!(goes_up(), "two pages down and one up");
    assert!(!goes_up());
    let on = env.after("escape");
    assert_eq!(on.as_deref(), Some("c.parquet"), "it gives the keyboard to the box");
    env.press("escape");
    assert!(!env.dialog_open());
}

/// The box stays as high as it is, whatever is on the page: its header and the strip under the page are in sight.
#[gpui_kit::test]
fn a_plugins_page_that_is_higher_than_quick_look_scrolls_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = look_at_five(cx);
    let notes: Vec<String> = (1..=80).map(|n| format!(r#"{{"note": "Note {n}"}}"#)).collect();
    goes_to_page(&mut env, &plugins, &format!("[{}]", notes.join(",")));
    let is_in_sight = |env: &mut Env| {
        let window = env.visual.update(|window, _| window.viewport_size());
        let parts = ["quick-look", "quick-look-header", "quick-look-below"];
        let [look, header, strip] = parts.map(|part| testing::bounds_of(&mut env.visual, part));
        assert!(
            look.top() >= px(0.) && look.bottom() <= window.height,
            "{look:?} in {window:?}"
        );
        assert!(
            header.top() >= look.top() && strip.bottom() <= look.bottom(),
            "{header:?} and {strip:?} in {look:?}"
        );
    };
    is_in_sight(&mut env);
    let first = |env: &mut Env| env.element("Note 1").bounds().top();
    let at_rest = first(&mut env);
    for is_on_page in [false, true] {
        if is_on_page {
            env.click("plugin-page");
        }
        let page = testing::by_id(&mut env.visual, "plugin-page");
        assert_eq!(page.focused(), Some(is_on_page));
        env.press("pagedown");
        assert!(first(&mut env) < at_rest, "the keyboard is on the page: {is_on_page}");
        env.press("pageup");
        assert_eq!(first(&mut env), at_rest, "the keyboard is on the page: {is_on_page}");
    }
    env.click("quick-look-maximize");
    is_in_sight(&mut env);
}

/// Ctrl and an arrow go on in what plays, and nothing does here.
#[gpui_kit::test]
fn ctrl_and_an_arrow_move_a_plugins_picture_aside_in_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = look_at_five(cx);
    let map = r#"{"picture": {"bytes": [0, 32], "width": 4, "height": 2, "pan": "pan"}}"#;
    goes_to_page(&mut env, &plugins, map);
    tabs_onto_page(&mut env);
    for (key, by) in [("ctrl-right", By::Pan(0.05, 0.)), ("ctrl-left", By::Pan(-0.05, 0.))] {
        assert_eq!(env.after(key).as_deref(), Some("c.parquet"), "{key}");
        let code = plugins.code();
        assert_eq!(code.pressed().last().map(String::as_str), Some("pan"), "{key}");
        assert_eq!(code.last().by, Some(by), "{key}");
        code.ends(Ok(()), &mut env.visual);
    }
}

/// The page over a picture or a video is a plugin's too.
#[gpui_kit::test]
fn quick_look_goes_on_from_a_plugins_page_over_a_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut env, plugins) = env_with(cx, true);
    let photo = bmp(4, 2, [1, 2, 3]);
    env.open_files("photos", &[("a.bmp", &photo), ("b.txt", b"text")]);
    env.select("a.bmp");
    env.look();
    env.press("i");
    env.until("its code begins", |_| !lock(&plugins.codes).is_empty());
    // The pane under it has such a page as well.
    let codes = lock(&plugins.codes).clone();
    for code in codes {
        code.shows(WORDS, &mut env.visual);
    }
    env.settle();
    env.click_in_look("plugin-page");
    assert_eq!(env.after("right").as_deref(), Some("b.txt"));
}
