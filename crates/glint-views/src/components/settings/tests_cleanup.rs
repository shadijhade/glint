//! Tests of Settings → Clean up: the page in the list, its switches, the Big files size, the ignored paths, and the
//! Arabic interface.

use super::tests::*;
use super::*;
use crate::testing;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;

#[gpui_kit::test]
fn the_clean_up_page_is_listed_and_draws_its_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "cleanup");
    assert_eq!(view.read_with(&visual, |v, _| v.page()), Page::Cleanup);
    assert_eq!(view.read_with(&visual, |v, _| v.sections().to_vec()), ["cleanup"]);
    assert!(has(&mut visual, "Ask before moving to the Recycle Bin"));
    assert!(has(&mut visual, "Look at the other kinds ahead"));
    assert!(has(&mut visual, "At least"));
    assert!(has(
        &mut visual,
        "Nothing is ignored: Clean up looks at everything below the folder."
    ));
}

#[gpui_kit::test]
fn each_control_writes_its_setting(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "cleanup");
    assert!(settings(&mut visual).cleanup.confirm_before_recycle);
    click(&mut visual, "settings-switch-cleanup-confirm");
    assert!(!settings(&mut visual).cleanup.confirm_before_recycle);
    assert!(settings(&mut visual).cleanup.prefetch);
    click(&mut visual, "settings-switch-cleanup-prefetch");
    assert!(!settings(&mut visual).cleanup.prefetch);
    // Nothing is picked yet: the dialog's own default (1 GB) is shown as the chosen size.
    let chosen = |cx: &mut VisualTestContext, i: usize| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .find(format!("settings-choice-cleanup-big-at-least-{i}"))
                .checked()
        })
    };
    assert_eq!(settings(&mut visual).cleanup.big_at_least, None);
    assert_eq!(chosen(&mut visual, 2), Some(true));
    click(&mut visual, "settings-choice-cleanup-big-at-least-0");
    assert_eq!(settings(&mut visual).cleanup.big_at_least, Some(100 * 1024 * 1024));
    assert_eq!(
        (chosen(&mut visual, 0), chosen(&mut visual, 2)),
        (Some(true), Some(false))
    );
}

#[gpui_kit::test]
fn ignored_paths_are_listed_and_removed_one_by_one_or_all_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    visual.update(|_, cx| {
        state::update(cx, |s| {
            s.cleanup.keep = vec!["C:\\Repos\\app".into(), "node_modules".into()];
        });
    });
    go_to(&mut visual, "cleanup");
    reveal(&mut visual, &view, "settings-cleanup-keep-0");
    assert_eq!(role_of(&mut visual, "C:\\Repos\\app"), Some(Role::ListItem));
    assert_eq!(role_of(&mut visual, "Stop ignoring node_modules"), Some(Role::Button));
    click(&mut visual, "settings-cleanup-keep-remove-0");
    assert_eq!(settings(&mut visual).cleanup.keep, ["node_modules"]);
    click(&mut visual, "settings-button-cleanup-keep-remove-all");
    assert_eq!(settings(&mut visual).cleanup.keep, Vec::<String>::new());
    assert_eq!(role_of(&mut visual, "node_modules"), None);
    assert!(has(
        &mut visual,
        "Nothing is ignored: Clean up looks at everything below the folder."
    ));
    assert_eq!(role_of(&mut visual, "Remove all"), None);
    click(&mut visual, "settings-button-cleanup-keep-remove-all");
    assert_eq!(settings(&mut visual).cleanup.keep, ["node_modules"]);
    assert_eq!(role_of(&mut visual, "Undo"), None);

    // Bug: the button was over the whole page, as if it were for its switches too.
    let button = testing::element(&mut visual, "Remove all").expect("a button").bounds();
    let list = testing::element(&mut visual, "Ignored (1)").expect("a row").bounds();
    assert!(
        (list.top()..list.bottom()).contains(&button.center().y),
        "{list:?} {button:?}"
    );

    // The keyboard stays on it.
    let has_keyboard =
        |visual: &mut VisualTestContext, name| testing::element(visual, name).and_then(|button| button.focused());
    assert!((0..100).any(|_| {
        testing::press(&mut visual, "tab");
        has_keyboard(&mut visual, "Remove all") == Some(true)
    }));
    testing::press(&mut visual, "enter");
    assert_eq!(settings(&mut visual).cleanup.keep, Vec::<String>::new());
    assert_eq!(has_keyboard(&mut visual, "Undo"), Some(true));
    testing::press(&mut visual, "enter");
    assert_eq!(settings(&mut visual).cleanup.keep, ["node_modules"]);
}

#[gpui_kit::test]
fn an_ignored_path_that_is_cut_is_whole_in_its_tooltip(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let long = format!("C:\\{}", ["A folder with a long name"; 6].join("\\"));
    visual.update(|_, cx| state::update(cx, |s| s.cleanup.keep = vec![long, "C:\\Work".into()]));
    go_to(&mut visual, "cleanup");
    for (row, is_cut) in [("settings-cleanup-keep-0", true), ("settings-cleanup-keep-1", false)] {
        reveal(&mut visual, &view, row);
        let bounds = testing::by_id(&mut visual, row).bounds();
        // On the first letters, behind the sign.
        let at = point(bounds.left() + px(60.), bounds.center().y);
        assert_eq!(testing::has_a_tip(&mut visual, at), is_cut, "{row}");
    }
}

#[gpui_kit::test]
fn an_arabic_ignored_name_mirrors_and_reads_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    visual.update(|_, cx| state::update(cx, |s| s.cleanup.keep = vec!["مجلد قديم".into()]));
    testing::set_rtl(true);
    visual.update(|_, cx| cx.refresh_windows());
    visual.run_until_parked();
    go_to(&mut visual, "cleanup");
    reveal(&mut visual, &view, "settings-cleanup-keep-0");
    assert_eq!(role_of(&mut visual, "مجلد قديم"), Some(Role::ListItem));
    assert_eq!(role_of(&mut visual, "Stop ignoring مجلد قديم"), Some(Role::Button));
    // Mirrored, the cross that removes it is at the row's end, the left.
    let (row, cross) = visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find("settings-cleanup-keep-0").bounds(),
            window.find("settings-cleanup-keep-remove-0").bounds(),
        )
    });
    assert!(
        cross.right() <= row.center().x,
        "the cross is on the left when mirrored: {cross:?} in {row:?}"
    );
    testing::set_rtl(false);
}
