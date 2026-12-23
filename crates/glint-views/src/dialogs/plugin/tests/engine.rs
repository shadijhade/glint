//! Plugins on a PC without what runs their code.

use super::*;
use crate::core_bridge::CallError;

/// A window without what runs code, in which "Look" of "Reader" was chosen.
fn asked(cx: &mut TestAppContext) -> (VisualTestContext, Arc<Fake>) {
    let (mut visual, fake) = window(cx, false);
    fake.has_engine.store(false, Ordering::Relaxed);
    choose_of(&mut visual, "reader", "Look");
    visual.executor().advance_clock(SETTLES);
    (visual, fake)
}

/// What the button says that agrees, and whether it can be pressed.
fn button(cx: &mut VisualTestContext) -> (String, bool) {
    let button = testing::by_id(cx, "plugin-allow");
    (
        button.label().unwrap_or_default().to_owned(),
        button.disabled().is_none(),
    )
}

fn is_allowed(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| plugins::agreed_to("reader", cx).is_some())
}

/// What the question says of the download beside what it is.
fn engine_says(cx: &mut VisualTestContext) -> Option<String> {
    let engine = testing::by_id(cx, "plugin-engine");
    engine.description().map(str::to_owned)
}

#[gpui_kit::test]
fn what_runs_a_plugin_comes_with_the_yes_to_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = asked(cx);
    let title = label_of(&mut visual, "plugin-question");
    assert_eq!(title.as_deref(), Some("Run the plugin “Reader”?"));
    let what = label_of(&mut visual, "plugin-engine").unwrap_or_default();
    assert!(what.starts_with("Plugins run in Deno: a 44 MB program"), "{what}");
    assert_eq!(engine_says(&mut visual), None);
    assert_eq!(button(&mut visual), ("Download and run".into(), true));

    testing::click(&mut visual, "plugin-allow");
    assert_eq!(button(&mut visual), ("Download and run".into(), false));
    assert!(!is_allowed(&mut visual), "the plugin can't run yet");
    fake.engine_comes(11 << 20);
    visual.run_until_parked();
    let comes = engine_says(&mut visual);
    assert_eq!(comes.as_deref(), Some("Downloading · 11 MB of 44 MB"));

    assert!(fake.engine_ends(Ok(())));
    visual.run_until_parked();
    testing::frames(&mut visual);
    assert!(is_allowed(&mut visual) && !has_id(&mut visual, "plugin-question"));
    assert_eq!(lock(&fake.codes).len(), 1, "what was chosen runs");
}

#[gpui_kit::test]
fn a_question_that_is_closed_stops_its_download(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = asked(cx);
    testing::click(&mut visual, "plugin-allow");
    testing::click(&mut visual, "plugin-cancel");
    testing::frames(&mut visual);
    assert!(!fake.engine_ends(Ok(())), "nobody waits for it any more");
    assert!(!is_allowed(&mut visual) && !has_id(&mut visual, "plugin-question"));
    assert_eq!(lock(&fake.codes).len(), 0);
}

#[gpui_kit::test]
fn a_download_that_failed_can_be_tried_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = asked(cx);
    testing::click(&mut visual, "plugin-allow");
    assert!(fake.engine_ends(Err(CallError::Failed("There is no connection.".into()))));
    visual.run_until_parked();
    assert_eq!(engine_says(&mut visual).as_deref(), Some("There is no connection."));
    assert!(has_id(&mut visual, "plugin-engine-failed"));
    assert_eq!(button(&mut visual), ("Download and run".into(), true));
    testing::click(&mut visual, "plugin-allow");
    assert_eq!(engine_says(&mut visual).as_deref(), Some("Starting…"));
    assert!(fake.engine_ends(Ok(())));
    visual.run_until_parked();
    assert_eq!(lock(&fake.codes).len(), 1);
}

/// To whoever agreed to a plugin before, only the download is a question.
#[gpui_kit::test]
fn a_plugin_that_was_agreed_to_asks_only_for_what_runs_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    fake.has_engine.store(false, Ordering::Relaxed);
    choose_of(&mut visual, "pages", "Show");
    let title = label_of(&mut visual, "plugin-question");
    assert_eq!(title.as_deref(), Some("Download Deno?"));
    assert!(has_id(&mut visual, "plugin-engine") && !has_id(&mut visual, "plugin-folder"));
    // It comes for somebody else: there is nothing left to ask.
    visual.update(|_, cx| {
        let engine = plugins::engine(cx);
        assert!(engine.update(cx, plugins::Engine::fetch));
    });
    visual.run_until_parked();
    assert!(fake.engine_ends(Ok(())));
    visual.run_until_parked();
    testing::frames(&mut visual);
    assert!(!has_id(&mut visual, "plugin-question"));
    assert_eq!(lock(&fake.codes).len(), 1);
    // A line that a plugin has Windows run needs nothing else.
    fake.has_engine.store(false, Ordering::Relaxed);
    choose_of(&mut visual, "picture-tools", "Sort");
    assert!(has_id(&mut visual, "plugin-question") && !has_id(&mut visual, "plugin-engine"));
}
