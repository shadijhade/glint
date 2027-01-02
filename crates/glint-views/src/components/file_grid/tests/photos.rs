//! The Photos view: pictures and videos side by side, each in its own shape; what one looks at stays where it is while the
//! shapes become known; and the keyboard, the pointer and the zoom do there what they do in the grid.

use super::*;
use crate::components::row_facts::fake::Media;
use crate::components::row_facts::{self, MediaSource};
use crate::explorer::{Deleting, tags};
use glint_model::entries::{FileEntry, MediaFacts};
use glint_model::grid::TileSize;
use std::sync::Arc;

/// How wide and how high the photos of the tests are, by turns.
const SIZES: [(u16, u16); 5] = [(1500, 1000), (800, 1200), (1000, 1000), (1920, 1080), (3000, 1000)];

fn name(n: usize) -> String {
    format!("p{n:04}.jpg")
}

/// `C:\x` with `count` photos, and `C:\y` with a few others.
fn photos(count: usize) -> FakeDisk {
    let disk = FakeDisk::new();
    let photo = |dir: &str, n: usize| file(dir, &name(n), 2_000, 1);
    disk.folder("C:\\x", (0..count).map(|n| photo("C:\\x", n)).collect());
    disk.folder("C:\\y", (0..9).map(|n| photo("C:\\y", n)).collect());
    disk
}

/// Files that say of themselves how large the photos in them are.
fn that_say_so(count: usize) -> Arc<Media> {
    let paths: Vec<String> = (0..count).map(|n| format!("C:\\x\\{}", name(n))).collect();
    let facts = |n: usize| {
        let (width, height) = SIZES[n % SIZES.len()];
        MediaFacts {
            width: Some(width.into()),
            height: Some(height.into()),
            ..MediaFacts::default()
        }
    };
    Media::with(
        paths
            .iter()
            .enumerate()
            .map(|(n, path)| (path.as_str(), facts(n)))
            .collect(),
    )
}

/// What Windows makes of the first `count` photos: small pictures in the shapes of theirs.
fn pictures(count: usize) -> Rc<Fake> {
    let thumbs = plain();
    for n in 0..count {
        let (width, height) = SIZES[n % SIZES.len()];
        let small = |side: u16| u32::from(side) * 240 / u32::from(width.max(height));
        let picture = answer(small(width), small(height), [9, 9, 9, 255], true, Origin::Made);
        let path = format!("C:\\x\\{}", name(n));
        thumbs.answers.borrow_mut().insert(path, picture);
    }
    thumbs
}

/// `C:\x` of `disk`, shown as photos.
fn wall(cx: &mut TestAppContext, disk: &FakeDisk, says: Arc<dyn MediaSource>, thumbs: Rc<Fake>) -> Env {
    cx.update(|cx| row_facts::init_with(cx, says));
    let mut env = env(cx, disk, thumbs);
    env.show(ViewMode::Photos);
    env
}

/// `C:\x` with `count` photos whose files say how large they are.
fn wall_of(cx: &mut TestAppContext, count: usize) -> Env {
    wall(cx, &photos(count), that_say_so(count), pictures(count))
}

impl Env {
    fn show(&mut self, view: ViewMode) {
        self.explorer
            .update(&mut self.visual, |e, cx| e.set_view(view, None, cx));
        self.settled();
    }

    /// Draws until what is read of the files moves nothing any more.
    fn settled(&mut self) {
        let mut before = None;
        loop {
            self.visual.run_until_parked();
            self.frame();
            let laid = self.grid.read_with(&self.visual, |grid, _| grid.photos.laid());
            if before.replace(laid) == Some(laid) {
                return;
            }
        }
    }

    /// The tiles that are drawn, each with its number.
    fn tiles(&mut self) -> Vec<(usize, Bounds<Pixels>)> {
        let count = self.tiling().count();
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let tile = |i: usize| Some((i, window.try_find(("file-grid-tile", i))?.bounds()));
            (0..count).filter_map(tile).collect()
        })
    }

    fn tile(&mut self, i: usize) -> Bounds<Pixels> {
        let tiles = self.tiles();
        let tile = tiles.iter().find(|(at, _)| *at == i);
        tile.unwrap_or_else(|| panic!("tile {i} is not drawn: {tiles:?}")).1
    }

    /// The part of the window that the tiles are in.
    fn body(&mut self) -> Bounds<Pixels> {
        testing::bounds_of(&mut self.visual, "file-grid-body")
    }

    /// The first tile that is in the view, and how much of it is over the view's top, as a share of its height.
    fn at_the_top(&mut self) -> (usize, f32) {
        let top = self.body().top();
        let tiles = self.tiles();
        let (i, tile) = tiles
            .iter()
            .find(|(_, tile)| tile.bottom() > top)
            .expect("tiles are drawn");
        (*i, (top - tile.top()) / tile.size.height)
    }

    fn scroll_to_pixel(&mut self, top: f32) {
        self.grid.update(&mut self.visual, |grid, cx| {
            grid.set_scroll_top(top);
            cx.notify();
        });
        self.frame();
    }

    fn scrolled(&self) -> f32 {
        self.grid.read_with(&self.visual, |grid, _| grid.scroll_top())
    }

    /// The photo in the middle of the view, or one near it.
    fn in_the_middle(&mut self) -> usize {
        let (middle, tiles) = (self.body().center(), self.tiles());
        let there = tiles.iter().find(|(_, tile)| tile.contains(&middle));
        there.unwrap_or(&tiles[tiles.len() / 2]).0
    }

    /// Turns the wheel by a line, towards the start or the end as `lines` says, and returns how far on that brings what
    /// was at the top. Photos that become known on the way are higher or lower than they were taken for.
    fn wheeled(&mut self, lines: f32) -> f32 {
        let (first, over) = self.at_the_top();
        self.wheel(lines, Modifiers::default());
        self.settled();
        let view = f32::from(self.body().size.height);
        (self.scrolled() - self.tiling().top_with(Held::Top(first, over), view)) * -lines.signum()
    }

    fn focused(&self) -> usize {
        let focus = self.focus().expect("a tile has the keyboard");
        let number = focus.trim_start_matches('p').trim_end_matches(".jpg");
        number.parse().expect("a photo")
    }
}

fn ratio_of(tile: &Bounds<Pixels>) -> f32 {
    f32::from(tile.size.width) / f32::from(tile.size.height)
}

/// The tiles row by row.
fn rows_of(tiles: &[(usize, Bounds<Pixels>)]) -> Vec<Vec<(usize, Bounds<Pixels>)>> {
    let rows = tiles.chunk_by(|(_, a), (_, b)| a.top() == b.top());
    rows.map(<[_]>::to_vec).collect()
}

#[gpui_kit::test]
fn photos_fill_their_rows_each_in_its_own_shape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 80);
    let (body, tiles) = (env.body(), env.tiles());
    for (i, tile) in &tiles {
        let (width, height) = SIZES[i % SIZES.len()];
        let off = ratio_of(tile) * f32::from(height) / f32::from(width);
        assert!((off - 1.).abs() < 0.02, "photo {i} of {width} x {height}: {tile:?}");
    }
    let rows = rows_of(&tiles);
    assert!(rows.len() > 2, "{} rows", rows.len());
    // All but the last, which goes on below.
    for row in rows.iter().take(rows.len() - 1) {
        let (first, last) = (row[0].1, row[row.len() - 1].1);
        let ends = (first.left() - body.left(), body.right() - last.right());
        assert_eq!(ends.0, px(10.), "half a rem, and half of what is between two photos");
        // The scroll bar has its room there too.
        assert!((f32::from(ends.1) - 22.).abs() < 1.5, "{ends:?}");
        for pair in row.windows(2) {
            assert_eq!(pair[1].1.left() - pair[0].1.right(), px(4.));
            assert_eq!(pair[0].1.size.height, pair[1].1.size.height);
        }
    }
}

#[gpui_kit::test]
fn a_photo_has_the_shape_of_its_thumbnail_where_its_file_says_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let thumbs = plain();
    let upright = answer(80, 120, [9, 9, 9, 255], true, Origin::Made);
    thumbs.answers.borrow_mut().insert("C:\\x\\p0000.jpg".into(), upright);
    let mut env = wall(cx, &photos(3), Media::with(vec![]), thumbs);
    let [upright, none] = [0, 1].map(|i| ratio_of(&env.tile(i)));
    assert!((upright - 2. / 3.).abs() < 0.02, "{upright}");
    // One that can't be read is shown by its type's icon, as in the grid.
    assert!((none - 1.).abs() < 0.02, "{none}");
}

#[gpui_kit::test]
fn a_thumbnail_is_asked_for_as_large_as_the_photo_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let thumbs = pictures(30);
    let mut env = wall(cx, &photos(30), that_say_so(30), thumbs.clone());
    let scale = env.visual.update(|window, _| window.scale_factor());
    for (i, tile) in env.tiles() {
        let path = format!("C:\\x\\{}", name(i));
        let asked = thumbs.asked.borrow();
        let largest = asked.iter().filter(|ask| ask.path == path).map(|ask| ask.size).max();
        let long = f32::from(tile.size.width.max(tile.size.height)) * scale;
        let largest = f32::from(u16::try_from(largest.unwrap_or_default()).expect("a size in pixels"));
        assert!(largest * 1.1 >= long, "photo {i} is {long} long, of {largest}");
    }
}

/// Files that never say anything.
struct Mute;

impl MediaSource for Mute {
    fn read(&self, _: Vec<String>) -> tags::Fut<Vec<Option<MediaFacts>>> {
        Box::pin(std::future::pending())
    }
}

#[gpui_kit::test]
fn the_photos_of_a_folder_wait_a_moment_for_their_shapes_and_no_longer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let thumbs = plain();
    let all = (0..40).map(|n| format!("C:\\x\\{}", name(n)));
    thumbs.held_back.borrow_mut().extend(all);
    let mut env = wall(cx, &photos(40), Arc::new(Mute), thumbs);
    let waits = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.photos.waits());
    assert!(waits(&env));
    env.visual.executor().advance_clock(Duration::from_millis(200));
    env.settled();
    assert!(!waits(&env), "they are shown as usual photos");
    let ratio = ratio_of(&env.tile(0));
    assert!((ratio - 1.5).abs() < 0.02, "{ratio}");
    // Elsewhere in the folder they are not waited for again.
    env.scroll_to_pixel(300.);
    assert!(!waits(&env));
}

#[gpui_kit::test]
fn what_is_at_the_top_stays_there_while_shapes_become_known(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 900);
    // Far down, where nothing was read yet.
    env.scroll_to_pixel(9_000.);
    let laid = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.photos.laid());
    let (before, (first, over)) = (laid(&env), env.at_the_top());
    env.settled();
    assert!(laid(&env) > before, "their shapes came in");
    let tile = env.tile(first);
    let now = (env.body().top() - tile.top()) / tile.size.height;
    assert!(
        (now - over).abs() < 0.02,
        "photo {first} was {over} over the top, and is {now}"
    );
    // And it does not drift from frame to frame.
    let top = env.scrolled();
    for _ in 0..5 {
        env.frame();
    }
    assert!((env.scrolled() - top).abs() < 0.01);
}

/// What else scrolls ends a wheel's glide where it is. Photos that are laid out anew over the view don't.
#[gpui_kit::test]
fn a_notch_of_the_wheel_goes_all_its_way_while_shapes_become_known(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 900);
    env.visual.update(|_, cx| cx.set_reduce_motion(false));
    // Far down, where nothing was read yet.
    env.scroll_to_pixel(9_000.);
    let laid = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.photos.laid());
    let (before, (first, over)) = (laid(&env), env.at_the_top());
    env.wheel(-3., Modifiers::default());
    env.settled();
    assert!(laid(&env) > before, "their shapes came in");
    let mut was = f32::NAN;
    while (env.scrolled() - was).abs() > 0.01 || was.is_nan() {
        was = env.scrolled();
        env.visual.update(Window::simulate_next_frame);
        env.frame();
    }
    let view = f32::from(env.body().size.height);
    let gone = env.scrolled() - env.tiling().top_with(Held::Top(first, over), view);
    // Photos on the way have become higher or lower.
    assert!((gone - 100.).abs() < 25., "{gone}");
}

/// Issue #158: every frame brought the selected photo back that the wheel had taken a part of out of the view. The one
/// that a delete selects too.
#[gpui_kit::test]
fn the_wheel_goes_on_past_the_selected_photo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 900);
    env.scroll_to_pixel(4_000.);
    env.settled();
    let chosen = env.in_the_middle();
    env.click(chosen);
    let past_it = |env: &mut Env, photo: usize| {
        for lines in [-1., 1.] {
            for turn in 0..24 {
                let gone = env.wheeled(lines);
                assert!((gone - 33.).abs() < 12., "turn {turn} of {lines} went {gone}");
            }
            let view = env.scrolled()..env.scrolled() + f32::from(env.body().size.height);
            let cell = env.tiling().cell(photo).expect("it is laid out");
            let top = nearest_f32(cell.top);
            let is_in_view = top + cell.height > view.start && top < view.end;
            assert_eq!(is_in_view, lines > 0., "it went out of the view, and came back");
        }
    };
    past_it(&mut env, chosen);
    let path = |photo: usize| PathBuf::from(format!("C:\\x\\{}", name(photo)));
    let deleting = env.explorer.update(&mut env.visual, |e, cx| {
        e.delete_paths(vec![path(chosen)], Deleting::ToRecycleBin, Some(path(chosen + 1)), cx)
    });
    env.visual.foreground_executor().block_test(deleting);
    env.settled();
    assert_eq!(env.focused(), chosen + 1);
    // It has the place of the one that went.
    past_it(&mut env, chosen);
}

#[gpui_kit::test]
fn the_view_stays_at_the_top_as_the_first_shapes_become_known(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 60);
    assert!(env.scrolled().abs() < 0.01);
    assert_eq!(env.tiles()[0].0, 0);
}

#[gpui_kit::test]
fn up_and_down_go_to_the_photo_over_or_under_and_come_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 120);
    let rows = rows_of(&env.tiles());
    for (i, tile) in rows[0].clone() {
        env.click(i);
        env.press("down");
        let under = env.focused();
        assert!(rows[1].iter().any(|(at, _)| *at == under), "{under} is in the next row");
        let under = env.tile(under);
        let middle = tile.center().x;
        assert!(
            under.left() <= middle + px(4.) && middle <= under.right() + px(4.),
            "under {i}"
        );
        env.press("down");
        env.press("up");
        env.press("up");
        assert_eq!(env.focused(), i, "back where it began");
    }
    env.press("end");
    assert_eq!(env.focused(), 119);
    let (body, last) = (env.body(), env.tile(119));
    assert!(last.bottom() <= body.bottom(), "the last one is in view");
}

#[gpui_kit::test]
fn a_marquee_selects_the_photos_it_touches(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 60);
    for is_rtl in [false, true] {
        testing::mirror(&mut env.visual, is_rtl);
        env.settled();
        let (body, tiles) = (env.body(), env.tiles());
        // From beside the first photo to the middle of the second row.
        let edge = if is_rtl {
            body.right() - px(4.)
        } else {
            body.left() + px(4.)
        };
        let from = point(edge, tiles[0].1.center().y);
        let to = point(body.center().x, rows_of(&tiles)[1][0].1.center().y);
        env.visual.update(|window, cx| {
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(to, Some(MouseButton::Left), cx);
            window.pointer_up(to, MouseButton::Left, cx);
        });
        let (left, right) = (from.x.min(to.x), from.x.max(to.x));
        let touched = |tile: &Bounds<Pixels>| {
            tile.left() < right && tile.right() > left && tile.top() < to.y && tile.bottom() > from.y
        };
        let wanted: Vec<String> = tiles
            .iter()
            .filter(|(_, tile)| touched(tile))
            .map(|(i, _)| name(*i))
            .collect();
        let mut chosen = env.selected();
        chosen.sort();
        assert!(chosen.len() > 2, "{chosen:?}");
        assert_eq!(chosen, wanted, "right to left: {is_rtl}");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn photos_are_mirrored_where_one_reads_from_the_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 60);
    let (body, tiles) = (env.body(), env.tiles());
    testing::mirror(&mut env.visual, true);
    env.settled();
    for ((i, tile), (_, mirrored)) in tiles.iter().zip(env.tiles()) {
        let ends = (tile.left() - body.left(), body.right() - mirrored.right());
        assert!(
            (f32::from(ends.0) - f32::from(ends.1)).abs() < 1.,
            "photo {i}: {ends:?}"
        );
        assert_eq!(tile.top(), mirrored.top());
    }
    // The left arrow goes on to the next photo there.
    env.click(1);
    env.press("left");
    assert_eq!(env.focused(), 2);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_grid_and_the_photos_show_the_same_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 600);
    env.scroll_to_pixel(6_000.);
    env.settled();
    let seen = env.in_the_middle();
    env.click(seen);
    for view in [ViewMode::Grid, ViewMode::Photos] {
        env.show(view);
        let (body, tile) = (env.body(), env.tile(seen));
        assert!(
            tile.top() >= body.top() && tile.bottom() <= body.bottom(),
            "{view:?}: {tile:?}"
        );
    }
    assert_eq!(env.focused(), seen);
}

/// The picture of an upright photo is as high in the grid as one that lies is wide, and so it is among the photos: by the
/// square that each is in, one flies from the size it had.
#[gpui_kit::test]
fn pictures_fly_from_the_grid_to_the_photos_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 60);
    env.visual.update(|_, cx| cx.set_reduce_motion(false));
    let flight = |env: &Env, i: usize| {
        let path = PathBuf::from(format!("C:\\x\\{}", name(i)));
        env.visual.read(|cx| env.grid.read(cx).morph.as_ref()?.from(&path, cx))
    };
    assert_eq!(flight(&env, 0), None, "a folder that opens just shows its photos");
    let near = |a: Bounds<Pixels>, b: Bounds<Pixels>| {
        let off = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 1.5;
        off(a.left(), b.left()) && off(a.top(), b.top()) && off(a.size.width, b.size.width)
    };
    let upright = env.tile(1);
    env.show(ViewMode::Grid);
    let from = flight(&env, 1).expect("it flies");
    let square = Bounds::centered_at(upright.center(), size(upright.size.height, upright.size.height));
    assert!(near(from, square), "{from:?} against {square:?}");
    let picture = env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("file-grid-picture", 1usize)).bounds()
    });
    env.show(ViewMode::Photos);
    let from = flight(&env, 1).expect("it flies back");
    assert!(near(from, picture), "{from:?} against {picture:?}");
    // They are there after a moment.
    env.visual.executor().advance_clock(Duration::from_secs(2));
    env.settled();
    assert_eq!(flight(&env, 1), None);
    env.visual.update(|_, cx| cx.set_reduce_motion(true));
    env.show(ViewMode::Grid);
    assert_eq!(flight(&env, 1), None, "under reduced motion they just change places");
}

#[gpui_kit::test]
fn a_folder_is_shown_where_it_was_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = photos(600);
    let mut env = wall(cx, &disk, that_say_so(600), pictures(600));
    env.scroll_to_pixel(4_000.);
    env.settled();
    let first = env.grid.read_with(&env.visual, |grid, _| grid.scroll_top());
    let first = env.tiling().first_at(first);
    env.go("C:\\y");
    env.show(ViewMode::Photos);
    assert!(env.scrolled().abs() < 1.);
    env.go("C:\\x");
    env.settled();
    assert_eq!(env.tiling().first_at(env.scrolled() + 1.), first);
}

#[gpui_kit::test]
fn the_zoom_makes_photos_larger_and_ends_in_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 200);
    let events = events_of(&mut env);
    // Rows are as high as their photos fill them, so one of them says little: all of them take more room.
    let height = env.tiling().height();
    env.wheel(3., Modifiers::control());
    env.settled();
    assert_eq!(env.tile_size(), TileSize::Large);
    assert!(env.tiling().height() > height * 1.3);
    env.click(0);
    env.act(&GridReset);
    for _ in 0..2 {
        env.act(&GridSmaller);
    }
    env.settled();
    assert_eq!(env.tile_size(), TileSize::Small);
    assert!(events.borrow().is_empty());
    zoom_over(&mut env, 1, -3.);
    assert!(
        matches!(events.borrow().as_slice(), [FileGridEvent::ZoomOut { anchor: Some(_) }]),
        "{:?}",
        events.borrow()
    );
}

#[gpui_kit::test]
fn folders_and_files_begin_rows_of_their_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let folders = ["a", "b"].map(|name| folder("C:\\x", name));
    let photos = (0..6).map(|n| file("C:\\x", &name(n), 2_000, 1));
    disk.folder("C:\\x", folders.into_iter().chain(photos).collect());
    let mut env = wall(cx, &disk, that_say_so(6), pictures(6));
    let tiles = env.tiles();
    let [a, b, first] = [0, 1, 2].map(|i| tiles[i].1);
    assert_eq!(a.top(), b.top());
    assert!((ratio_of(&a) - 1.).abs() < 0.03, "{a:?}");
    assert!(first.top() >= a.bottom());
    assert_eq!(first.left(), a.left());
    // A folder says its name, and a photo only while it is pointed at.
    assert!(testing::has(&mut env.visual, "a"));
}

#[gpui_kit::test]
fn a_video_says_how_long_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let files: Vec<FileEntry> = ["one.mp4", "two.jpg"].map(|name| file("C:\\x", name, 9, 1)).into();
    disk.folder("C:\\x", files);
    let facts = |duration| MediaFacts {
        width: Some(1920),
        height: Some(1080),
        duration,
        ..MediaFacts::default()
    };
    let says = Media::with(vec![
        ("C:\\x\\one.mp4", facts(Some(185.))),
        ("C:\\x\\two.jpg", facts(None)),
    ]);
    let thumbs = plain();
    for name in ["one.mp4", "two.jpg"] {
        let frame = answer(192, 108, [9, 9, 9, 255], true, Origin::Made);
        thumbs.answers.borrow_mut().insert(format!("C:\\x\\{name}"), frame);
    }
    let mut env = wall(cx, &disk, says, thumbs);
    let has_length = [0usize, 1].map(|i| testing::has_id(&mut env.visual, ("file-grid-length", i)));
    assert_eq!(has_length, [true, false]);
}

#[gpui_kit::test]
fn the_box_that_renames_an_upright_photo_is_wide_enough_and_stays_in_the_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = wall_of(cx, 30);
    env.click(0);
    env.act(&GridSmaller);
    env.settled();
    let body = env.body();
    // The second photo is upright, and the first one begins the row.
    for i in [1, 0] {
        env.click(i);
        env.explorer.update(&mut env.visual, |e, cx| e.begin_rename(None, cx));
        env.frame();
        env.settle(|env| testing::has_id(&mut env.visual, "file-grid-rename"));
        let (field, tile) = (testing::bounds_of(&mut env.visual, "file-grid-rename"), env.tile(i));
        assert!(field.size.width >= px(120.), "{field:?} in {tile:?}");
        assert!(field.left() >= body.left() && field.right() <= body.right());
        assert!(field.bottom() <= tile.bottom() + px(2.) && field.top() >= tile.top() - px(8.));
        env.press("escape");
    }
}
