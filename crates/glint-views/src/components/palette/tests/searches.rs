//! What the searches of plugins find, over plugins that the test answers for.

use super::super::searches::PAUSE;
use super::*;
use crate::persistence;
use crate::plugins::fake::{Asked, Fake, Sends, leads_on, lock};
use crate::plugins::settles::SETTLES;
use crate::plugins::{Answer, Leads};
use glint_core::plugins::Error;
use glint_model::plugins::{Agreed, Plugin};
use std::path::PathBuf;

/// "projects" answers to every text, and "npm" to what begins with "npm".
const PROJECTS: &str = r#"{"name": "Projects", "main": "main.js",
    "search": [{"label": "Projects", "call": "find"}]}"#;
const PACKAGES: &str = r#"{"name": "Node", "main": "main.js",
    "search": [{"label": "Packages", "call": "find", "keyword": "npm"}],
    "may": [{"reach": ["registry.npmjs.org"], "why": "To find packages"}]}"#;

/// The palette, open over both plugins, of which the person agreed to these.
fn over(cx: &mut TestAppContext, agreed: &[(&str, &str)]) -> (World, Arc<Fake>) {
    let mut w = world(cx);
    let plugins = fake(&[("projects", PROJECTS), ("npm", PACKAGES)]);
    w.cx.update(|window, cx| {
        window.activate_window();
        persistence::init_with(cx, AppState::default());
        persistence::update_app(cx, |app| {
            for (id, manifest) in agreed {
                let plugin = Plugin::read(id, manifest).expect("a manifest without a fault");
                app.allowed_plugins
                    .insert((*id).to_owned(), Agreed::to(&plugin.may, None));
            }
        });
        plugins.install(cx);
        look_again(cx);
    });
    w.cx.run_until_parked();
    w.open();
    (w, plugins)
}

/// The text that a search is asked for next, and what waits for its answer.
fn asked(plugins: &Fake) -> Option<(String, Sends<Option<Vec<Answer>>>)> {
    plugins.next_list().map(|asked| match asked {
        Asked::Search(label, text, sends) => (format!("{label}: {text}"), sends),
        Asked::Thumbnail(..) | Asked::Columns(..) | Asked::Marks(..) | Asked::Around(..) => {
            panic!("no list needs these")
        }
    })
}

/// Types `text`, and gives what is asked for once nobody types any more.
fn types(w: &mut World, plugins: &Fake, text: &str) -> (String, Sends<Option<Vec<Answer>>>) {
    w.type_text(text);
    w.cx.executor().advance_clock(PAUSE);
    w.cx.run_until_parked();
    asked(plugins).unwrap_or_else(|| panic!("nobody was asked for {text}"))
}

fn answers(w: &mut World, sends: &Sends<Option<Vec<Answer>>>, found: Vec<Answer>) {
    assert!(sends.try_send(Ok(Some(found))).is_ok(), "it is waited for");
    w.cx.run_until_parked();
}

/// An item that was found.
fn item(path: &str, is_folder: bool) -> Answer {
    Answer {
        title: glint_model::paths::base_name(path).to_owned(),
        detail: Some(path.into()),
        leads_to: Leads::Item {
            path: path.into(),
            is_folder,
        },
    }
}

/// All that is listed, with a star at what Enter takes and a colon behind each heading.
fn lines(w: &mut World) -> Vec<String> {
    w.palette().read_with(&w.cx, |palette, _| {
        let line = |row: &Row| match row {
            Row::Header(text) => format!("{text}:"),
            Row::Item(at) => {
                let star = if *at == palette.active { "*" } else { "" };
                format!("{}{star}", palette.results[*at].label)
            }
        };
        palette.rows.iter().map(line).collect()
    })
}

#[gpui_kit::test]
fn what_a_plugin_finds_stands_below_the_commands(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, plugins) = over(cx, &[("projects", PROJECTS)]);
    w.type_text("down");
    assert!(asked(&plugins).is_none(), "more may be typed");
    let own = lines(&mut w);
    assert_eq!(own[0], "Downloads*");
    w.cx.executor().advance_clock(PAUSE);
    w.cx.run_until_parked();
    let (text, sends) = asked(&plugins).expect("nobody types");
    assert_eq!(text, "Projects: down");
    let found = vec![item(r"D:\work\downloader", true), item(r"D:\work\down.txt", false)];
    answers(&mut w, &sends, found);
    let mut all = own;
    all.extend(["Projects:", "downloader", "down.txt"].map(str::to_owned));
    assert_eq!(lines(&mut w), all);
    // Typed on: what was found stays until there is something else.
    w.type_text("l");
    assert!(lines(&mut w).contains(&"downloader".to_owned()));
    w.cx.executor().advance_clock(PAUSE);
    w.cx.run_until_parked();
    let (text, sends) = asked(&plugins).expect("nobody types");
    assert_eq!(text, "Projects: downl");
    assert!(sends.try_send(Err(Error::NotRead)).is_ok(), "it is waited for");
    w.cx.run_until_parked();
    let left = lines(&mut w);
    assert_eq!(left[0], "Downloads*");
    assert!(
        !left.iter().any(|line| line == "Projects:" || line == "downloader"),
        "{left:?}"
    );
}

#[gpui_kit::test]
fn what_nobody_waits_for_any_more_is_not_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, plugins) = over(cx, &[("projects", PROJECTS)]);
    let (_, first) = types(&mut w, &plugins, "qzx");
    assert!(w.has("Searching…") && !w.has("Nothing matches “qzx”"));
    let (text, second) = types(&mut w, &plugins, "q");
    assert_eq!(text, "Projects: qzxq");
    assert!(first.is_closed(), "the first call ends");
    answers(&mut w, &second, vec![]);
    assert!(w.has("Nothing matches “qzxq”"));
    let (_, last) = types(&mut w, &plugins, "z");
    w.press("escape");
    assert!(!w.is_open() && last.is_closed());
}

/// Enter takes nothing before the search has answered: it would be something else than what was asked for.
#[gpui_kit::test]
fn a_keyword_asks_its_search_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, plugins) = over(cx, &[("projects", PROJECTS), ("npm", PACKAGES)]);
    let (text, sends) = types(&mut w, &plugins, "npm down");
    assert_eq!(text, "Packages: down");
    assert!(asked(&plugins).is_none());
    assert!(w.has("Searching…"));
    w.press("enter");
    assert!(w.is_open());
    answers(
        &mut w,
        &sends,
        vec![item(r"D:\down", true), item(r"D:\downshift", true)],
    );
    assert_eq!(lines(&mut w), ["Packages · Node:", "down*", "downshift"]);
    // The letters after the keyword are what was looked for.
    let looked_for = w
        .palette()
        .read_with(&w.cx, |palette, _| palette.results[0].found_for.clone());
    assert_eq!(looked_for.as_deref(), Some("down"));
    // One that found nothing leaves the text to Glint.
    let (_, sends) = types(&mut w, &plugins, "x");
    answers(&mut w, &sends, vec![]);
    assert!(w.has("Nothing matches “npm downx”"));
}

#[gpui_kit::test]
fn what_was_found_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, plugins) = over(cx, &[("projects", PROJECTS)]);
    let (_, sends) = types(&mut w, &plugins, "qzx");
    answers(
        &mut w,
        &sends,
        vec![item(DOCUMENTS, true), leads_on(&plugins, "A page")],
    );
    w.press("enter");
    w.settle(|w| w.path() == DOCUMENTS);
    w.open();
    let (_, sends) = types(&mut w, &plugins, "qzx");
    answers(
        &mut w,
        &sends,
        vec![item(DOCUMENTS, true), leads_on(&plugins, "A page")],
    );
    w.press("down");
    w.press("enter");
    let code = plugins.code();
    code.shows_first(
        r#"{"title": "Of the plugin", "blocks": [{"text": "Words"}]}"#,
        &mut w.cx,
    );
    testing::frames(&mut w.cx);
    assert!(testing::has_id(&mut w.cx, "plugin-page"));
    w.press("escape");
    assert!(code.is_over());
}

#[gpui_kit::test]
fn nothing_is_asked_of_a_plugin_before_the_person_agreed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, plugins) = over(cx, &[]);
    w.type_text("packages");
    w.cx.executor().advance_clock(PAUSE);
    w.cx.run_until_parked();
    assert!(asked(&plugins).is_none());
    // Whoever doesn't know the keyword finds it by what it is for.
    assert_eq!(w.results()[0], "Packages");
    w.press("enter");
    testing::frames(&mut w.cx);
    assert!(testing::has_id(&mut w.cx, "plugin-question"));
    w.cx.executor().advance_clock(SETTLES);
    testing::click(&mut w.cx, "plugin-allow");
    w.cx.run_until_parked();
    assert!(lock(&plugins.codes).is_empty(), "there is nothing to run");
    w.open();
    w.type_text("packages");
    w.press("enter");
    assert!(w.is_open(), "the keyword is in the box");
    let typed = w.palette().read_with(&w.cx, |palette, _| palette.query.clone());
    assert_eq!(typed, "npm ");
    let (text, _sends) = types(&mut w, &plugins, "left");
    assert_eq!(text, "Packages: left");
}

/// They would get the names of folders with it, and there is nothing to find.
#[gpui_kit::test]
fn a_path_goes_to_no_plugin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, plugins) = over(cx, &[("projects", PROJECTS)]);
    w.type_text(DOCUMENTS);
    w.cx.executor().advance_clock(PAUSE);
    w.cx.run_until_parked();
    assert!(asked(&plugins).is_none());
}

/// A plugin with a command for what is in a repository.
const GIT: &str = r#"{"name": "Git", "main": "main.js",
    "commands": [{"label": "Commit", "call": "commit", "within": [".git"]}]}"#;

#[gpui_kit::test]
fn a_command_for_a_repository_comes_once_it_is_known_that_one_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let plugins = fake(&[("git", GIT)]);
    w.cx.update(|_, cx| {
        plugins.install(cx);
        look_again(cx);
    });
    w.cx.run_until_parked();
    w.open();
    w.type_text("commit");
    let mut asked = Vec::new();
    while let Some(Asked::Around(paths, names, sends)) = plugins.next_list() {
        assert_eq!(names, [".git"]);
        assert!(!w.has("Commit"));
        let around = names.into_iter().collect();
        assert!(sends.try_send(around).is_ok(), "it is waited for");
        w.cx.run_until_parked();
        asked.push(paths);
    }
    // Nothing is selected, so there is only the folder for it to be for.
    assert_eq!(asked, [vec![], vec![PathBuf::from(HOME)]]);
    assert!(w.has("Commit"), "{:?}", w.results());
}
