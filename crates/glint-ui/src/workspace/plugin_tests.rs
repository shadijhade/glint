//! Tests of a plugin's page in the window: the way to it, what the window says of it, and where the keyboard is.
//!
//! No plugin's code runs here, so that the page says that it can't be shown. What code shows on one is tested with
//! `components::plugin_pages`.

use super::pane_tests::open_workspace;
use super::*;
use crate::testing::{self, click, has, press};
use glint_model::location::Location;
use glint_model::plugins::Plugin;
use gpui_kit::test::TestWindowExt as _;
use std::sync::Arc;

const TOOLS: &str = r#"{"name": "Package Tools", "description": "What is installed here", "main": "main.js",
    "places": [{"label": "Programs", "call": "programs", "icon": "package"}]}"#;
const AT_PROGRAMS: &str = "plugin:tools/Programs";

/// The window in `C:\Work`, with a plugin that has a page.
fn window(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Workspace>) {
    let (mut visual, workspace) = open_workspace(cx);
    let tools = Plugin::read("tools", TOOLS).expect("a manifest without a fault");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |explorer, cx| explorer.set_plugins(&Arc::from([tools]), cx));
    });
    glint_kit::testing::frames(&mut visual);
    (visual, workspace)
}

/// The row of the sidebar called `name`.
fn row(visual: &mut VisualTestContext, name: &str) -> (&'static str, usize) {
    let row = visual.update(|window, cx| {
        window.render_frame(cx);
        (0..50).find(|&ix| {
            window
                .try_find(("place", ix))
                .is_some_and(|row| row.label() == Some(name))
        })
    });
    ("place", row.expect("a row of this name"))
}

/// The folder or the page that the pane with the keyboard shows, and the view it shows it in.
fn shown(visual: &mut VisualTestContext) -> (String, Option<Shown>) {
    visual.update(|_, cx| {
        let explorer = explorer::explorer(cx).read(cx);
        let at = explorer.current_location().text().into_owned();
        (at, shown_in(explorer.active_pane(), cx))
    })
}

fn has_keyboard(visual: &mut VisualTestContext, workspace: &Entity<Workspace>, view: Shown) -> bool {
    let workspace = workspace.clone();
    visual.update(|window, cx| workspace.read(cx).view_focused(0, Some(view), window, cx))
}

#[gpui_kit::test]
fn a_plugins_page_is_a_place_that_the_window_goes_to_and_back_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = window(cx);
    let programs = row(&mut visual, "Programs");
    click(&mut visual, programs);
    glint_kit::testing::frames(&mut visual);
    assert_eq!(shown(&mut visual), (AT_PROGRAMS.to_owned(), Some(Shown::Plugin)));
    assert!(testing::has_id(&mut visual, "plugin-tab-failed"));
    assert!(has(&mut visual, "A page of the plugin “Package Tools”"));
    let names = visual.update(|_, cx| {
        let explorer = explorer::explorer(cx).read(cx);
        explorer.tab_name(explorer.current_location())
    });
    assert_eq!(names, "Programs");
    // The keyboard is on the page, which has nothing to do with the keys of a list.
    visual.update(|window, cx| workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx)));
    assert!(has_keyboard(&mut visual, &workspace, Shown::Plugin));
    press(&mut visual, "alt-left");
    glint_kit::testing::frames(&mut visual);
    assert_eq!(shown(&mut visual), ("C:\\Work".to_owned(), Some(Shown::List)));
    assert!(has_keyboard(&mut visual, &workspace, Shown::List));
}

/// Two panes, of which one is at the page: it has a head to be carried by, and a press on it makes it the one with the
/// keyboard.
#[gpui_kit::test]
fn a_plugins_page_stands_beside_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = window(cx);
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |explorer, cx| {
            explorer.navigate(Location::parse(AT_PROGRAMS), explorer::NavOptions::default(), cx);
            explorer.toggle_dual(cx);
            explorer.navigate(Location::parse("C:\\Work"), explorer::NavOptions::default(), cx);
        });
    });
    glint_kit::testing::frames(&mut visual);
    let active = |visual: &VisualTestContext| visual.read(|cx| explorer::explorer(cx).read(cx).active_pane());
    assert_eq!((active(&visual), shown(&mut visual).1), (1, Some(Shown::List)));
    assert!(visual.update(|window, _| window.try_find(("pane-grip", 0_usize)).is_some()));
    click(&mut visual, "plugin-tab-failed");
    glint_kit::testing::frames(&mut visual);
    assert_eq!((active(&visual), shown(&mut visual).1), (0, Some(Shown::Plugin)));
    assert!(has_keyboard(&mut visual, &workspace, Shown::Plugin));
}
