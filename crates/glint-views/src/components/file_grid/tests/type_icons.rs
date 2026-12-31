//! The icon of its type in the corner of a thumbnail (issue #184): which tiles have one once Settings says so, where it
//! is, and what it gives way to.

use super::thumbnail::Shows;
use super::*;
use crate::components::row_facts::fake::Media;
use crate::components::row_facts::{self, MediaSource};
use glint_model::entries::attr;
use gpui_kit::test::TestWindowExt;
use std::sync::Arc;

/// `C:\x` with a folder, a picture, a film from the cloud, a program and a text, in this order. All but the text have
/// something to be shown by, and the program its own icon.
fn all_sorts(cx: &mut TestAppContext) -> Env {
    let disk = FakeDisk::new();
    let mut film = file("C:\\x", "film.mp4", 9_000, 1);
    film.attrs |= attr::CLOUD;
    let named = |name: &str| file("C:\\x", name, 2_000, 1);
    let items = vec![
        folder("C:\\x", "docs"),
        named("a.jpg"),
        film,
        named("setup.exe"),
        named("z.txt"),
    ];
    disk.folder("C:\\x", items);
    let picture = answer(96, 64, [9, 9, 9, 255], true, Origin::Cache);
    let own_icon = Thumbnail {
        shows: Shows::Icon,
        ..picture.clone()
    };
    let thumbs = plain();
    thumbs.answers.borrow_mut().extend([
        ("C:\\x\\a.jpg".to_owned(), picture.clone()),
        ("C:\\x\\film.mp4".to_owned(), picture),
        ("C:\\x\\setup.exe".to_owned(), own_icon),
    ]);
    let says: Arc<dyn MediaSource> = Media::with(vec![]);
    cx.update(|cx| row_facts::init_with(cx, says));
    let mut env = env(cx, &disk, thumbs);
    env.settle(|env| env.service.read_with(&env.visual, |t, _| t.held_count() == 4));
    env
}

fn choose(env: &mut Env) {
    env.visual
        .update(|_, cx| state::update(cx, |s| s.thumbnails.type_icons = true));
    env.frame();
}

/// The tiles with such an icon, each with what a screen reader says of it.
fn with_icons(env: &mut Env) -> Vec<(usize, String)> {
    env.frame();
    env.visual.update(|window, _| {
        let icon = |tile: usize| window.try_find(("file-grid-type", tile));
        let said = |tile: usize| Some((tile, icon(tile)?.label()?.to_owned()));
        (0..5).filter_map(said).collect()
    })
}

fn bounds(env: &mut Env, id: (&'static str, usize)) -> Bounds<Pixels> {
    env.visual.update(|window, _| window.find(id).bounds())
}

fn is_seen(env: &mut Env, tile: usize) -> bool {
    env.frame();
    env.visual
        .update(|window, _| window.find(("file-grid-type", tile)).in_sight())
}

fn point_at(env: &mut Env, tile: usize) {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.hover(("file-grid-tile", tile), cx);
    });
}

#[gpui_kit::test]
fn the_types_icon_gives_way_to_a_name_that_comes_with_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = all_sorts(cx);
    choose(&mut env);
    // Its name is under the picture in the grid, and over the picture's foot in Photos.
    for (view, stays) in [(ViewMode::Grid, true), (ViewMode::Photos, false)] {
        env.explorer.update(&mut env.visual, |e, cx| e.set_view(view, None, cx));
        env.visual.run_until_parked();
        point_at(&mut env, 0);
        assert!(is_seen(&mut env, 1), "{view:?}");
        point_at(&mut env, 1);
        assert_eq!(is_seen(&mut env, 1), stays, "{view:?}");
    }
}

#[gpui_kit::test]
fn the_types_icon_stands_above_a_name_that_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = all_sorts(cx);
    choose(&mut env);
    env.explorer
        .update(&mut env.visual, |e, cx| e.set_view(ViewMode::Photos, None, cx));
    env.visual.run_until_parked();
    let resting = bounds(&mut env, ("file-grid-type", 1));
    env.click(1);
    env.frame();
    let icon = bounds(&mut env, ("file-grid-type", 1));
    let name = bounds(&mut env, ("file-grid-plate", 1));
    assert!(resting.bottom() > name.top(), "it is in the corner until then");
    assert!(icon.bottom() <= name.top(), "{icon:?} over {name:?}");
}

#[gpui_kit::test]
fn a_thumbnail_has_its_types_icon_once_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = all_sorts(cx);
    for view in [ViewMode::Grid, ViewMode::Photos] {
        env.explorer.update(&mut env.visual, |e, cx| e.set_view(view, None, cx));
        env.visual.run_until_parked();
        env.visual
            .update(|_, cx| state::update(cx, |s| s.thumbnails.type_icons = false));
        assert_eq!(with_icons(&mut env), [], "{view:?}");
        choose(&mut env);
        // A folder, a program and a file without a thumbnail are shown by an icon as it is.
        let icons = [(1, "JPG image".to_owned()), (2, "MP4 video".to_owned())];
        assert_eq!(with_icons(&mut env), icons, "{view:?}");
    }
}

#[gpui_kit::test]
fn the_types_icon_is_in_the_corner_where_a_line_ends_and_the_other_marks_beside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = all_sorts(cx);
    choose(&mut env);
    for is_rtl in [false, true] {
        testing::set_rtl(is_rtl);
        env.explorer.update(&mut env.visual, |_, cx| cx.notify());
        env.frame();
        let picture = bounds(&mut env, ("file-grid-picture", 2));
        let icon = bounds(&mut env, ("file-grid-type", 2));
        let cloud = bounds(&mut env, ("file-grid-cloud", 2));
        for mark in [icon, cloud] {
            assert!(
                mark.top() > picture.center().y,
                "{mark:?} is at the foot of {picture:?}"
            );
            assert!(picture.contains(&mark.origin) && picture.contains(&mark.bottom_right()));
        }
        assert_eq!(icon.center().x < picture.center().x, is_rtl, "{icon:?} in {picture:?}");
        assert_eq!(icon.center().x < cloud.center().x, is_rtl);
        assert!(!icon.intersects(&cloud), "{icon:?} and {cloud:?}");
    }
    testing::set_rtl(false);
}
