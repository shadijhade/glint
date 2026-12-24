//! The columns that plugins add to the list: what stands in them, their heads, and the sort by one. And their marks.

use super::*;
use crate::components::marked;
use crate::i18n;
use crate::persistence;
use crate::plugins::fake::{Asked, Fake, fake, fake_with_marks};
use crate::plugins::look_again;
use crate::plugins::settles::SETTLES;
use glint_core::plugins::{Error, Stopped};
use glint_model::i18n::{Language, speaking};
use glint_model::plugins::value::{Tone, Value};
use glint_model::plugins::{Agreed, OfPlugin, Plugin};
use glint_model::store::AppState;
use std::collections::BTreeMap;
use std::sync::Arc;

const GIT: &str = r#"{"name": "Git", "main": "main.js", "columns": [
    {"label": "Changed by", "call": "by"},
    {"label": "Commits", "call": "commits", "kind": "number"},
    {"label": "Last commit", "call": "last", "kind": "date"},
    {"label": "Clean", "call": "clean", "kind": "yesno"}],
    "words": {"de": {"Commits": "Änderungen"}}}"#;

fn column(label: &str) -> ColumnId {
    ColumnId::Plugin(OfPlugin::new("git", label).expect("neither is empty"))
}

/// The list over the plugin, which the person agreed to if `is_agreed`, with these of its columns before the size.
fn open_over(cx: &mut TestAppContext, is_agreed: bool, labels: &[&str]) -> (Ui, Arc<Fake>) {
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let plugins = fake(&[("git", GIT)]);
    ui.visual.simulate_resize(size(px(1400.), px(700.)));
    ui.visual.update(|_, cx| {
        let git = Plugin::read("git", GIT).expect("a manifest without a fault");
        let agreed = is_agreed.then(|| (git.id, Agreed::to(&git.may, None)));
        let app = AppState {
            allowed_plugins: BTreeMap::from_iter(agreed),
            ..AppState::default()
        };
        persistence::init_with(cx, app);
        plugins.install(cx);
        look_again(cx);
        marked::init(cx);
    });
    let columns = labels.iter().map(|label| column(label));
    set_columns(&mut ui, columns.chain([ColumnId::Size]).collect());
    (ui, plugins)
}

/// Has the code say what `value` has for each column and item, until it is asked no more.
fn answers(ui: &mut Ui, plugins: &Fake, value: impl Fn(&str, &str) -> Value) {
    loop {
        ui.frame();
        let Some(asked) = plugins.next_list() else { return };
        let Asked::Columns(labels, paths, sends) = asked else {
            panic!("only columns are shown")
        };
        let of = |name: &str| labels.iter().map(|label| value(label, name)).collect();
        let values = paths.iter().map(|path| of(&testing::name_of(path))).collect();
        // Nobody waits any more for those that were taken back.
        sends.try_send(Ok(Some(values))).ok();
    }
}

/// How many commits each file has. The folder has none.
fn commits(name: &str) -> Value {
    match name {
        "alpha.txt" => Value::Number(7.),
        "berry.png" => Value::Number(1200.),
        "beta.md" => Value::Number(12.),
        _ => Value::Nothing,
    }
}

/// The head of a plugin's column.
fn head(label: &str) -> SharedString {
    let ColumnId::Plugin(of) = column(label) else {
        panic!("it is one of a plugin")
    };
    format!("file-list-sort-{:?}", SortKey::Plugin(of)).into()
}

fn sort_of(ui: &Ui) -> Option<(SortKey, bool)> {
    let tab = |explorer: &Explorer, _: &App| explorer.active_tab().map(|tab| (tab.sort.key, tab.sort.desc));
    ui.explorer.read_with(&ui.visual, tab)
}

#[gpui_kit::test]
fn a_plugins_columns_have_what_its_code_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, plugins) = open_over(cx, true, &["Changed by", "Commits", "Last commit", "Clean"]);
    for label in ["Changed by", "Commits", "Last commit", "Clean"] {
        assert_eq!(ui.role_of(label), Some(Role::Button), "{label}");
    }
    assert_eq!(ui.said(1).as_deref(), Some("TXT file, 100 B"), "nobody has answered");
    answers(&mut ui, &plugins, |label, name| match (label, name) {
        ("Changed by", "alpha.txt") => Value::Text("Ada".into()),
        ("Changed by", "berry.png") => Value::Chip("Conflict".into(), Some(Tone::Bad)),
        ("Commits", _) => commits(name),
        ("Last commit", "alpha.txt") => Value::Date(1_650_000_000_000),
        ("Clean", "alpha.txt" | "berry.png") => Value::YesNo(name == "alpha.txt"),
        _ => Value::Nothing,
    });
    let date = glint_model::format::format_date(1_650_000_000_000, None, i18n::language());
    let of_alpha = format!("TXT file, 100 B, Changed by: Ada, Commits: 7, Last commit: {date}, Clean: Yes");
    assert_eq!(ui.said(1), Some(of_alpha));
    let of_berry = "PNG image, 20 KB, Changed by: Conflict, Commits: 1,200, Clean: No";
    assert_eq!(ui.said(2).as_deref(), Some(of_berry));
    assert_eq!(ui.said(0).as_deref(), Some("File folder"));
}

/// Numbers stand under one another at their end, and a head stands as its values do.
#[gpui_kit::test]
fn numbers_stand_at_the_end_of_their_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, plugins) = open_over(cx, true, &["Commits"]);
    answers(&mut ui, &plugins, |_, name| commits(name));
    for is_rtl in [false, true] {
        testing::set_rtl(is_rtl);
        ui.list.update(&mut ui.visual, |_, cx| cx.notify());
        ui.frame();
        let (cell, words) = ui.visual.update(|window, _| {
            let cell = window.find((column("Commits").as_str(), 1_usize));
            (cell.bounds(), window.find(("file-list-added", 1_usize)).bounds())
        });
        assert!(words.size.width < cell.size.width / 2.);
        let room = if is_rtl {
            words.left() - cell.left()
        } else {
            cell.right() - words.right()
        };
        assert!(room < px(1.), "{room:?} beside the number, right to left: {is_rtl}");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_sort_by_a_plugins_column_goes_by_what_its_code_says_of_every_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, plugins) = open_over(cx, true, &["Commits"]);
    let by_name = ["docs", "alpha.txt", "berry.png", "beta.md"];
    ui.visual.update(|window, cx| window.click(head("Commits"), cx));
    ui.frame();
    let ColumnId::Plugin(of) = column("Commits") else {
        panic!("it is one of a plugin")
    };
    assert_eq!(sort_of(&ui), Some((SortKey::Plugin(of), true)), "the greatest first");
    assert_eq!(ui.labels(), by_name, "nobody has answered");
    answers(&mut ui, &plugins, |_, name| commits(name));
    assert_eq!(ui.labels(), ["docs", "berry.png", "beta.md", "alpha.txt"]);
    ui.visual.update(|window, cx| window.click(head("Commits"), cx));
    ui.frame();
    assert_eq!(ui.labels(), ["docs", "alpha.txt", "beta.md", "berry.png"]);
    // Without the plugin the names give the order.
    plugins.loses("git");
    ui.visual.update(|_, cx| look_again(cx));
    ui.frame();
    set_columns(&mut ui, vec![ColumnId::Size]);
    assert_eq!(ui.role_of("Commits"), None);
}

#[gpui_kit::test]
fn a_column_leaves_with_its_plugin_and_comes_back_with_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, plugins) = open_over(cx, true, &["Commits"]);
    let looks = |ui: &mut Ui| {
        ui.visual.update(|_, cx| look_again(cx));
        ui.frame();
    };
    plugins.loses("git");
    looks(&mut ui);
    assert_eq!(ui.role_of("Commits"), None);
    assert_eq!(ui.role_of("Size"), Some(Role::Button));
    plugins.has("git", GIT);
    looks(&mut ui);
    assert_eq!(ui.role_of("Commits"), Some(Role::Button));
}

#[gpui_kit::test]
fn the_headers_menu_has_the_columns_of_each_plugin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, _) = open_over(cx, true, &["Commits"]);
    ui.header_menu(&["Git", "Changed by"]);
    let set = |labels: &[&str]| FileListEvent::SetColumns {
        columns: labels
            .iter()
            .map(|label| column(label))
            .chain([ColumnId::Size])
            .collect(),
    };
    assert_eq!(ui.events().last(), Some(&set(&["Commits", "Changed by"])));
    ui.header_menu(&["Git", "Commits"]);
    assert_eq!(ui.events().last(), Some(&set(&[])), "it is shown: it goes");
    ui.header_menu(&["Sort by", "Commits"]);
    assert!(matches!(sort_of(&ui), Some((SortKey::Plugin(_), true))));
}

#[gpui_kit::test]
fn a_column_is_called_what_the_plugin_calls_it_in_the_windows_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, _) = open_over(cx, true, &["Commits", "Clean"]);
    speaking(Language::De, || {
        ui.list.update(&mut ui.visual, |_, cx| cx.notify());
        assert_eq!(ui.role_of("Änderungen"), Some(Role::Button));
        assert_eq!(ui.role_of("Clean"), Some(Role::Button), "it has no other name");
    });
}

/// Nothing runs for a column before the person agreed to its plugin. Its head says so, and is the way to do it.
#[gpui_kit::test]
fn a_column_asks_the_person_before_its_code_runs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, plugins) = open_over(cx, false, &["Commits"]);
    let says = "The plugin “Git” fills this column once you allow it.";
    assert_eq!(ui.described("Commits").as_deref(), Some(says));
    assert!(plugins.next_list().is_none());
    ui.visual.update(|window, cx| window.click(head("Commits"), cx));
    ui.frame();
    assert!(testing::has_id(&mut ui.visual, "plugin-question"));
    assert_eq!(sort_of(&ui).map(|(key, _)| key), Some(SortKey::Name));
    ui.visual.executor().advance_clock(SETTLES);
    ui.frame();
    testing::click(&mut ui.visual, "plugin-allow");
    ui.frame();
    assert_eq!(ui.described("Commits").as_deref(), Some("Sort by Commits"));
    answers(&mut ui, &plugins, |_, name| commits(name));
    assert_eq!(ui.said(1).as_deref(), Some("TXT file, 100 B, Commits: 7"));
}

#[gpui_kit::test]
fn a_column_that_is_chosen_first_asks_for_its_plugin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, _) = open_over(cx, false, &[]);
    ui.header_menu(&["Git", "Commits"]);
    assert!(matches!(ui.events().last(), Some(FileListEvent::SetColumns { columns }) if columns.len() == 2));
    assert!(testing::has_id(&mut ui.visual, "plugin-question"));
}

#[gpui_kit::test]
fn a_column_whose_code_fails_says_why_and_tries_again_once_it_is_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, plugins) = open_over(cx, true, &["Commits"]);
    let Some(Asked::Columns(_, _, sends)) = plugins.next_list() else {
        panic!("the column is shown")
    };
    let broken = Error::Stopped(Stopped::Broken("commits is not a function".into()));
    assert!(sends.try_send(Err(broken)).is_ok(), "it is waited for");
    ui.frame();
    let why = "There is a fault in the plugin: commits is not a function";
    assert_eq!(ui.described("Commits").as_deref(), Some(why));
    assert!(plugins.next_list().is_none());
    ui.visual.update(|window, cx| window.click(head("Commits"), cx));
    answers(&mut ui, &plugins, |_, name| commits(name));
    assert_eq!(ui.described("Commits").as_deref(), Some("Sort by Commits"));
    assert_eq!(ui.labels(), ["docs", "berry.png", "beta.md", "alpha.txt"]);
}

/// A mark stands behind its item's name. Whoever hears the row hears what is said of the mark, which says more.
#[gpui_kit::test]
fn a_plugins_mark_stands_behind_the_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let plugins = ui.visual.update(|_, cx| fake_with_marks(cx));
    ui.frame();
    plugins.marks_items(&[
        ("alpha.txt", "new", Some("No commit has it yet")),
        ("docs", "3", Some("2 staged\n1 new")),
        ("beta.md", "changed", None),
    ]);
    ui.frame();
    assert_eq!(ui.said(1).as_deref(), Some("TXT file, 100 B, No commit has it yet"));
    assert_eq!(ui.said(0).as_deref(), Some("File folder, 2 staged, 1 new"));
    assert_eq!(ui.said(3).as_deref(), Some("MD file, 2.9 KB, changed"));
    assert_eq!(ui.said(2).as_deref(), Some("PNG image, 20 KB"));
    assert_eq!(ui.described("new").as_deref(), Some("No commit has it yet"));
    for is_rtl in [false, true] {
        testing::set_rtl(is_rtl);
        ui.list.update(&mut ui.visual, |_, cx| cx.notify());
        ui.frame();
        let (name, sign) = ui.visual.update(|window, _| {
            let sign = window.find("file-list-sign-1-0").bounds();
            (window.find("file-list-sort-Name").bounds(), sign)
        });
        assert!(
            sign.left() > name.left() && sign.right() < name.right(),
            "in the name's column"
        );
        let is_at_its_end = (sign.center().x < name.center().x) == is_rtl;
        assert!(
            !is_at_its_end,
            "right behind the name: {sign:?} in {name:?}, right to left: {is_rtl}"
        );
    }
    testing::set_rtl(false);
}
