//! The grid's tiles on their way to their places after a few items came or went (`settle.rs`).

use super::*;
use crate::components::file_grid::settle::Way;

fn names(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("f{n:03}.dat")).collect()
}

/// The folder `C:\x` holds the files `names` now, and the grid has read it again and drawn it.
fn now_holds(env: &mut Env, disk: &FakeDisk, names: &[String]) {
    disk.folder("C:\\x", names.iter().map(|name| file("C:\\x", name, 1, 4)).collect());
    env.explorer
        .update(&mut env.visual, |e, cx| e.reload(None, cx).detach());
    let count = names.len();
    env.settle(|env| {
        env.explorer.read_with(&env.visual, |e, _| {
            e.pane_tab(0).is_some_and(|tab| !tab.loading && tab.rows.len() == count)
        })
    });
    env.frame();
}

/// Which tile `name` is.
fn tile_of(env: &Env, name: &str) -> usize {
    let path = PathBuf::from(format!("C:\\x\\{name}"));
    env.explorer
        .read_with(&env.visual, |e, _| {
            e.pane_tab(0).and_then(|tab| tab.rows.position_of(&path))
        })
        .expect("the file has a tile")
}

/// How tile `tile` is drawn in this frame, while the tiles are on their way.
fn way_of(env: &mut Env, tile: usize) -> Option<Way> {
    env.frame();
    env.grid.read_with(&env.visual, |grid, cx| {
        let settle = grid.settle.tiles.as_ref()?;
        settle.way(tile, settle.progress(cx.background_executor().now())?)
    })
}

/// How many tiles that went from the rows they were in are drawn on their way out in this frame.
fn going_out(env: &mut Env) -> usize {
    env.frame();
    env.grid.read_with(&env.visual, |grid, _| {
        grid.settle.tiles.as_ref().map_or(0, |settle| settle.gone().len())
    })
}

fn settling(env: &mut Env) -> bool {
    env.frame();
    env.grid.read_with(&env.visual, |grid, _| grid.settle.tiles.is_some())
}

#[gpui_kit::test]
fn tiles_after_a_file_that_went_come_a_place_nearer_and_one_that_came_is_uncovered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let mut env = env(cx, &disk, plain());
    env.visual.update(|_, cx| cx.set_reduce_motion(false));
    // Other files altogether are simply shown.
    now_holds(&mut env, &disk, &names(12));
    assert!(!settling(&mut env), "another folder's worth");
    // One goes: the tiles after it are drawn where they were, a place on, and come nearer.
    let mut fewer = names(12);
    fewer.remove(1);
    now_holds(&mut env, &disk, &fewer);
    assert_eq!(way_of(&mut env, 0), None, "the tile before it stays");
    for tile in [1, 5, 10] {
        let way = way_of(&mut env, tile).expect("on its way");
        assert!(
            way.on > 0. && way.on <= 1. && way.down == 0. && way.shown.is_none(),
            "tile {tile}: {way:?}"
        );
    }
    // The one that went is drawn while they come over it, and so is the first tile of each row after it, which is
    // in the row before now.
    let cols = env
        .grid
        .read_with(&env.visual, |grid, _| grid.metrics.expect("drawn").cols);
    assert_eq!(going_out(&mut env), 1 + 11 / cols, "{cols} across");
    // Every tile is laid out, and pressed, where it rests.
    env.click(1);
    assert_eq!(env.selected(), ["f002.dat"]);
    // They get there, and the grid is still.
    env.visual.executor().advance_clock(Duration::from_millis(400));
    assert!(!settling(&mut env));
    // One comes: the tile on its place goes a place on, and uncovers it as it does.
    let mut more = fewer.clone();
    more.push("f000a.dat".to_string());
    now_holds(&mut env, &disk, &more);
    let came = tile_of(&env, "f000a.dat");
    assert!(came < 11, "it sorts among the others: {came}");
    let way = way_of(&mut env, came).expect("coming");
    assert!(
        way.on == 0. && matches!(way.shown, Some((from, to)) if from == 0. && to < 0.5),
        "{way:?}"
    );
    let next = way_of(&mut env, came + 1).expect("on its way");
    assert!((-1. ..0.).contains(&next.on) && next.shown.is_none(), "{next:?}");
    // Another order is another grid: it is simply shown.
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_sort(
            Sort {
                key: SortKey::Name,
                desc: true,
            },
            cx,
        );
    });
    assert!(!settling(&mut env), "sorted the other way");
    // And so is every change with motion reduced.
    env.visual.update(|_, cx| cx.set_reduce_motion(true));
    now_holds(&mut env, &disk, &fewer);
    assert!(!settling(&mut env));
}

#[gpui_kit::test]
fn at_its_end_a_grid_that_lost_its_last_row_brings_the_tiles_down_to_where_it_ends_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let mut env = env(cx, &disk, plain());
    env.visual.update(|_, cx| cx.set_reduce_motion(false));
    env.widen(700.);
    let (cols, row) = env.grid.read_with(&env.visual, |grid, _| {
        let metrics = grid.metrics.expect("drawn");
        (metrics.cols, metrics.row_height)
    });
    // Rows enough to scroll, and one tile alone on the last one.
    let count = cols * 12 + 1;
    now_holds(&mut env, &disk, &names(count));
    env.visual.executor().advance_clock(Duration::from_millis(400));
    env.grid.update(&mut env.visual, |grid, _| grid.set_scroll_top(1e6));
    env.frame();
    let end = env.grid.read_with(&env.visual, |grid, _| grid.scroll_top());
    assert!(end > row, "scrolled to its end: {end}");
    // The last tile goes, and its row with it: the grid ends a row sooner, and the tiles that stay in view are
    // drawn where they were, a row up, and come down.
    now_holds(&mut env, &disk, &names(count - 1));
    let top = env.grid.read_with(&env.visual, |grid, _| grid.scroll_top());
    assert!((end - top - row).abs() < 1., "a row back: {end} to {top}");
    for tile in [count - 2, count - 1 - cols] {
        let way = way_of(&mut env, tile).expect("on its way");
        assert!(
            way.on == 0. && (-1. ..0.).contains(&way.down) && way.shown.is_none(),
            "tile {tile}: {way:?}"
        );
    }
    assert_eq!(going_out(&mut env), 1, "the last tile goes down out of view");
    env.visual.executor().advance_clock(Duration::from_millis(400));
    assert!(!settling(&mut env));
}
