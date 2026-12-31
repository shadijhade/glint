//! Tiles and photos in groups.

use super::*;
use glint_model::groups::GroupBy;

/// `docs`, a picture, a text and a PDF, and twenty more files, grouped by type.
fn grouped(cx: &mut TestAppContext, view: ViewMode) -> Env {
    let mut env = env(cx, &disk(20), plain());
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_view(view, None, cx);
        e.set_group(GroupBy::Type, cx);
    });
    env.visual.run_until_parked();
    env.frame();
    env
}

impl Env {
    /// The groups: each one's first row, how many it has and whether it is folded.
    fn groups(&self) -> Vec<(usize, usize, bool)> {
        self.explorer.read_with(&self.visual, |e, _| {
            let rows = &e.pane_tab(0).expect("a tab").rows;
            let headers = rows.headers().iter();
            headers
                .map(|header| (header.first, header.count, header.folded))
                .collect()
        })
    }

    /// Which group has the twenty files.
    fn many(&self) -> usize {
        self.groups()
            .iter()
            .position(|(_, count, _)| *count == 20)
            .expect("there is one")
    }

    fn click_in(&mut self, id: &'static str, group: usize) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click((id, group), cx);
        });
        self.visual.run_until_parked();
        self.frame();
    }
}

#[gpui_kit::test]
fn tiles_and_photos_stand_under_the_titles_of_their_groups(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped(cx, ViewMode::Grid);
    for view in [ViewMode::Grid, ViewMode::Photos] {
        env.explorer.update(&mut env.visual, |e, cx| e.set_view(view, None, cx));
        env.visual.run_until_parked();
        env.frame();
        let groups = env.groups();
        assert_eq!(groups.len(), 5, "{view:?}");
        // The second has twenty files, and what comes after them is out of view.
        for (group, (first, ..)) in groups.iter().enumerate().take(2) {
            let title = testing::by_id(&mut env.visual, ("file-group", group)).bounds();
            let first = testing::by_id(&mut env.visual, ("file-grid-tile", *first)).bounds();
            assert!(
                title.bottom() <= first.top() + px(1.),
                "{view:?}, {group}: {title:?}, {first:?}"
            );
            assert!(first.left() < title.left() + px(40.), "each group begins a row");
        }
    }
}

#[gpui_kit::test]
fn a_group_of_tiles_folds_with_its_arrow_and_the_keyboard_goes_over_its_title(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped(cx, ViewMode::Grid);
    let (many, all) = (env.many(), env.tiling().height());
    let (first, ..) = env.groups()[many];
    env.click_in("file-group-arrow", many);
    assert!(env.groups()[many].2);
    assert!(env.tiling().height() < all);
    assert!(!testing::has_id(&mut env.visual, ("file-grid-tile", first)));
    let title = testing::by_id(&mut env.visual, ("file-group-arrow", many));
    assert_eq!((title.label(), title.expanded()), (Some("Expand group"), Some(false)));
    // The keyboard: on the title nothing is selected, and Enter unfolds it.
    env.press("home");
    let mut steps = 0;
    while !(env.selected().is_empty() && env.focus().is_some()) {
        env.press("down");
        env.frame();
        steps += 1;
        assert!(steps < 10, "the title is on the way down");
    }
    env.press("enter");
    env.visual.run_until_parked();
    env.frame();
    assert!(!env.groups()[many].2);
    assert_eq!(env.selected().len(), 1);
    // The words of a title select the group.
    env.click_in("file-group-title", many);
    assert_eq!(env.selected().len(), 20);
}

#[gpui_kit::test]
fn a_title_among_tiles_has_the_same_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped(cx, ViewMode::Photos);
    let at = testing::by_id(&mut env.visual, ("file-group-title", 1usize))
        .bounds()
        .center();
    env.visual
        .simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    env.visual
        .simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    env.visual.run_until_parked();
    env.frame();
    testing::click_label(&mut env.visual, "Collapse all groups");
    env.visual.run_until_parked();
    env.frame();
    assert!(env.groups().iter().all(|(.., folded)| *folded));
    assert_eq!(env.tile_names(), Vec::<String>::new());
}
