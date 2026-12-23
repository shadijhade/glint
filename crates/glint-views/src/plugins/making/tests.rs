//! Tests of the plugins that the person makes: how they are watched and looked at, and what is said of them.

use super::fake::{Fake, fake, wrong};
use super::*;
use crate::plugins::fake::{Fake as Plugins, fake as plugins, lock};
use crate::testing::{self, Host, click, notices, settle_notifications};
use glint_model::plugins::Plugin;
use glint_model::plugins::make::Begins;
use glint_model::store::AppState;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::atomic::Ordering;

const COUNT: &str = r#"{"name": "Count", "main": "main.ts", "commands": [{"label": "Count words", "call": "count"}]}"#;

/// A window that is told of "count", which the person makes.
fn window(cx: &mut TestAppContext) -> (VisualTestContext, Arc<Plugins>, Arc<Fake>) {
    let there = plugins(&[("count", COUNT)]);
    let maker = cx.update(|cx| {
        testing::init(cx);
        persistence::init_with(cx, AppState::default());
        there.install(cx);
        fake("count", COUNT, cx)
    });
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
    visual.update(|window, cx| {
        window.activate_window();
        follow(|cx| cx.windows().first().copied(), cx);
    });
    visual.run_until_parked();
    (visual, there, maker)
}

fn spot(file: &str, line: u32) -> Spot {
    wrong(file, line, "").spot().expect("a place in a file")
}

/// What the code did wrong while there was no page to say it on.
fn breaks(why: &str, cx: &mut VisualTestContext) {
    let stopped = Stopped::BrokenAt(spot("main.ts", 7), why.to_owned());
    cx.update(|_, cx| has_failed("count", &Error::Stopped(stopped), cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn what_is_wrong_after_a_save_is_said_until_it_is_put_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, maker) = window(cx);
    assert_eq!(maker.watched(), ["count"]);
    assert_eq!(*lock(&maker.renewed), ["count"]);
    assert_eq!(maker.looks(), 0, "nobody has saved anything yet");
    maker.saves("count", &mut visual);
    maker.finds(Step::Code, Vec::new(), &mut visual);
    let faults = vec![
        wrong("main.ts", 12, "There is no “cuont”"),
        wrong("main.ts", 14, "Nor this"),
    ];
    maker.finds(Step::Types, faults, &mut visual);
    assert_eq!(notices(&mut visual), 0, "all of it is looked at first");
    let look = maker.ends(Ok(()), &mut visual);
    assert_eq!((look.id.as_str(), look.steps), ("count", AT_ONCE));
    assert_eq!(notices(&mut visual), 1);
    click(&mut visual, "plugin-is-wrong-edit");
    assert_eq!(
        maker.edited(),
        [("count".to_owned(), Some(spot("main.ts", 12)))],
        "the first of them"
    );
    maker.saves("count", &mut visual);
    maker.finds(Step::Types, vec![wrong("main.ts", 14, "Nor this")], &mut visual);
    maker.ends(Ok(()), &mut visual);
    settle_notifications(&mut visual);
    assert_eq!(notices(&mut visual), 1, "it takes the place of the one before");
    maker.saves("count", &mut visual);
    maker.ends(Ok(()), &mut visual);
    settle_notifications(&mut visual);
    assert_eq!(notices(&mut visual), 0);
}

#[gpui_kit::test]
fn a_save_while_it_is_looked_at_has_that_begin_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, maker) = window(cx);
    maker.saves("count", &mut visual);
    maker.saves("count", &mut visual);
    assert_eq!(maker.looks(), 1, "nobody waits for the first any more");
}

#[gpui_kit::test]
fn a_manifest_that_cannot_be_read_is_said_with_its_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, maker) = window(cx);
    maker.has("count", "{\n    \"name\": \"Count\",\n}");
    maker.saves("count", &mut visual);
    assert_eq!(maker.looks(), 0, "there is no code to be found by it");
    assert_eq!(notices(&mut visual), 1);
    click(&mut visual, "plugin-is-wrong-edit");
    assert_eq!(maker.edited(), [("count".to_owned(), Some(spot("plugin.json", 3)))]);
}

/// Marks and columns have no page to say it on.
#[gpui_kit::test]
fn what_goes_wrong_out_of_sight_is_said_until_the_next_save(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, maker) = window(cx);
    breaks("words is not a function", &mut visual);
    assert_eq!(notices(&mut visual), 1);
    click(&mut visual, "plugin-is-wrong-edit");
    assert_eq!(maker.edited(), [("count".to_owned(), Some(spot("main.ts", 7)))]);
    maker.saves("count", &mut visual);
    maker.ends(Ok(()), &mut visual);
    settle_notifications(&mut visual);
    assert_eq!(notices(&mut visual), 0);
}

#[gpui_kit::test]
fn what_somebody_works_on_no_more_is_left_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = window(cx);
    breaks("words is not a function", &mut visual);
    visual.update(|_, cx| set_made("count", false, cx));
    settle_notifications(&mut visual);
    assert_eq!(notices(&mut visual), 0, "what was said of it goes");
    visual.update(|_, cx| {
        let making = making(cx);
        assert!(making.read(cx).watching.is_none() && making.read(cx).of("count").is_none());
    });
    breaks("words is not a function", &mut visual);
    assert_eq!(notices(&mut visual), 0);
}

/// That nothing here runs plugins is said where one is to run.
#[gpui_kit::test]
fn a_plugin_is_looked_at_once_there_is_what_does_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, there, maker) = window(cx);
    there.has_engine.store(false, Ordering::Relaxed);
    maker.saves("count", &mut visual);
    maker.ends(Err(Error::NoEngine), &mut visual);
    assert_eq!(notices(&mut visual), 0);
    let trouble = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| making(cx).read(cx).of("count").and_then(|made| made.trouble().cloned()))
    };
    assert_eq!(trouble(&mut visual), None);
    visual.update(|_, cx| {
        engine(cx).update(cx, Engine::fetch);
    });
    visual.run_until_parked();
    assert!(there.engine_ends(Ok(())), "it was on its way");
    visual.run_until_parked();
    assert_eq!(maker.looks(), 1);
    assert_eq!(
        *lock(&maker.renewed),
        ["count", "count"],
        "what checks it by itself goes there too"
    );
    maker.ends(Err(Error::NotLooked("it is gone".into())), &mut visual);
    assert_eq!(
        trouble(&mut visual).as_deref(),
        Some("Glint couldn't check the plugin: it is gone")
    );
}

#[gpui_kit::test]
fn a_plugin_that_somebody_makes_may_do_what_it_says_from_the_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, there, maker) = window(cx);
    let lines = r#"{"name": "Lines", "main": "main.ts", "columns": [{"label": "Lines", "call": "lines"}],
        "may": [{"read": "shown", "why": "To count its lines"}]}"#;
    there.has("lines", lines);
    maker.has("lines", lines);
    let new = New {
        id: "lines".into(),
        name: "Lines".into(),
        author: "Ada".into(),
        begins: Begins::Column,
        icon: "<svg/>".into(),
    };
    let made = visual.update(|_, cx| making(cx).update(cx, |making, cx| making.make(new.clone(), cx)));
    visual.run_until_parked();
    assert!(visual.foreground_executor().block_test(made).is_ok());
    assert_eq!(*lock(&maker.made), [new]);
    assert_eq!(maker.watched(), ["count", "lines"]);
    visual.update(|_, cx| {
        let plugin = Plugin::read("lines", lines).expect("a manifest without a fault");
        assert!(is_made("lines", cx) && known(cx).read(cx).is_agreed(&plugin));
    });
}
