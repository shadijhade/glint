//! The grid does what the list does: Shift and a right-click, the tags' dots, the keyboard reading a folder ahead,
//! and what can be dropped where.

use super::*;
use crate::components::row_facts::{self, fake};
use crate::explorer::tags;
use glint_model::paths::{GALLERY, RECENT};
use gpui_kit::test::ClickOptions;
use std::sync::Arc;
use std::time::Duration;

/// The events the grid sends, collected.
fn listen(env: &mut Env) -> Rc<RefCell<Vec<FileGridEvent>>> {
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    env.visual.update(|_, cx| {
        cx.subscribe(&env.grid, move |_, event: &FileGridEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    events
}

#[gpui_kit::test]
fn shift_and_a_right_click_asks_for_windows_own_menu_and_a_plain_one_does_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let events = listen(&mut env);
    env.visual
        .update(|window, cx| window.right_click(("file-grid-tile", 2usize), cx));
    env.visual.update(|window, cx| {
        window.click_with_options(
            ("file-grid-tile", 2usize),
            ClickOptions::new()
                .with_button(MouseButton::Right)
                .with_modifiers(Modifiers::shift()),
            cx,
        );
    });
    let shifts: Vec<bool> = events
        .borrow()
        .iter()
        .filter_map(|event| match event {
            FileGridEvent::ContextMenu { shift, .. } => Some(*shift),
            _ => None,
        })
        .collect();
    assert_eq!(shifts, [false, true]);
}

/// The names of the dots drawn on the tiles ("Tags: Red and Work"), sorted.
fn dots(env: &mut Env) -> Vec<String> {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let mut found: Vec<String> = window
            .find_all_by_role(Role::Group)
            .iter()
            .filter_map(|group| group.label().map(str::to_string))
            .filter(|label| label.starts_with("Tags: "))
            .collect();
        found.sort();
        found
    })
}

#[gpui_kit::test]
fn tiles_show_their_tags_as_dots_and_ask_for_each_tile_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tagged = fake::Tags::with(&[("C:\\x\\b.txt", &["Red", "Work"]), ("C:\\x\\docs", &["Blue"])]);
    let media = fake::Media::with(vec![]);
    let (backend, source): (Arc<dyn tags::Backend>, Arc<dyn row_facts::MediaSource>) = (tagged.clone(), media);
    cx.update(|cx| {
        tags::init_with(cx, backend);
        row_facts::init_with(cx, source);
    });
    let mut env = env(cx, &disk(0), plain());
    fake::settle(cx, |_| dots(&mut env).len() == 1);
    // Unread tiles show nothing; the tagged one has its dots, named for a screen reader. Red and Blue are labels
    // since the marks: a tile shows them as its name's pill, not as dots.
    assert_eq!(dots(&mut env), ["Tags: Work"]);
    env.visual.update(|window, _| {
        assert_eq!(
            window.try_find_by_label("Tags: Work").and_then(|dots| dots.role()),
            Some(Role::Group)
        );
    });
    // The four tiles were read together, and drawing again asks nothing more.
    assert_eq!(tagged.calls().len(), 1);
    assert_eq!(tagged.paths_read(), 4);
    env.frame();
    env.frame();
    assert_eq!(tagged.paths_read(), 4);
}

#[gpui_kit::test]
fn the_arrow_keys_landing_on_a_folder_read_it_ahead(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let mut env = env(cx, &disk, plain());
    assert!(!disk.listed().iter().any(|path| path == "C:\\x\\docs"));
    env.click(1);
    // The folder is the first tile, one before the picture: the keyboard goes back to it.
    env.press("left");
    assert_eq!(env.focus().as_deref(), Some("docs"));
    env.frame();
    env.visual.executor().advance_clock(Duration::from_millis(300));
    env.frame();
    assert!(
        disk.listed().iter().any(|path| path == "C:\\x\\docs"),
        "{:?}",
        disk.listed()
    );
}

/// What a drop of a file from another drive would go into, with the pointer on `tile` (or on nothing).
fn drop_into(env: &mut Env, tile: Option<usize>) -> Option<PathBuf> {
    let at = env.visual.update(|window, cx| {
        window.render_frame(cx);
        match tile {
            Some(tile) => window.find(("file-grid-tile", tile)).bounds().center(),
            None => point(px(2.), px(2.)),
        }
    });
    let dragged = vec![PathBuf::from("D:\\elsewhere\\z.txt")];
    env.grid
        .read_with(&env.visual, |grid, cx| grid.drop_under(at, &dragged, cx))
        .map(|(dest, _)| dest)
}

/// What Recent lists comes from many folders: each tile says which, as the list's rows do.
#[gpui_kit::test]
fn a_tile_in_recent_says_which_folder_its_file_is_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    disk.folder(RECENT, vec![file("D:\\Reports\\2026", "budget.xlsx", 10, 5)]);
    let mut env = env(cx, &disk, plain());
    env.go(RECENT);
    env.explorer
        .update(&mut env.visual, |e, cx| e.set_view(ViewMode::Grid, None, cx));
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let tile = window.find_by_label("budget.xlsx");
        assert_eq!(tile.description(), Some("D:\\Reports\\2026"));
    });
}

/// Ctrl+A in a folder just opened leaves the keyboard on none of them.
#[gpui_kit::test]
fn with_everything_selected_the_menu_key_asks_for_the_menu_of_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let asked = Rc::new(RefCell::new(Vec::new()));
    let sink = asked.clone();
    let grid = env.grid.clone();
    env.visual.update(|_, cx| {
        cx.subscribe(&grid, move |_, event: &FileGridEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    env.explorer.update(&mut env.visual, |e, cx| {
        let rows = e.active_tab().expect("a tab").rows.clone();
        e.select_all(&rows, cx);
    });
    assert_eq!(env.focus(), None);
    let grid = env.grid.clone();
    env.visual
        .update(|window, cx| grid.update(cx, |grid, cx| grid.keyboard_menu(window, cx)));
    let asked = asked.borrow();
    assert!(
        matches!(asked.last(), Some(FileGridEvent::ContextMenu { .. })),
        "{asked:?}"
    );
}

/// With no tile to have the menu of, the menu key opens the folder's, inside the grid and where a line starts.
#[gpui_kit::test]
fn in_an_empty_folder_the_menu_key_asks_for_the_folders_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.go("C:\\empty");
    let asked = Rc::new(RefCell::new(Vec::new()));
    let sink = asked.clone();
    let grid = env.grid.clone();
    env.visual.update(|window, cx| {
        cx.subscribe(&grid, move |_, event: &FileGridEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
        let keyboard = grid.read(cx).focus_handle().clone();
        keyboard.focus(window, cx);
    });
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        env.frame();
        env.press("shift-f10");
        let body = env.grid.read_with(&env.visual, |grid, _| grid.body.get());
        let last = asked.borrow_mut().pop();
        let Some(FileGridEvent::BackgroundContextMenu { position, shift: false }) = last else {
            panic!("{last:?}");
        };
        assert!(body.contains(&position), "{position:?} in {body:?}");
        let from_start = if rtl {
            body.right() - position.x
        } else {
            position.x - body.left()
        };
        assert!(from_start < px(40.), "{position:?} in {body:?}");
    }
    testing::set_rtl(false);
    env.frame();
    // A right-click there says whether Shift was held: Windows' own menu is for that.
    let there = env.grid.read_with(&env.visual, |grid, _| grid.body.get()).center();
    for held in [false, true] {
        let modifiers = Modifiers {
            shift: held,
            ..Modifiers::default()
        };
        env.visual.simulate_mouse_down(there, MouseButton::Right, modifiers);
        env.visual.simulate_mouse_up(there, MouseButton::Right, modifiers);
        let last = asked.borrow_mut().pop();
        assert!(
            matches!(last, Some(FileGridEvent::BackgroundContextMenu { shift, .. }) if shift == held),
            "{last:?}"
        );
    }
}

#[gpui_kit::test]
fn nothing_is_dropped_into_the_gallery_or_recent(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    disk.folder(GALLERY, vec![]);
    disk.folder(RECENT, vec![]);
    let mut env = env(cx, &disk, plain());
    // A folder tile takes it, and so does the folder itself.
    assert_eq!(drop_into(&mut env, Some(0)).as_deref(), Some(Path::new("C:\\x\\docs")));
    assert_eq!(drop_into(&mut env, None).as_deref(), Some(Path::new("C:\\x")));

    for place in [GALLERY, RECENT] {
        env.go(place);
        assert_eq!(drop_into(&mut env, None), None, "{place}");
    }
}
