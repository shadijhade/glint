//! Headless tests of the grid: what it draws on a fake disk (labels and roles), that clicks, keys and the wheel change
//! the explorer, thumbnails asked for and cancelled, an Arabic name, and the Arabic interface mirroring.
#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

use super::thumbnail::Origin;
use super::thumbnail::tests::{Fake, answer};
use super::thumbnail::{self, Ask, Fut, ThumbSource, Thumbnail, Thumbnails};
use super::*;
use crate::actions::QuickLook;
use crate::components::shortened::drawn_instead;
use crate::core_bridge::CallError;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{AddRequest, FileOp, LaunchTarget, NavOptions, ViewMode};
use crate::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent, DropPlace};
use crate::plugins::fake::{fake, fake_with_marks};
use crate::plugins::look_again;
use crate::testing::{Scratch, under};
use crate::{drops, testing};
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_model::plugins::OfPlugin;
use gpui_kit::base::ScrollbarMode;
use gpui_kit::component::Theme;
use gpui_kit::test::{ElementSnapshot, TestEventExt as _, TestQueryExt as _, TestWindowExt};
use gpui_kit::{InputEvent as _, TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};
use std::time::Duration;

/// A folder `C:\x` with a folder, pictures, an Arabic name and `more` plain files.
fn disk(more: usize) -> FakeDisk {
    let disk = FakeDisk::new();
    let mut entries = vec![
        folder("C:\\x", "docs"),
        file("C:\\x", "a.jpg", 2_000, 1),
        file("C:\\x", "b.txt", 10, 2),
        file("C:\\x", "تقرير الربع.pdf", 5_000, 3),
    ];
    for n in 0..more {
        entries.push(file("C:\\x", &format!("f{n:03}.dat"), 1, 4));
    }
    disk.folder("C:\\x", entries);
    disk.folder("C:\\x\\docs", vec![file("C:\\x\\docs", "inner.txt", 1, 1)]);
    disk.folder("C:\\empty", vec![]);
    disk
}

struct Env {
    visual: VisualTestContext,
    grid: Entity<FileGrid>,
    explorer: Entity<Explorer>,
    service: Entity<Thumbnails>,
}

fn env(cx: &mut TestAppContext, disk: &FakeDisk, thumbs: Rc<Fake>) -> Env {
    cx.update(testing::init);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let source: Rc<dyn ThumbSource> = Rc::new(thumbs);
    let service = cx.update(|cx| thumbnail::init_with(cx, source));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path("C:\\x"), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    explorer.update(cx, |e, cx| e.set_view(ViewMode::Grid, None, cx));
    let (mut visual, grid) = testing::open_window(cx, |window, cx| cx.new(|cx| FileGrid::new(0, window, cx)));
    grid.update(&mut visual, |grid, cx| {
        grid.type_ahead = cx.new(|_| TypeAhead::new(testing::english_and_arabic));
    });
    Env {
        visual,
        grid,
        explorer,
        service,
    }
}

impl Env {
    fn frame(&mut self) {
        self.visual.update(TestWindowExt::render_frame);
    }

    fn click(&mut self, tile: usize) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(("file-grid-tile", tile), cx);
        });
    }

    fn press(&mut self, keys: &str) {
        self.visual.update(|window, cx| window.press(keys, cx));
    }

    fn go(&mut self, path: &str) {
        let path = path.to_string();
        let target = Location::parse(&path);
        self.explorer
            .update(&mut self.visual, |e, cx| e.navigate(target, NavOptions::default(), cx));
        // The listing arrives through the executors; wait for the folder to be the one shown.
        self.settle(|env| {
            env.path() == path
                && env
                    .explorer
                    .read_with(&env.visual, |e, _| !e.pane_tab(0).is_some_and(|t| t.loading))
        });
    }

    fn selected(&self) -> Vec<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            e.pane_tab(0)
                .map(|t| t.selection.iter().map(testing::name_of).collect())
                .unwrap_or_default()
        })
    }

    fn focus(&self) -> Option<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            e.pane_tab(0).and_then(|t| t.selection.focus().map(testing::name_of))
        })
    }

    fn path(&self) -> String {
        self.explorer
            .read_with(&self.visual, |e, _| e.current_location().text().into_owned())
    }

    fn tile_names(&mut self) -> Vec<String> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_all_by_role(Role::ListBoxOption)
                .iter()
                .filter_map(|tile| tile.label().map(str::to_string))
                .collect()
        })
    }

    fn settle(&mut self, done: impl FnMut(&mut Env) -> bool) {
        let round = |env: &mut Env| {
            env.visual.run_until_parked();
            env.frame();
        };
        testing::until(self, "the grid's state", round, done);
    }

    fn wheel(&mut self, lines: f32, modifiers: Modifiers) {
        let at = testing::bounds_of(&mut self.visual, "file-grid-body").center();
        self.wheel_at(at, lines, modifiers);
    }

    fn wheel_at(&mut self, at: Point<Pixels>, lines: f32, modifiers: Modifiers) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.dispatch_event(
                ScrollEvent {
                    position: at,
                    delta: ScrollDelta::Lines(point(0., lines)),
                    modifiers,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        });
    }

    /// Two fingers on a touchpad over the middle of the grid, going `delta` further apart (together below zero).
    fn pinch(&mut self, delta: f32) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let at = window.find("file-grid-body").bounds().center();
            window.dispatch_event(
                PinchEvent {
                    position: at,
                    delta,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        });
    }

    fn tile_size(&self) -> glint_model::grid::TileSize {
        self.explorer.read_with(&self.visual, |e, cx| e.tile_size(None, cx))
    }

    /// Where the tiles were drawn last.
    fn tiling(&self) -> Tiling {
        self.grid.read_with(&self.visual, |grid, _| {
            grid.metrics.as_ref().expect("the grid is drawn").tiling.clone()
        })
    }

    /// The square a tile's picture is drawn in.
    fn thumb(&self) -> f32 {
        self.grid.read_with(&self.visual, |grid, _| grid.thumb)
    }

    /// Makes the window `width` wide, and draws the grid for that.
    fn widen(&mut self, width: f32) {
        self.visual.simulate_resize(size(px(width), px(700.)));
        self.frame();
        self.visual.run_until_parked();
        self.frame();
    }

    fn act(&mut self, action: &impl Action) {
        self.visual
            .update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
    }
}

mod ahead;
mod covers;
mod groups;
mod marks;
mod names;
mod photos;
mod settling;
mod type_icons;

fn plain() -> Rc<Fake> {
    Rc::new(Fake::default())
}

/// How many tiles are side by side in a grid that is laid out as `tiling`.
fn cols_of(tiling: &Tiling) -> usize {
    tiling.items_in(0..1).len()
}

/// A frame that draws the grid in less room lays its tiles out for that room, not for the room its body was
/// drawn in last: it is never drawn once in the rows of the wider grid.
#[gpui_kit::test]
fn a_grid_given_less_room_at_once_is_laid_out_for_it_in_the_same_frame(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(40), plain());
    env.frame();
    // The layout of a frame whose box is this wide, with the body as it was drawn last.
    let across = |env: &mut Env, wide: f32| {
        let grid = env.grid.clone();
        env.visual.update(|window, cx| {
            grid.update(cx, |grid, cx| {
                let pane = grid.pane_view(cx).expect("a tab");
                cols_of(&grid.measure(&pane, px(wide), window, cx).tiling)
            })
        })
    };
    let drawn = cols_of(&env.tiling());
    let body = env.grid.read_with(&env.visual, |grid, _| grid.body.get().size.width);
    // The body under the header is as wide as the view, which is what the layout goes by.
    assert_eq!(body, px(1000.));
    assert_eq!(across(&mut env, 1000.), drawn);
    let narrow = across(&mut env, 500.);
    assert!(narrow > 0 && narrow < drawn, "{narrow} across, of {drawn}");
    // Drawn that wide, it is laid out the same.
    env.visual.simulate_resize(size(px(500.), px(700.)));
    env.frame();
    assert_eq!(cols_of(&env.tiling()), narrow);
}

#[gpui_kit::test]
fn without_names_the_tiles_are_lower_and_still_say_what_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let height = |env: &mut Env| {
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            f32::from(window.find(("file-grid-tile", 0usize)).bounds().size.height)
        })
    };
    let named = height(&mut env);
    assert!(!testing::has_id(&mut env.visual, ("file-grid-plate", 0usize)));
    env.visual.update(|_, cx| state::update(cx, |s| s.grid.names = false));
    assert!(height(&mut env) < named - 20., "the row gives up the names' room");
    // The folder's name is over its foot, and a screen reader is told every name as before.
    assert!(testing::has_id(&mut env.visual, ("file-grid-plate", 0usize)));
    assert_eq!(env.tile_names(), ["docs", "a.jpg", "b.txt", "تقرير الربع.pdf"]);
    let (tile, plate) = env.visual.update(|window, _| {
        let bounds = |id: &'static str| window.find((id, 0usize)).bounds();
        (bounds("file-grid-tile"), bounds("file-grid-plate"))
    });
    assert!(tile.contains(&plate.origin) && plate.bottom() <= tile.bottom());
    // Renaming opens its box in the tile.
    env.click(2);
    env.explorer.update(&mut env.visual, |e, cx| e.begin_rename(None, cx));
    env.frame();
    assert!(testing::has_id(&mut env.visual, "file-grid-rename"));
}

#[gpui_kit::test]
fn tiles_are_options_of_a_named_list_with_the_files_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    // Folders first, then the names in natural order; the Arabic name exactly as it is, without the isolates.
    assert_eq!(env.tile_names(), ["docs", "a.jpg", "b.txt", "تقرير الربع.pdf"]);
    env.visual.update(|window, _| {
        assert_eq!(
            window.find_by_label("Files").role(),
            Some(Role::ListBox),
            "the list has a name"
        );
        // Each option says how big it is and where it sits, for a screen reader.
        let docs = window.find_by_label("docs");
        assert_eq!(docs.role(), Some(Role::ListBoxOption));
        assert_eq!(docs.selected(), Some(false));
        assert_eq!(window.find_by_label("a.jpg").description(), Some("2.0 KB"));
    });
}

/// Issue #190.
#[gpui_kit::test]
fn tiles_and_photos_can_be_without_the_extensions(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.visual
        .update(|_, cx| state::update(cx, |s| s.naming.hides_extensions = true));
    for view in [ViewMode::Grid, ViewMode::Photos] {
        env.explorer.update(&mut env.visual, |e, cx| e.set_view(view, None, cx));
        env.visual.run_until_parked();
        assert_eq!(env.tile_names(), ["docs", "a", "b", "تقرير الربع"], "{view:?}");
    }
}

#[gpui_kit::test]
fn the_header_sorts_by_the_size_on_disk_where_settings_has_it_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.frame();
    let has = |env: &mut Env| {
        env.visual
            .update(|window, _| window.try_find_by_label("Size on disk").is_some())
    };
    assert!(!has(&mut env));
    env.visual
        .update(|_, cx| state::update(cx, |settings| settings.say_on_disk(true)));
    env.visual.run_until_parked();
    env.frame();
    assert!(has(&mut env));
    env.visual
        .update(|window, cx| window.click(("file-grid-sort", 8usize), cx));
    let sort = env
        .explorer
        .read_with(&env.visual, |e, _| e.pane_tab(0).map(|t| t.sort));
    let key = SortKey::OnDisk;
    assert_eq!(sort, Some(Sort { key, desc: true }));
}

#[gpui_kit::test]
fn the_header_names_the_sorts_and_a_click_sorts_by_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.frame();
    env.visual.update(|window, _| {
        for name in [
            "Name",
            "Date modified",
            "Date taken",
            "Type",
            "Label",
            "Tags",
            "Comment",
            "Size",
            "Dimensions",
            "Width",
            "Height",
        ] {
            assert_eq!(window.find_by_label(name).role(), Some(Role::Button), "{name}");
        }
        for of_videos in ["Duration", "Frame rate"] {
            assert!(window.try_find_by_label(of_videos).is_none(), "there is no video");
        }
        assert_eq!(window.find_by_label("Sort by").role(), Some(Role::Toolbar));
    });
    // Size sorts largest first; a second click flips it.
    env.visual
        .update(|window, cx| window.click(("file-grid-sort", 7usize), cx));
    let sort = |env: &Env| {
        env.explorer
            .read_with(&env.visual, |e, _| e.pane_tab(0).map(|t| t.sort))
    };
    assert_eq!(
        sort(&env),
        Some(Sort {
            key: SortKey::Size,
            desc: true
        })
    );
    assert_eq!(env.tile_names()[..2], ["docs", "تقرير الربع.pdf"]);
    env.visual
        .update(|window, cx| window.click(("file-grid-sort", 7usize), cx));
    assert_eq!(sort(&env).map(|s| s.desc), Some(false));
}

/// Issue #152: what the pictures and videos say is offered where there are some, and the sort in force always.
#[gpui_kit::test]
fn the_header_offers_how_large_pictures_are_where_there_are_some(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    disk.folder("C:\\text", vec![file("C:\\text", "a.txt", 1, 1)]);
    disk.folder("C:\\films", vec![file("C:\\films", "a.mkv", 1, 1)]);
    let mut env = env(cx, &disk, plain());
    let sorts = ["Dimensions", "Width", "Height", "Duration", "Frame rate"];
    let offered = |env: &mut Env, folder: &str| {
        env.go(folder);
        env.frame();
        env.visual
            .update(|window, _| sorts.map(|name| window.try_find_by_label(name).is_some()))
    };
    assert_eq!(offered(&mut env, "C:\\films"), [true; 5]);
    assert_eq!(offered(&mut env, "C:\\text"), [false; 5]);
    env.go("C:\\films");
    env.frame();
    // The largest first, as with every sort by a size.
    env.visual
        .update(|window, cx| window.click(("file-grid-sort", 9usize), cx));
    let sort = env
        .explorer
        .read_with(&env.visual, |e, _| e.pane_tab(0).map(|t| t.sort));
    assert_eq!(
        sort,
        Some(Sort {
            key: SortKey::Width,
            desc: true
        })
    );
    // Sorted so by the list's header, a folder of texts says it.
    env.go("C:\\text");
    let by_height = Sort {
        key: SortKey::Height,
        desc: true,
    };
    env.explorer.update(&mut env.visual, |e, cx| e.set_sort(by_height, cx));
    env.frame();
    let shown = env
        .visual
        .update(|window, _| sorts.map(|name| window.try_find_by_label(name).is_some()));
    assert_eq!(shown, [false, false, true, false, false]);
}

/// Issue #114: the row over the tiles gives its room to them.
#[gpui_kit::test]
fn without_the_column_heads_there_is_no_row_to_sort_by_over_the_tiles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let top = |env: &mut Env| {
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find(("file-grid-tile", 0usize)).bounds().top()
        })
    };
    let usual = top(&mut env);
    env.visual
        .update(|_, cx| state::update(cx, |s| s.hides.column_heads = true));
    env.frame();
    assert!(!testing::has_id(&mut env.visual, "file-grid-header"));
    assert!(top(&mut env) <= usual - px(24.), "{:?} of {usual:?}", top(&mut env));
    assert_eq!(env.tile_names(), ["docs", "a.jpg", "b.txt", "تقرير الربع.pdf"]);
}

/// A mark lies on the picture, under the word that says how the item differs from the other pane's.
#[gpui_kit::test]
fn a_plugins_mark_lies_on_its_items_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let plugins = env.visual.update(|_, cx| fake_with_marks(cx));
    env.visual.run_until_parked();
    plugins.marks_items(&[
        ("a.jpg", "new", Some("No commit has it yet")),
        ("docs", "3", Some("2 staged\n1 new")),
    ]);
    env.visual.run_until_parked();
    env.frame();
    assert_eq!(
        env.tile_names()[..2],
        ["docs, 2 staged, 1 new", "a.jpg, No commit has it yet"]
    );
    for is_rtl in [false, true] {
        testing::set_rtl(is_rtl);
        env.explorer.update(&mut env.visual, |_, cx| cx.notify());
        env.frame();
        let (picture, sign) = env.visual.update(|window, _| {
            let sign = window.find("file-grid-sign-1-0").bounds();
            (window.find(("file-grid-picture", 1_usize)).bounds(), sign)
        });
        assert!(sign.bottom() < picture.center().y, "at the top");
        assert_eq!(sign.center().x < picture.center().x, is_rtl, "at the end of the line");
    }
    testing::set_rtl(false);
}

/// The list can be sorted by a column that a plugin adds, and its folder keeps that sort in the tiles.
#[gpui_kit::test]
fn the_header_has_the_plugins_column_that_the_tiles_are_sorted_by(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let plugins = fake(&[(
        "git",
        r#"{"name": "Git", "main": "main.js", "columns": [{"label": "Commits", "call": "commits", "kind": "number"}]}"#,
    )]);
    env.visual.update(|_, cx| plugins.install(cx));
    env.visual.run_until_parked();
    env.frame();
    assert_eq!(testing::role_of(&mut env.visual, "Commits"), None);
    let commits = OfPlugin::new("git", "Commits").expect("neither is empty");
    let sort = |env: &mut Env, desc| {
        let key = SortKey::Plugin(commits);
        env.explorer
            .update(&mut env.visual, |e, cx| e.set_sort(Sort { key, desc }, cx));
        env.frame();
    };
    sort(&mut env, true);
    assert_eq!(testing::role_of(&mut env.visual, "Commits"), Some(Role::Button));
    env.visual
        .update(|window, cx| window.click(("file-grid-sort", 11usize), cx));
    let order = env
        .explorer
        .read_with(&env.visual, |e, _| e.pane_tab(0).map(|t| (t.sort.key, t.sort.desc)));
    assert_eq!(order, Some((SortKey::Plugin(commits), false)));
    // It can't be sorted by what isn't there any more.
    plugins.loses("git");
    env.visual.update(|_, cx| look_again(cx));
    env.visual.run_until_parked();
    sort(&mut env, true);
    assert_eq!(testing::role_of(&mut env.visual, "Commits"), None);
}

/// A folder's own sort (each folder keeps its view, as Settings has it by default) puts the tiles in its order as it
/// changes. A window draws a frame only when a view it shows asks for one, so a grid that didn't ask would keep the
/// old order on screen; `tile_names` draws one anyway, so the ask is checked by itself.
#[gpui_kit::test]
fn the_tiles_follow_a_folders_own_sort_as_it_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    assert_eq!(env.tile_names(), ["docs", "a.jpg", "b.txt", "تقرير الربع.pdf"]);
    let asked = Rc::new(Cell::new(false));
    let seen = asked.clone();
    let grid = env.grid.clone();
    let _watch = env.visual.update(|_, cx| cx.observe(&grid, move |_, _| seen.set(true)));
    let by_size = Sort {
        key: SortKey::Size,
        desc: true,
    };
    env.explorer.update(&mut env.visual, |e, cx| e.set_sort(by_size, cx));
    env.visual.run_until_parked();
    assert!(asked.get(), "the grid asks for a frame");
    assert_eq!(
        env.explorer
            .read_with(&env.visual, |e, _| e.pane_tab(0).map(|t| t.sort)),
        Some(by_size)
    );
    assert_ne!(
        env.visual.read(|cx| state::settings(cx).sort),
        by_size,
        "the sort is the folder's own, not the one every folder shares"
    );
    assert_eq!(env.tile_names(), ["docs", "تقرير الربع.pdf", "a.jpg", "b.txt"]);
}

#[gpui_kit::test]
fn the_header_offers_the_marks_sorts_in_a_folder_and_not_in_the_gallery_and_label_sorts_by_label(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let disk = disk(0);
    disk.folder(glint_model::paths::GALLERY, vec![]);
    let mut env = env(cx, &disk, plain());
    env.frame();
    let found = |env: &mut Env, name: &str| env.visual.update(|window, _| window.try_find_by_label(name).is_some());
    for name in ["Label", "Tags", "Comment"] {
        assert!(found(&mut env, name), "{name} in a folder");
    }
    env.visual
        .update(|window, cx| window.click(("file-grid-sort", 4usize), cx));
    let key = env
        .explorer
        .read_with(&env.visual, |e, _| e.pane_tab(0).map(|t| t.sort.key));
    assert_eq!(key, Some(SortKey::Label));
    env.go(glint_model::paths::GALLERY);
    env.frame();
    for name in ["Label", "Tags", "Comment"] {
        assert!(!found(&mut env, name), "{name} in the Gallery");
    }
}

/// A pane too narrow for every sort scrolls the bar sideways, and the sort in force is in view: after the pane
/// narrows under it (the first frame can be laid out wider than the window ends up) and when another is chosen. The
/// wheel goes along the bar. From right to left, what didn't fit was out of reach.
#[gpui_kit::test]
fn a_narrow_pane_keeps_the_sort_in_force_in_view_on_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let in_view = |env: &mut Env, name: &str| {
        env.frame();
        env.frame();
        env.visual.update(|window, _| {
            let bar = window.find_by_label("Sort by").bounds();
            let key = window.find_by_label(name).bounds();
            key.left() >= bar.left() && key.right() <= bar.right()
        })
    };
    let sort_by = |env: &mut Env, key: SortKey| {
        let explorer = env.explorer.clone();
        env.visual
            .update(|_, cx| explorer.update(cx, |e, cx| e.set_sort(Sort { key, desc: false }, cx)));
    };
    // Whether the first of the sorts is in view, and the last.
    let ends = |env: &mut Env| {
        env.frame();
        env.frame();
        env.visual.update(|window, _| {
            let bar = window.find("file-grid-header").bounds();
            let keys = (0..20_usize).filter_map(|n| window.try_find(("file-grid-sort", n)));
            let seen = Vec::from_iter(keys.map(|key| {
                let key = key.bounds();
                key.left() >= bar.left() && key.right() <= bar.right()
            }));
            (seen.first().copied(), seen.last().copied())
        })
    };
    for rtl in [false, true] {
        testing::mirror(&mut env.visual, rtl);
        env.visual.simulate_resize(size(px(1000.), px(700.)));
        sort_by(&mut env, SortKey::Comment);
        assert!(
            in_view(&mut env, "Name") && in_view(&mut env, "Size"),
            "every sort fits a wide pane"
        );

        env.visual.simulate_resize(size(px(330.), px(700.)));
        assert!(
            in_view(&mut env, "Comment"),
            "the sort in force, once the pane narrowed"
        );
        assert!(!in_view(&mut env, "Name"), "the bar scrolled to get there");

        sort_by(&mut env, SortKey::Name);
        assert!(in_view(&mut env, "Name"), "a sort chosen in the narrow pane");

        let bar = testing::bounds_of(&mut env.visual, "file-grid-header").center();
        env.visual.update(|_, cx| cx.set_reduce_motion(true));
        for (lines, seen) in [(-30., (Some(false), Some(true))), (30., (Some(true), Some(false)))] {
            env.wheel_at(bar, lines, Modifiers::default());
            assert_eq!(ends(&mut env), seen, "the wheel by {lines}, {rtl}");
        }
        env.visual.update(|_, cx| cx.set_reduce_motion(false));
    }
    testing::mirror(&mut env.visual, false);
}

/// Tab went to the sorts past the pane's edge, and nobody saw where the keyboard was.
#[gpui_kit::test]
fn a_sort_that_tab_comes_to_is_in_sight_in_a_narrow_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    for rtl in [false, true] {
        testing::mirror(&mut env.visual, rtl);
        env.visual.simulate_resize(size(px(330.), px(700.)));
        env.frame();
        let mut seen = 0;
        env.visual.update(Window::focus_next);
        for _ in 0..40 {
            testing::press(&mut env.visual, "tab");
            env.frame();
            env.frame();
            let keys = env.visual.update(|window, _| {
                let bar = window.find("file-grid-header").bounds();
                let keys = (0..12_usize).filter_map(|n| window.try_find(("file-grid-sort", n)));
                Vec::from_iter(
                    keys.filter(ElementSnapshot::has_keyboard)
                        .map(|key| (key.bounds(), bar)),
                )
            });
            for (key, bar) in keys {
                assert!(
                    key.left() >= bar.left() && key.right() <= bar.right(),
                    "{key:?} in {bar:?}, {rtl}"
                );
                seen += 1;
            }
        }
        assert!(seen >= 7, "Tab came to {seen} of them");
    }
    testing::mirror(&mut env.visual, false);
}

#[gpui_kit::test]
fn click_ctrl_click_and_shift_click_select_as_the_list_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.click(1);
    assert_eq!(env.selected(), ["a.jpg"]);
    assert_eq!(env.focus().as_deref(), Some("a.jpg"));
    env.visual.update(|window, cx| {
        window.click_with_modifiers(("file-grid-tile", 3usize), Modifiers::control(), cx);
    });
    assert_eq!(env.selected(), ["a.jpg", "تقرير الربع.pdf"]);
    // Ctrl-click on a selected one takes it out.
    env.visual.update(|window, cx| {
        window.click_with_modifiers(("file-grid-tile", 1usize), Modifiers::control(), cx);
    });
    assert_eq!(env.selected(), ["تقرير الربع.pdf"]);
    // Shift-click selects from the anchor (the last clicked) to the one clicked.
    env.click(0);
    env.visual.update(|window, cx| {
        window.click_with_modifiers(("file-grid-tile", 2usize), Modifiers::shift(), cx);
    });
    assert_eq!(env.selected(), ["docs", "a.jpg", "b.txt"]);
    // The selection is drawn: the option says so.
    env.frame();
    env.visual
        .update(|window, _| assert_eq!(window.find_by_label("a.jpg").selected(), Some(true)));
    // A click on the empty part clears it.
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let body = window.find("file-grid-body").bounds();
        let at = point(body.center().x, body.bottom() - px(8.));
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    assert_eq!(env.selected(), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_double_click_and_enter_open_a_folder_and_middle_click_opens_it_in_a_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.visual
        .update(|window, cx| window.double_click(("file-grid-tile", 0usize), cx));
    env.visual.run_until_parked();
    assert_eq!(env.path(), "C:\\x\\docs");
    assert_eq!(env.tile_names(), ["inner.txt"]);

    // Back in C:\x, Enter on the selected folder opens it too (the OpenItem action of the FileList context).
    env.go("C:\\x");
    env.click(0);
    env.press("enter");
    env.visual.run_until_parked();
    assert_eq!(env.path(), "C:\\x\\docs");

    // Middle-click: a folder in a new tab.
    env.go("C:\\x");
    let tabs_before = env.explorer.read_with(&env.visual, |e, _| e.panes()[0].tabs.len());
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let tile = window.find(("file-grid-tile", 0usize)).bounds();
        window.pointer_down(tile.center(), MouseButton::Middle, cx);
        window.pointer_up(tile.center(), MouseButton::Middle, cx);
    });
    env.visual.run_until_parked();
    let tabs_after = env.explorer.read_with(&env.visual, |e, _| e.panes()[0].tabs.len());
    assert_eq!(tabs_after, tabs_before + 1);
}

#[gpui_kit::test]
fn a_double_click_that_begins_on_a_dialogs_button_opens_no_tile_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // Folders enough to fill the grid.
    let disk = FakeDisk::new();
    let names: Vec<String> = (0..200).map(|n| format!("folder {n:03}")).collect();
    disk.folder("C:\\x", names.iter().map(|name| folder("C:\\x", name)).collect());
    for name in &names {
        disk.folder(&format!("C:\\x\\{name}"), Vec::new());
    }
    let mut env = env(cx, &disk, plain());
    env.visual.update(crate::dialogs::interrupt);
    testing::frames(&mut env.visual);
    // A point of the button with a tile under it.
    let at = env.visual.update(|window, cx| {
        window.render_frame(cx);
        let button = window.find("confirm-cancel").bounds();
        window
            .find_all_by_role(Role::ListBoxOption)
            .iter()
            .map(|tile| tile.bounds().intersect(&button))
            .find(|both| both.size.width > px(4.) && both.size.height > px(4.))
            .expect("a tile under the button")
            .center()
    });
    // The first click closes the question, and the second lands on the tile.
    testing::press_at(&mut env.visual, at, 1);
    testing::frames(&mut env.visual);
    assert!(!env.visual.update(WindowExt::has_active_dialog));
    assert_eq!(env.selected(), Vec::<String>::new());
    testing::press_at(&mut env.visual, at, 2);
    testing::frames(&mut env.visual);
    assert_eq!(env.path(), "C:\\x", "the tile had one click");
    assert_eq!(env.selected().len(), 1, "which selects it");
    // Both clicks on the tile open it.
    testing::press_at(&mut env.visual, at, 1);
    testing::press_at(&mut env.visual, at, 2);
    testing::frames(&mut env.visual);
    assert_ne!(env.path(), "C:\\x");
}

#[gpui_kit::test]
fn space_goes_on_with_a_name_and_ctrl_with_a_double_click_opens_a_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    disk.folder(
        "C:\\x",
        ["my photos", "my recipes"].map(|name| folder("C:\\x", name)).to_vec(),
    );
    let mut env = env(cx, &disk, plain());
    env.click(0);
    let looks = Rc::new(Cell::new(0));
    let sink = looks.clone();
    env.visual.update(|_, cx| {
        cx.on_action(move |_: &QuickLook, _| sink.set(sink.get() + 1));
    });
    env.press("space");
    for key in ["m", "y", "space", "r"] {
        env.press(key);
    }
    assert_eq!((env.selected(), looks.get()), (vec!["my recipes".to_string()], 1));
    // With other keys for Quick Look a space is only that, and they are never one.
    env.visual
        .update(|_, cx| testing::choose_keys(cx, r#"{"QuickLook":["Ctrl+Y"],"Redo":[]}"#));
    env.visual.executor().advance_clock(Duration::from_secs(1));
    for key in ["m", "y", "ctrl-y", "space", "p"] {
        env.press(key);
    }
    assert_eq!((env.selected(), looks.get()), (vec!["my photos".to_string()], 2));
    let tile = testing::by_id(&mut env.visual, ("file-grid-tile", 0usize))
        .bounds()
        .center();
    for click_count in [1, 2] {
        testing::press_with_at(&mut env.visual, tile, click_count, Modifiers::control());
        testing::frames(&mut env.visual);
    }
    let tabs = env.explorer.read_with(&env.visual, |e, _| e.panes()[0].tabs.len());
    assert_eq!((env.path().as_str(), tabs), ("C:\\x", 2));
}

/// Bug: as in the list, a screen reader was told of the window alone.
#[gpui_kit::test]
fn a_screen_reader_hears_the_tile_that_the_arrows_are_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.click(1);
    env.press("right");
    let tile = testing::heard(&mut env.visual);
    assert!(tile.starts_with("b.txt"), "{tile}");
    assert!(tile.ends_with("ListBoxOption, selected, 3 of 4"), "{tile}");
}

#[gpui_kit::test]
fn arrows_move_by_tile_and_by_row_and_home_end_go_to_the_ends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // 4 + 20 = 24 items in a few rows of however many columns the 1000 px window holds.
    let mut env = env(cx, &disk(20), plain());
    let cols = cols_of(&env.tiling());
    assert!((2..=20).contains(&cols), "{cols} columns");
    let names: Vec<String> = env.tile_names();
    env.click(1);
    env.press("right");
    assert_eq!(env.focus().as_deref(), Some("b.txt"));
    env.press("left");
    assert_eq!(env.focus().as_deref(), Some("a.jpg"));
    // Down is a whole row of tiles: tile 1 to tile 1 + columns.
    env.press("down");
    assert_eq!(env.focus().as_deref(), Some(names[1 + cols].as_str()));
    env.press("up");
    assert_eq!(env.focus().as_deref(), Some("a.jpg"));
    env.press("end");
    // The Arabic name sorts after the Latin ones.
    assert_eq!(env.focus().as_deref(), Some("تقرير الربع.pdf"));
    env.press("home");
    assert_eq!(env.focus().as_deref(), Some("docs"));
    // Shift extends from the anchor.
    env.press("shift-right");
    env.press("shift-right");
    assert_eq!(env.selected(), ["docs", "a.jpg", "b.txt"]);
    // Ctrl+A selects all (the SelectAll action).
    env.press("ctrl-a");
    assert_eq!(env.selected().len(), 24);
}

/// The scroll bar has a side of the grid to itself: the right one, or the left one in Arabic.
#[gpui_kit::test]
fn the_tiles_are_mirrored_with_the_room_of_the_scroll_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(200), plain());
    env.visual
        .update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    env.frame();
    let last = cols_of(&env.tiling()) - 1;
    // How far a row is from the edge where it begins, and from the one where it ends.
    let around = [false, true].map(|is_rtl| {
        testing::mirror(&mut env.visual, is_rtl);
        env.frame();
        let body = testing::bounds_of(&mut env.visual, "file-grid-body");
        let [first, last] = [0, last].map(|tile| testing::by_id(&mut env.visual, ("file-grid-tile", tile)).bounds());
        if is_rtl {
            (body.right() - first.right(), last.left() - body.left())
        } else {
            (first.left() - body.left(), body.right() - last.right())
        }
    });
    assert_eq!(around[0], around[1]);
    assert!(around[0].1 >= px(16.), "{around:?}");
    let body = testing::bounds_of(&mut env.visual, "file-grid-body");
    testing::press_at(&mut env.visual, testing::on_scrollbar(body, body.size.height / 2.), 1);
    testing::set_rtl(false);
    let scrolled = env.grid.read_with(&env.visual, |grid, _| grid.scroll_top());
    assert!(scrolled > 100. && env.selected().is_empty(), "{scrolled}");
}

#[gpui_kit::test]
fn while_the_thumb_is_held_a_label_says_what_the_tiles_have_come_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    env.visual
        .update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    let body = testing::bounds_of(&mut env.visual, "file-grid-body");
    let on_bar = |down: f32| point(body.right() - px(5.), body.top() + px(down));
    env.visual
        .update(|window, cx| window.pointer_down(on_bar(20.), MouseButton::Left, cx));
    env.frame();
    env.visual
        .update(|window, cx| window.pointer_move(on_bar(200.), Some(MouseButton::Left), cx));
    env.frame();
    // The first tile of the row at the top.
    let tiling = env.tiling();
    let first = env.grid.read_with(&env.visual, |grid, cx| {
        let rows = grid.explorer.read(cx).pane_tab(0).map(|tab| tab.rows.clone())?;
        rows.get(tiling.first_at(grid.scroll_top())).cloned()
    });
    let first = first.expect("a tile").name;
    let number = first.trim_end_matches(".dat");
    assert_ne!(number, "f000");
    assert!(testing::has(&mut env.visual, number), "{number}");
    env.visual
        .update(|window, cx| window.pointer_up(on_bar(200.), MouseButton::Left, cx));
    env.frame();
    assert!(!testing::has_id(&mut env.visual, "whereabouts"));
}

#[gpui_kit::test]
fn typing_jumps_to_a_name_and_escape_clears_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.click(0);
    env.press("b");
    assert_eq!(env.selected(), ["b.txt"]);
    // Within a second, more letters make a word ("bx" matches nothing: the selection stays, and the key goes on).
    assert!(glint_kit::testing::passes_on(&mut env.visual, "x"));
    assert_eq!(env.selected(), ["b.txt"]);
    // Ctrl+Space toggles the focused one out.
    env.press("ctrl-space");
    assert_eq!(env.selected(), Vec::<String>::new());
    env.click(2);
    env.press("escape");
    assert!(env.selected().is_empty(), "Escape clears the selection");
}

#[gpui_kit::test]
fn typing_jumps_to_an_arabic_name_with_the_english_keyboard_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.click(0);
    env.press("j");
    assert_eq!(env.selected(), ["تقرير الربع.pdf"]);
}

#[gpui_kit::test]
fn zoom_actions_and_ctrl_wheel_change_the_tile_size(cx: &mut TestAppContext) {
    use glint_model::grid::TileSize;
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    assert_eq!(env.tile_size(), TileSize::Medium);
    env.click(0);
    env.act(&GridLarger);
    assert_eq!(env.tile_size(), TileSize::MediumPlus);
    env.act(&GridSmaller);
    env.act(&GridSmaller);
    assert_eq!(env.tile_size(), TileSize::SmallPlus);
    env.act(&GridReset);
    assert_eq!(env.tile_size(), TileSize::Medium);

    // Ctrl+wheel: one notch up is a step bigger; a notch down is a step smaller; without Ctrl it scrolls instead.
    env.wheel(3., Modifiers::control());
    assert_eq!(env.tile_size(), TileSize::MediumPlus);
    env.wheel(-3., Modifiers::control());
    assert_eq!(env.tile_size(), TileSize::Medium);
    env.wheel(3., Modifiers::default());
    assert_eq!(env.tile_size(), TileSize::Medium);
    // The tiles really are bigger.
    let width = |env: &mut Env| {
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            f32::from(window.find(("file-grid-tile", 0usize)).bounds().size.width)
        })
    };
    let medium = width(&mut env);
    env.act(&GridLarger);
    assert!(width(&mut env) > medium);
}

/// Two panes side by side, the right one active: the wheel over the left one zooms the left one (issue 26).
#[gpui_kit::test]
fn ctrl_wheel_zooms_the_pane_under_the_pointer_and_not_the_other(cx: &mut TestAppContext) {
    use glint_model::grid::TileSize;
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.explorer.update(&mut env.visual, Explorer::toggle_dual);
    let sizes = |env: &Env| {
        env.explorer.read_with(&env.visual, |e, cx| {
            [0, 1].map(|pane| e.tile_size(Some(e.pane_tab_id(pane)), cx))
        })
    };
    assert_eq!(sizes(&env), [TileSize::Medium, TileSize::Medium]);
    env.wheel(3., Modifiers::control());
    assert_eq!(sizes(&env), [TileSize::MediumPlus, TileSize::Medium]);
    env.pinch(0.5);
    assert_eq!(sizes(&env), [TileSize::Large, TileSize::Medium]);
}

#[gpui_kit::test]
fn a_dialog_in_front_of_the_grid_takes_the_ctrl_wheel_and_the_pinch(cx: &mut TestAppContext) {
    use glint_model::grid::TileSize;
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    // Quick Look is such a dialog: over its picture they zoom the picture, and the tiles behind stay as they are.
    env.visual
        .update(|window, cx| window.open_dialog(cx, |dialog, _, _| dialog));
    env.frame();
    env.wheel(3., Modifiers::control());
    env.pinch(0.5);
    assert_eq!(env.tile_size(), TileSize::Medium);
    // Once it is closed, they zoom the tiles again.
    env.visual.update(WindowExt::close_dialog);
    env.frame();
    env.pinch(0.5);
    assert_eq!(env.tile_size(), TileSize::MediumPlus);
}

#[gpui_kit::test]
fn only_the_visible_rows_are_drawn_and_scrolling_brings_the_rest(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    let shown = env.tile_names();
    assert!(!shown.is_empty() && shown.len() < 604, "{} tiles drawn", shown.len());
    assert_eq!(shown[0], "docs");
    // Keyboard focus first (the wheel doesn't move it), then scroll with the wheel.
    env.click(1);
    env.wheel(-30., Modifiers::default());
    let scrolled = env.tile_names();
    assert_ne!(scrolled[0], "docs", "the first row scrolled away");
    // Keyboard End scrolls to the focused last tile.
    env.press("end");
    let end = env.tile_names();
    assert!(end.iter().any(|name| name == "f599.dat"), "{end:?}");
}

/// Another program asks for an item in the folder shown, which the keyboard is on already.
#[gpui_kit::test]
fn an_item_asked_for_comes_into_view_wherever_the_grid_was_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    let sees = |env: &mut Env| env.tile_names().iter().any(|name| name == "f599.dat");
    let ask = |env: &mut Env| {
        let item = LaunchTarget {
            path: Location::parse("C:\\x"),
            select: Some("C:\\x\\f599.dat".into()),
        };
        env.explorer.update(&mut env.visual, |e, cx| {
            e.open_requested(&[item], cx);
        });
        env.settle(sees);
    };
    ask(&mut env);
    env.wheel(100_000., Modifiers::default());
    assert!(!sees(&mut env));
    ask(&mut env);
}

/// A big folder's rows are put in order a moment after it is read, so a file made in it is selected before it has one.
/// The grid goes to it once it does, and only then: scrolled away from it, it stays there as the folder changes.
#[gpui_kit::test]
fn a_new_file_in_a_big_folder_is_gone_to_once_it_has_a_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let holds = |files: u32| {
        let files = (0..files).map(|i| file("C:\\x", &format!("f{i:05}.dat"), 1, i64::from(i)));
        disk.folder("C:\\x", files.collect());
    };
    let reread = |env: &mut Env, select: Option<Vec<PathBuf>>| {
        let options = NavOptions {
            select,
            quiet: true,
            ..NavOptions::default()
        };
        env.explorer.update(&mut env.visual, |e, cx| {
            e.navigate(Location::from_path("C:\\x"), options, cx);
        });
    };
    let oldest_first = Sort {
        key: SortKey::Modified,
        desc: false,
    };
    holds(6_000);
    let mut env = env(cx, &disk, plain());
    env.explorer
        .update(&mut env.visual, |e, cx| e.set_sort(oldest_first, cx));
    env.settle(|env| env.tile_names()[0] == "f00000.dat");

    holds(6_001);
    reread(&mut env, Some(vec![PathBuf::from("C:\\x\\f06000.dat")]));
    env.settle(|env| env.tile_names().iter().any(|name| name == "f06000.dat"));

    env.wheel(100_000., Modifiers::default());
    assert_eq!(env.tile_names()[0], "f00000.dat");
    holds(6_002);
    reread(&mut env, None);
    env.settle(|env| {
        env.explorer.read_with(&env.visual, |e, _| {
            e.pane_tab(0).is_some_and(|tab| tab.rows.len() == 6_002)
        })
    });
    assert_eq!(env.tile_names()[0], "f00000.dat");
}

#[gpui_kit::test]
fn thumbnails_are_asked_for_the_visible_rows_once_not_again_every_frame(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = plain();
    let mut env = env(cx, &disk(600), fake.clone());
    env.settle(|env| env.service.read_with(&env.visual, |t, _| t.pending_count() == 0));
    let at_top = fake.asked.borrow().len();
    // Visible rows and a couple more each side, not the 600 files.
    assert!(at_top > 0 && at_top < 150, "{at_top} thumbnails asked for at the top");
    for _ in 0..10 {
        env.frame();
    }
    env.visual.run_until_parked();
    assert_eq!(fake.asked.borrow().len(), at_top, "drawing again asks for nothing more");
    // Scrolled to the end, the rows there are asked for, and the ones left are cancelled.
    env.click(1);
    env.press("end");
    env.settle(|env| env.service.read_with(&env.visual, |t, _| t.pending_count() == 0));
    let at_end = fake.asked.borrow().len();
    assert!(at_end > at_top && at_end < 300, "{at_end} asked for in all");
    for _ in 0..10 {
        env.frame();
    }
    assert_eq!(fake.asked.borrow().len(), at_end);
}

#[gpui_kit::test]
fn thumbnails_are_asked_for_files_only_at_the_tile_size_and_drawn_when_they_arrive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = plain();
    fake.answers.borrow_mut().insert(
        "C:\\x\\a.jpg".into(),
        answer(64, 48, [7, 7, 7, 255], true, Origin::Cache),
    );
    let mut env = env(cx, &disk(0), fake.clone());
    // The test window has its own scale (device pixels to one): sizes are asked for in device pixels.
    let scale = env.visual.update(|window, _| window.scale_factor());
    let step = |square: f32| glint_model::grid::thumb_step(square, scale);
    env.settle(|env| env.service.read_with(&env.visual, |t, _| t.held_count() >= 1));
    let asked: Vec<_> = fake
        .asked
        .borrow()
        .iter()
        .map(|a| (a.path.clone(), a.size, a.lane.clone()))
        .collect();
    // At the size of the square it is drawn in; the folder isn't asked for; the tab is the lane.
    let medium = env.thumb();
    assert!(
        asked.contains(&("C:\\x\\a.jpg".to_string(), step(medium), "tab1".to_string())),
        "{asked:?}"
    );
    assert!(asked.iter().all(|(path, _, _)| !path.ends_with("docs")), "{asked:?}");
    // The picture is the file's look now; the folder keeps its icon.
    let (a, docs) = (file("C:\\x", "a.jpg", 2_000, 1), folder("C:\\x", "docs"));
    env.service.read_with(&env.visual, |t, _| {
        assert!(matches!(t.look(&a, medium, scale), thumbnail::Look::Picture(_)));
        assert!(matches!(t.look(&docs, medium, scale), thumbnail::Look::Icon));
    });

    // Zoomed to Large, the new size is asked for, and the picture that is there stands in meanwhile.
    env.click(0);
    env.act(&GridLarger);
    env.frame();
    let large = env.thumb();
    assert!(large > medium);
    assert!(
        fake.asked
            .borrow()
            .iter()
            .any(|a| a.path.ends_with("a.jpg") && a.size == step(large))
    );
    env.service.read_with(&env.visual, |t, _| {
        assert!(matches!(t.look(&a, large, scale), thumbnail::Look::StandIn(_)));
    });

    // Another folder: everything the tab waited for is cancelled.
    let cancels = fake.cancelled.borrow().len();
    env.go("C:\\x\\docs");
    env.frame();
    assert!(
        fake.cancelled.borrow()[cancels..]
            .iter()
            .any(|(lane, paths, _)| lane == "tab1" && paths.is_none()),
        "{:?}",
        fake.cancelled.borrow()
    );
}

/// The tiles fill their row, so they are another size at each step of a pane being resized, and a thumbnail is made for
/// one size.
#[gpui_kit::test]
fn a_pane_being_resized_asks_for_thumbnails_once_it_rests(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = plain();
    fake.answers.borrow_mut().insert(
        "C:\\x\\a.jpg".into(),
        answer(300, 200, [7, 7, 7, 255], true, Origin::Cache),
    );
    let mut env = env(cx, &disk(0), fake.clone());
    let scale = env.visual.update(|window, _| window.scale_factor());
    let photo = file("C:\\x", "a.jpg", 2_000, 1);
    let asked = || std::mem::take(&mut *fake.asked.borrow_mut());
    let step = |square: f32| glint_model::grid::thumb_step(square, scale);
    env.widen(1000.);
    env.settle(|env| env.service.read_with(&env.visual, |t, _| t.pending_count() == 0));
    let at_first = env.thumb();
    assert!(asked().iter().all(|ask| ask.size == step(at_first)));

    let mut sizes = vec![at_first];
    for width in [980., 960., 940., 920.] {
        env.widen(width);
        sizes.push(env.thumb());
        // The picture that is there is drawn at the size the tiles have now.
        env.service.read_with(&env.visual, |t, _| {
            let (thumbnail::Look::Picture(drawn) | thumbnail::Look::StandIn(drawn)) =
                t.look(&photo, env.thumb(), scale)
            else {
                panic!("no picture at {width}");
            };
            assert!((drawn.width - env.thumb()).abs() < 1., "{} at {width}", drawn.width);
        });
    }
    sizes.dedup();
    assert!(sizes.len() > 2, "{sizes:?}");
    assert_eq!(asked().len(), 0);

    env.visual.executor().advance_clock(Duration::from_secs(1));
    env.visual.run_until_parked();
    env.frame();
    let last = env.thumb();
    let sizes: Vec<u32> = asked().iter().map(|ask| ask.size).collect();
    assert!(
        !sizes.is_empty() && sizes.iter().all(|size| *size == step(last)),
        "{sizes:?} at {last}"
    );
}

/// A thumbnail source whose answers wait for the test: each ask gets a gate, and sending an answer on it
/// releases that ask.
#[derive(Default)]
struct Waiting {
    asks: RefCell<Vec<Ask>>,
    gates: RefCell<Vec<async_channel::Sender<Thumbnail>>>,
}

impl ThumbSource for Rc<Waiting> {
    fn thumbnail(&self, ask: Ask) -> Fut<Result<Thumbnail, CallError>> {
        let (send, wait) = async_channel::bounded(1);
        self.asks.borrow_mut().push(ask);
        self.gates.borrow_mut().push(send);
        Box::pin(async move { wait.recv().await.map_err(|_| CallError::Cancelled) })
    }

    fn cancel(&self, _lane: &str, _paths: Option<Vec<String>>, _up_to: u32) {}
}

/// A late answer for a request that was dropped and asked again for the same file must not stand in for the
/// new one: it neither ends it nor becomes its picture.
#[gpui_kit::test]
fn a_late_answer_for_an_old_request_leaves_the_new_one_waiting(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let waiting = Rc::new(Waiting::default());
    cx.update(testing::init);
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| testing::Host));
    let source: Rc<dyn ThumbSource> = Rc::new(waiting.clone());
    let service = cx.update(|cx| thumbnail::init_with(cx, source));
    let viewer = service.entity_id();
    let want = || thumbnail::Want {
        path: "C:\\x\\a.jpg".into(),
        modified: 1,
        bytes: 2,
        cached_only: false,
        step: 96,
        square: 96.0,
        vector: false,
        is_here: true,
    };
    // Asked, dropped (the tile scrolled away), and asked again.
    service.update(&mut visual, |t, cx| t.show(viewer, "tab1", vec![want()], cx));
    service.update(&mut visual, |t, cx| t.show(viewer, "tab1", vec![], cx));
    service.update(&mut visual, |t, cx| t.show(viewer, "tab1", vec![want()], cx));
    assert_eq!(waiting.asks.borrow().len(), 2);
    // The first ask answers late: the second is still out, and no picture is held.
    waiting.gates.borrow()[0]
        .send_blocking(answer(8, 8, [1, 2, 3, 255], true, Origin::Cache))
        .expect("the first ask waits");
    visual.run_until_parked();
    assert_eq!(
        service.read_with(&visual, |t, _| t.pending_count()),
        1,
        "the new request is still out"
    );
    assert_eq!(
        service.read_with(&visual, |t, _| t.held_count()),
        0,
        "the late picture is dropped"
    );
    // The second answers: its picture is the one held and drawn.
    waiting.gates.borrow()[1]
        .send_blocking(answer(16, 16, [4, 5, 6, 255], true, Origin::Cache))
        .expect("the second ask waits");
    visual.run_until_parked();
    let entry = file("C:\\x", "a.jpg", 2, 1);
    match service.read_with(&visual, |t, _| t.look(&entry, 96.0, 1.0)) {
        thumbnail::Look::Picture(drawn) => assert_eq!((drawn.width, drawn.height), (16.0, 16.0)),
        _ => panic!("the second request's picture should be drawn"),
    }
}

#[gpui_kit::test]
fn empty_folders_say_so_and_a_filter_that_matches_nothing_says_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.go("C:\\empty");
    env.visual.update(|window, _| {
        assert_eq!(window.find_by_label("This folder is empty").role(), Some(Role::Status));
    });
    env.go("C:\\x");
    env.explorer
        .update(&mut env.visual, |e, cx| e.set_filter("zzz", None, cx));
    env.frame();
    env.visual.update(|window, _| {
        assert!(
            window
                .try_find_by_label("Nothing in this folder matches “zzz”.")
                .is_some()
        );
    });
}

/// As the list has it: a bar along the top of the tiles while the next folder is read over the one on screen,
/// and the state alone when no folder is listed yet.
#[gpui_kit::test]
fn a_folder_being_read_shows_a_bar_over_the_one_on_screen_and_a_state_when_there_is_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let gate = disk.hold("C:\\x\\docs");
    let mut env = env(cx, &disk, plain());
    assert_eq!(testing::role_of(&mut env.visual, "Loading…"), None);
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::from_path("C:\\x\\docs"), NavOptions::default(), cx);
    });
    env.frame();
    assert_eq!(
        testing::role_of(&mut env.visual, "Loading…"),
        Some(Role::ProgressIndicator)
    );
    assert_eq!(env.tile_names().len(), 4, "the folder being left is still there");
    gate.send_blocking(()).ok();
    env.settle(|env| {
        env.path() == "C:\\x\\docs"
            && !env
                .explorer
                .read_with(&env.visual, |e, _| e.pane_tab(0).is_some_and(|t| t.loading))
    });
    assert_eq!(testing::role_of(&mut env.visual, "Loading…"), None);
    assert_eq!(env.tile_names(), ["inner.txt"]);

    // The very first folder, still being read: a state, and no bar.
    let slow = FakeDisk::new();
    slow.folder("C:\\slow", vec![file("C:\\slow", "a.txt", 1, 0)]);
    let gate = slow.hold("C:\\slow");
    cx.update(|cx| explorer::init_with(cx, slow.source()));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    explorer.update(cx, |e, cx| {
        e.navigate(Location::from_path("C:\\slow"), NavOptions::default(), cx);
    });
    let (mut visual, _) = testing::open_window(cx, |window, cx| cx.new(|cx| FileGrid::new(0, window, cx)));
    visual.run_until_parked();
    let role = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label("Loading…").and_then(|e| e.role())
    });
    assert_eq!(role, Some(Role::Status));
    gate.send_blocking(()).ok();
    visual.run_until_parked();
}

#[gpui_kit::test]
fn right_click_and_the_menu_key_ask_for_the_menu_and_a_drag_starts_after_six_pixels(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    env.visual.update(|_, cx| {
        cx.subscribe(&env.grid, move |_, event: &FileGridEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    // Right-click on an unselected tile selects it, and asks for its menu.
    env.visual
        .update(|window, cx| window.right_click(("file-grid-tile", 2usize), cx));
    assert_eq!(env.selected(), ["b.txt"]);
    assert!(matches!(
        events.borrow().first(),
        Some(FileGridEvent::ContextMenu { path, .. }) if path.ends_with("b.txt")
    ));
    // The menu key asks for the focused tile's.
    env.press("shift-f10");
    assert_eq!(events.borrow().len(), 2);
    // A press on a tile that moves 6 px with the button down is a drag of the selection.
    env.click(1);
    events.borrow_mut().clear();
    let tile = testing::by_id(&mut env.visual, ("file-grid-tile", 1usize)).bounds();
    assert!(testing::drags_out(&mut env.visual, tile.center()));
    assert!(!testing::drags_out(
        &mut env.visual,
        tile.center() + point(px(0.), px(400.))
    ));
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let from = window.find(("file-grid-tile", 1usize)).bounds().center();
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(from + point(px(2.), px(0.)), Some(MouseButton::Left), cx);
        assert!(events.borrow().is_empty(), "not yet");
        window.pointer_move(from + point(px(12.), px(0.)), Some(MouseButton::Left), cx);
        window.pointer_up(from + point(px(12.), px(0.)), MouseButton::Left, cx);
    });
    let dragged = events.borrow().clone();
    assert!(
        matches!(&dragged[..], [FileGridEvent::DragStart { paths, from_archive: false }] if paths.len() == 1 && paths[0].ends_with("a.jpg")),
        "{dragged:?}"
    );
}

#[gpui_kit::test]
fn pressing_an_item_of_a_multi_selection_keeps_it_until_release(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.click(1);
    env.visual.update(|window, cx| {
        window.click_with_modifiers(("file-grid-tile", 2usize), Modifiers::control(), cx);
    });
    assert_eq!(env.selected(), ["a.jpg", "b.txt"]);
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let at = window.find(("file-grid-tile", 1usize)).bounds().center();
        window.pointer_down(at, MouseButton::Left, cx);
    });
    assert_eq!(
        env.selected(),
        ["a.jpg", "b.txt"],
        "kept while pressed, so all of it can be dragged"
    );
    env.visual.update(|window, cx| {
        let at = window.find(("file-grid-tile", 1usize)).bounds().center();
        window.pointer_up(at, MouseButton::Left, cx);
    });
    assert_eq!(env.selected(), ["a.jpg"], "released without dragging: just that one");
}

#[gpui_kit::test]
fn the_arabic_interface_mirrors_the_tiles_and_the_arrow_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.frame();
    let x = |env: &mut Env, tile: usize| {
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            f32::from(window.find(("file-grid-tile", tile)).bounds().origin.x)
        })
    };
    let (first, second) = (x(&mut env, 0), x(&mut env, 1));
    assert!(first < second, "English: tiles run left to right");
    testing::set_rtl(true);
    env.explorer.update(&mut env.visual, |_, cx| cx.notify());
    let (first_rtl, second_rtl) = (x(&mut env, 0), x(&mut env, 1));
    assert!(first_rtl > second_rtl, "Arabic: the first tile is at the right");
    // The Arabic name is there under its own name.
    env.visual.update(|window, _| {
        assert_eq!(
            window.find_by_label("تقرير الربع.pdf").role(),
            Some(Role::ListBoxOption)
        );
    });
    // Left is the next tile in Arabic.
    env.click(1);
    env.press("left");
    assert_eq!(env.focus().as_deref(), Some("b.txt"));
    env.press("right");
    assert_eq!(env.focus().as_deref(), Some("a.jpg"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn ctrl_arrows_move_the_cursor_only_and_a_press_on_a_multi_selection_moves_it_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.click(1);
    env.press("ctrl-right");
    assert_eq!(env.selected(), ["a.jpg"], "the selection stays");
    assert_eq!(env.focus().as_deref(), Some("b.txt"), "the cursor moved");
    // Ctrl+Space then takes the item under the cursor in.
    env.press("ctrl-space");
    let mut chosen = env.selected();
    chosen.sort();
    assert_eq!(chosen, ["a.jpg", "b.txt"]);
    env.press("ctrl-left");
    env.press("ctrl-left");
    assert_eq!(env.focus().as_deref(), Some("docs"));
    assert_eq!(env.selected().len(), 2, "still the same two");

    // A press on one of two selected items keeps both but moves the focus (and the anchor) to it, before release.
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let at = window.find(("file-grid-tile", 2usize)).bounds().center();
        window.pointer_down(at, MouseButton::Left, cx);
    });
    assert_eq!(env.selected().len(), 2);
    assert_eq!(env.focus().as_deref(), Some("b.txt"));
    let anchor = env.explorer.read_with(&env.visual, |e, _| {
        e.pane_tab(0).and_then(|t| t.selection.anchor().map(Path::to_path_buf))
    });
    assert!(anchor.is_some_and(|a| a.ends_with("b.txt")));
    env.visual.update(|window, cx| {
        let at = window.find(("file-grid-tile", 2usize)).bounds().center();
        window.pointer_up(at, MouseButton::Left, cx);
    });
    assert_eq!(env.selected(), ["b.txt"]);
}

/// The window position of a tile's center, and of a spot in the empty part below the tiles.
fn spots(env: &mut Env, tile: usize) -> (Point<Pixels>, Point<Pixels>) {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let body = window.find("file-grid-body").bounds();
        let center = window.find(("file-grid-tile", tile)).bounds().center();
        (center, point(center.x, body.bottom() - px(8.)))
    })
}

fn marquee_shown(env: &Env) -> bool {
    env.visual
        .read(|cx| env.grid.read(cx).marquee.as_ref().is_some_and(|marquee| marquee.shown))
}

#[gpui_kit::test]
fn a_double_click_on_the_empty_part_goes_up_once_settings_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    disk.folder("C:\\", vec![folder("C:\\", "x")]);
    let mut env = env(cx, &disk, plain());
    let (_, below) = spots(&mut env, 1);
    let double_click = |env: &mut Env| {
        testing::press_at(&mut env.visual, below, 1);
        testing::press_at(&mut env.visual, below, 2);
        env.visual.run_until_parked();
    };
    double_click(&mut env);
    assert_eq!(env.path(), "C:\\x", "nothing until Settings say so");
    env.visual
        .update(|_, cx| state::update(cx, |s| s.list.double_click_up = true));
    double_click(&mut env);
    assert_eq!(env.path(), "C:\\");
}

#[gpui_kit::test]
fn a_marquee_selects_the_tiles_it_covers_and_ctrl_or_shift_adds_to_what_was_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    // Four tiles in a row, and the empty part below them. Dragging from below the second to the third.
    let (second, below_second) = spots(&mut env, 1);
    let (third, _) = spots(&mut env, 2);
    let (fourth, _) = spots(&mut env, 3);
    env.click(0);
    env.visual.update(|window, cx| {
        window.pointer_down(below_second, MouseButton::Left, cx);
    });
    assert!(
        env.selected().is_empty(),
        "a press on the empty part clears the selection"
    );
    // A tiny movement is no marquee.
    env.visual.update(|window, cx| {
        window.pointer_move(below_second + point(px(1.), px(-2.)), Some(MouseButton::Left), cx);
    });
    assert!(!marquee_shown(&env));
    assert!(
        env.visual
            .update(|window, _| window.try_find("file-grid-marquee").is_none())
    );
    env.visual.update(|window, cx| {
        window.pointer_move(third, Some(MouseButton::Left), cx);
    });
    assert!(marquee_shown(&env));
    let mut chosen = env.selected();
    chosen.sort();
    assert_eq!(chosen, ["a.jpg", "b.txt"], "the tiles under the rectangle");
    assert_eq!(
        env.focus().as_deref(),
        Some("b.txt"),
        "the last one covered has the cursor"
    );
    assert!(
        env.visual
            .update(|window, _| window.try_find("file-grid-marquee").is_some()),
        "it is drawn"
    );
    // Back to just the second tile.
    env.visual.update(|window, cx| {
        window.pointer_move(second, Some(MouseButton::Left), cx);
    });
    assert_eq!(env.selected(), ["a.jpg"]);
    env.visual.update(|window, cx| {
        window.pointer_up(second, MouseButton::Left, cx);
    });
    assert!(!marquee_shown(&env));
    assert!(
        env.visual
            .update(|window, _| window.try_find("file-grid-marquee").is_none()),
        "gone on release"
    );
    assert_eq!(env.selected(), ["a.jpg"], "the selection stays");

    // With Ctrl or Shift, what was selected stays and the marquee adds to it.
    for held in [Modifiers::control(), Modifiers::shift()] {
        env.click(0);
        env.visual.update(|window, cx| {
            window.change_modifiers(held, cx);
            window.pointer_down(point(fourth.x, below_second.y), MouseButton::Left, cx);
            window.pointer_move(fourth + point(px(0.), px(-2.)), Some(MouseButton::Left), cx);
            window.pointer_move(fourth + point(px(3.), px(-6.)), Some(MouseButton::Left), cx);
            window.pointer_up(fourth, MouseButton::Left, cx);
            window.change_modifiers(Modifiers::default(), cx);
        });
        let mut chosen = env.selected();
        chosen.sort();
        assert_eq!(chosen, ["docs", "تقرير الربع.pdf"]);
    }
}

#[gpui_kit::test]
fn a_marquee_held_at_the_bottom_scrolls_and_selects_what_comes_into_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    env.frame();
    let (from, to) = env.visual.update(|window, cx| {
        window.render_frame(cx);
        let body = window.find("file-grid-body").bounds();
        // The space before the first tile of a row is no tile: a press there is on the empty part.
        let from = point(body.left() + px(2.), body.top() + px(20.));
        let to = point(body.center().x, body.bottom() - px(4.));
        (from, to)
    });
    let top = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.scroll_top());
    env.visual.update(|window, cx| {
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(to, Some(MouseButton::Left), cx);
    });
    let (before, picked) = (top(&env), env.selected().len());
    assert!(picked > 0 && picked < 604);
    // Held there, it scrolls, and the rectangle covers more.
    for _ in 0..10 {
        testing::frame_after(&mut env.visual, Duration::from_millis(40));
    }
    env.frame();
    assert!(top(&env) > before, "scrolled from {before} to {}", top(&env));
    assert!(env.selected().len() > picked, "{} tiles", env.selected().len());
    // Released, it stops.
    env.visual
        .update(|window, cx| window.pointer_up(to, MouseButton::Left, cx));
    let stopped = top(&env);
    testing::frame_after(&mut env.visual, Duration::from_millis(40));
    assert_eq!(top(&env), stopped);
}

#[gpui_kit::test]
fn the_middle_button_held_on_a_folder_scrolls_the_grid_and_opens_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    env.frame();
    let top = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.scroll_top());
    let tabs = |env: &Env| env.explorer.read_with(&env.visual, |e, _| e.panes()[0].tabs.len());
    let tabs_before = tabs(&env);
    let (on_docs, below) = env.visual.update(|window, cx| {
        window.render_frame(cx);
        let tile = window.find(("file-grid-tile", 0usize)).bounds();
        (tile.center(), tile.center() + point(px(0.), px(150.)))
    });
    env.visual.update(|window, cx| {
        window.pointer_down(on_docs, MouseButton::Middle, cx);
        window.pointer_move(below, Some(MouseButton::Middle), cx);
    });
    for _ in 0..10 {
        testing::frame_after(&mut env.visual, Duration::from_millis(16));
    }
    env.frame();
    let scrolled = top(&env);
    assert!(scrolled > 100., "{scrolled}");
    // Let go after moving: it stops, and the folder it went down on stays where it is.
    env.visual
        .update(|window, cx| window.pointer_up(below, MouseButton::Middle, cx));
    testing::frame_after(&mut env.visual, Duration::from_millis(40));
    assert!((top(&env) - scrolled).abs() < 0.5, "{scrolled} -> {}", top(&env));
    assert_eq!(tabs(&env), tabs_before);
}

#[gpui_kit::test]
fn the_middle_buttons_scrolling_ends_when_the_folder_changes_or_the_grid_is_put_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    env.frame();
    let scrolling = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.autoscroll.is_some());
    // Clicked on a file (a.jpg): the pointer steers from now on.
    let click = |env: &mut Env| {
        let (on_file, _) = spots(env, 1);
        env.visual.update(|window, cx| {
            window.pointer_down(on_file, MouseButton::Middle, cx);
            window.pointer_up(on_file, MouseButton::Middle, cx);
        });
        env.frame();
    };
    click(&mut env);
    assert!(scrolling(&env));
    // Another folder opens in the tab, as the keyboard can make it while the pointer steers.
    env.go("C:\\x\\docs");
    env.frame();
    assert!(!scrolling(&env), "it was for the folder before");
    env.go("C:\\x");
    env.frame();
    click(&mut env);
    assert!(scrolling(&env));
    // The tab goes to the list: the grid is kept, and takes no Esc for a mark nobody sees.
    env.grid.update(&mut env.visual, FileGrid::pause);
    assert!(!scrolling(&env));
}

#[gpui_kit::test]
fn the_arabic_interface_counts_the_marquees_columns_from_the_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    testing::set_rtl(true);
    env.explorer.update(&mut env.visual, |_, cx| cx.notify());
    // In Arabic the first tile is at the right: from below the first (docs) to the second (a.jpg).
    let (first, below_first) = spots(&mut env, 0);
    let (second, _) = spots(&mut env, 1);
    assert!(first.x > second.x);
    env.visual.update(|window, cx| {
        window.pointer_down(below_first, MouseButton::Left, cx);
        window.pointer_move(second, Some(MouseButton::Left), cx);
        window.pointer_up(second, MouseButton::Left, cx);
    });
    let mut chosen = env.selected();
    chosen.sort();
    assert_eq!(chosen, ["a.jpg", "docs"]);
    testing::set_rtl(false);
}

/// Hands Glint's drop target's events to the window, as it would, and returns what the views answered.
struct Dragging {
    answers: DropAnswers,
    files: Vec<PathBuf>,
}

impl Dragging {
    fn new(files: &[&str]) -> Self {
        Dragging {
            answers: DropAnswers::default(),
            files: files.iter().map(PathBuf::from).collect(),
        }
    }

    /// The pointer arrives (the first call) or moves to `at`; returns what the views said a drop there does.
    fn over(&self, env: &mut Env, at: Point<Pixels>, first: bool) -> Answer {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            if first {
                // The drag before this one has left the window.
                drops::dispatch(DropEvent::Leave, &self.answers, window, cx);
            }
            let event = if first {
                DropEvent::Enter {
                    paths: self.files.clone(),
                    x,
                    y,
                }
            } else {
                DropEvent::Over { x, y }
            };
            drops::dispatch(event, &self.answers, window, cx);
            window.render_frame(cx);
        });
        self.answers.get()
    }

    fn drop_at(&self, env: &mut Env, at: Point<Pixels>, effect: DropEffect) {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        env.visual.update(|window, cx| {
            drops::dispatch(
                DropEvent::Drop {
                    paths: self.files.clone(),
                    x,
                    y,
                    drag: testing::drag_for(effect),
                },
                &self.answers,
                window,
                cx,
            );
        });
        env.visual.run_until_parked();
    }
}

fn drop_over(env: &Env) -> Option<DropOver> {
    env.grid.read_with(&env.visual, |grid, _| grid.drop_over.clone())
}

fn drop_lit(env: &mut Env) -> bool {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("file-grid-drop").is_some()
    })
}

#[gpui_kit::test]
fn files_dragged_onto_a_folder_tile_go_into_it_and_onto_the_background_into_the_folder_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let mut env = env(cx, &disk, plain());
    let outside = r"C:\other\ملف.txt";
    let files = Dragging::new(&[outside]);
    let (docs, below) = spots(&mut env, 0);
    let (a_jpg, _) = spots(&mut env, 1);

    // Over a folder tile: the drag says "into docs", and that tile lights (not the whole grid).
    assert_eq!(files.over(&mut env, docs, true), under("docs"));
    assert_eq!(drop_over(&env), Some(DropOver::Tile(r"C:\x\docs".into())));
    assert!(!drop_lit(&mut env));
    // The words are the ones File Explorer's picture will show.
    let words = env
        .grid
        .read_with(&env.visual, |grid, cx| grid.drop_words(Path::new(r"C:\x\docs"), cx));
    assert_eq!(
        (words.copy.as_str(), words.moves.as_str()),
        ("Copy to %1", "Move to %1")
    );
    files.drop_at(&mut env, docs, DropEffect::Copy);
    assert_eq!(
        disk.ops(),
        [FileOp::Copy {
            sources: vec![outside.into()],
            dest: r"C:\x\docs".into()
        }]
    );
    assert_eq!(drop_over(&env), None, "nothing lit after the drop");

    // Over a file tile or the empty part: the folder shown, lit as a whole. Shift moves.
    assert_eq!(files.over(&mut env, a_jpg, true), under("x"));
    assert_eq!(drop_over(&env), Some(DropOver::Pane));
    assert!(drop_lit(&mut env));
    assert_eq!(files.over(&mut env, below, false), under("x"));
    files.drop_at(&mut env, below, DropEffect::Move);
    assert_eq!(
        disk.ops()[1..],
        [FileOp::Move {
            sources: vec![outside.into()],
            dest: r"C:\x".into()
        }]
    );
}

#[gpui_kit::test]
fn files_held_at_the_bottom_scroll_the_grid_until_they_are_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    let files = Dragging::new(&[r"C:\other\ملف.txt"]);
    let body = testing::bounds_of(&mut env.visual, "file-grid-body");
    let bottom = point(body.center().x, body.bottom() - px(4.));
    let after = |env: &mut Env| {
        for _ in 0..10 {
            testing::frame_after(&mut env.visual, Duration::from_millis(16));
            env.frame();
        }
        env.grid.read_with(&env.visual, |grid, _| grid.scroll_top())
    };
    files.over(&mut env, bottom, true);
    let held = after(&mut env);
    assert!(held > 100., "{held}");
    assert_eq!(files.over(&mut env, body.center(), false), under("x"));
    assert!((after(&mut env) - held).abs() < 0.5, "in the middle it rests");
    files.over(&mut env, bottom, false);
    files.drop_at(&mut env, bottom, DropEffect::Copy);
    assert!((after(&mut env) - held).abs() < 0.5, "let go");
}

#[gpui_kit::test]
fn a_folder_tile_opens_under_held_files_and_takes_a_drop_right_after(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let inner = r"C:\x\docs";
    disk.folder(inner, vec![folder(inner, "deeper")]);
    let mut env = env(cx, &disk, plain());
    let files = Dragging::new(&[r"C:\other\ملف.txt"]);
    let (docs, _) = spots(&mut env, 0);
    files.over(&mut env, docs, true);
    env.visual.executor().advance_clock(Duration::from_millis(500));
    env.settle(|env| env.path() == inner);
    // The folder in it is under the pointer now.
    assert_eq!(files.over(&mut env, docs, false), under("docs"));
    assert_eq!(drop_over(&env), Some(DropOver::Pane));
    files.drop_at(&mut env, docs, DropEffect::Copy);
    assert!(
        matches!(disk.ops().as_slice(), [FileOp::Copy { dest, .. }] if dest == Path::new(inner)),
        "{:?}",
        disk.ops()
    );
}

#[gpui_kit::test]
fn a_drop_that_would_do_nothing_or_that_nothing_can_take_is_refused(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let mut env = env(cx, &disk, plain());
    let (docs, below) = spots(&mut env, 0);
    let (a_jpg, _) = spots(&mut env, 1);

    // Files already in the folder, dropped on its background (or on a file in it): nothing to do there.
    let here = Dragging::new(&[r"C:\x\a.jpg"]);
    assert_eq!(here.over(&mut env, below, true), Answer::Refuse);
    assert_eq!(drop_over(&env), None);
    assert!(!drop_lit(&mut env));
    assert_eq!(here.over(&mut env, a_jpg, false), Answer::Refuse);
    // But a folder tile of it takes them in.
    assert_eq!(here.over(&mut env, docs, false), under("docs"));
    // A folder dropped into itself.
    let itself = Dragging::new(&[r"C:\x\docs"]);
    assert_eq!(itself.over(&mut env, docs, true), Answer::Refuse);
    // A drop there does nothing, even if Windows makes one.
    here.over(&mut env, below, false);
    here.drop_at(&mut env, below, DropEffect::Copy);
    assert_eq!(disk.ops(), Vec::<FileOp>::new());

    // Outside the grid nothing is answered.
    let elsewhere = Dragging::new(&[r"C:\other\a.txt"]);
    assert_eq!(elsewhere.over(&mut env, point(px(-5.), px(-5.)), true), Answer::Refuse);
    assert_eq!(drop_over(&env), None);

    // This PC is no folder; nor are search results or archives; a folder Windows keeps closed takes nothing.
    env.go("");
    assert_eq!(elsewhere.over(&mut env, below, false), Answer::Refuse);
    assert_eq!(drop_over(&env), None);
}

#[gpui_kit::test]
fn files_dropped_on_an_archive_or_in_an_open_one_are_added_to_it_and_no_new_one_is_made(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let (zip, report) = (r"C:\x\photos.zip", r"C:\x\report.pdf");
    disk.folder(
        r"C:\x",
        vec![file(r"C:\x", "photos.zip", 300, 0), file(r"C:\x", "report.pdf", 50, 0)],
    );
    disk.archive_folder(zip, zip, vec![folder(zip, "2024"), file(zip, "readme.txt", 1, 0)]);
    let mut env = env(cx, &disk, plain());
    let files = Dragging::new(&[report]);
    // On its tile, after the pointer has rested there.
    let (tile, _) = spots(&mut env, 0);
    files.over(&mut env, tile, true);
    env.visual.executor().advance_clock(Duration::from_millis(300));
    env.frame();
    files.drop_at(&mut env, tile, DropEffect::Copy);
    // In its window: on a folder in it, and on the empty part.
    env.go(zip);
    let (inner, below) = spots(&mut env, 0);
    for (at, name) in [(inner, "2024"), (below, "photos.zip")] {
        let answer = files.over(&mut env, at, true);
        assert!(
            matches!(&answer, Answer::Accept(under) if under.name == name && under.copy == "Add to %1"),
            "{answer:?}"
        );
        files.drop_at(&mut env, at, DropEffect::Copy);
    }
    let added = disk.additions();
    let folders: Vec<&str> = added.iter().map(|(request, _)| request.folder.as_str()).collect();
    assert_eq!(folders, ["", "2024", ""]);
    let is_the_zip = |request: &AddRequest| request.archive == Path::new(zip) && request.paths == [Path::new(report)];
    assert!(added.iter().all(|(request, _)| is_the_zip(request)), "{added:?}");
    assert!(disk.compressions().is_empty());
    assert_eq!(disk.ops(), []);
}

/// Issue #158: with the pointer where the notice of a delete comes up, the wheel did nothing any more.
#[gpui_kit::test]
fn the_wheel_scrolls_the_tiles_under_a_notice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(300), plain());
    env.visual
        .update(|window, cx| window.push_notification(Notification::info("1 item moved to the Recycle Bin"), cx));
    testing::settle_notifications(&mut env.visual);
    let notice = testing::bounds_of(&mut env.visual, "notification").center();
    let top = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.scroll_top());
    env.wheel_at(notice, -3., Modifiers::default());
    env.frame();
    assert!((top(&env) - 100.).abs() < 1., "{}", top(&env));
    // It is still the notice that a click there is for.
    env.visual.update(|window, cx| {
        window.pointer_move(notice, None, cx);
        window.pointer_down(notice, MouseButton::Left, cx);
        window.pointer_up(notice, MouseButton::Left, cx);
    });
    assert_eq!(env.selected(), [""; 0]);
}

/// Bug: the dragged picture named the folder, and the files that were let go stayed where they were.
#[gpui_kit::test]
fn a_notice_over_the_grid_lets_files_through_and_a_dialog_does_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let mut env = env(cx, &disk, plain());
    let outside = r"C:\other\ملف.txt";
    let files = Dragging::new(&[outside]);
    env.visual
        .update(|window, cx| window.push_notification(Notification::info("Moved 1 item"), cx));
    testing::settle_notifications(&mut env.visual);
    let notice = testing::bounds_of(&mut env.visual, "notification").center();
    files.over(&mut env, notice, true);
    assert_eq!(files.over(&mut env, notice, false), under("x"));
    files.drop_at(&mut env, notice, DropEffect::Move);
    assert_eq!(
        disk.ops(),
        [FileOp::Move {
            sources: vec![outside.into()],
            dest: r"C:\x".into()
        }]
    );
    // Held there, they don't keep it up.
    files.over(&mut env, notice, true);
    env.visual.executor().advance_clock(Duration::from_secs(6));
    testing::settle_notifications(&mut env.visual);
    assert!(!testing::has_id(&mut env.visual, "notification"));

    env.visual
        .update(|window, cx| window.open_dialog(cx, |dialog, _, _| dialog));
    let (docs, _) = spots(&mut env, 0);
    assert_eq!(files.over(&mut env, docs, true), Answer::Refuse);
    assert_eq!(drop_over(&env), None);
}

#[gpui_kit::test]
fn the_recycle_bin_is_told_from_a_folder_whose_own_name_is_on_the_drag(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let env = env(cx, &disk(0), plain());
    env.grid.read_with(&env.visual, |grid, cx| {
        let bin = grid.drop_words(Path::new(glint_model::paths::RECYCLE_BIN), cx);
        assert_eq!(bin.place, DropPlace::RecycleBin);
        assert_eq!(bin.name, "Recycle Bin");
        let folder = grid.drop_words(Path::new(r"C:\x\docs"), cx);
        assert_eq!(folder.place, DropPlace::Folder { drive: "C:".into() });
        assert_eq!(folder.name, "docs");
        let arabic = grid.drop_words(Path::new(r"C:\x\تقارير"), cx);
        assert_eq!(arabic.name, "تقارير");
    });
}

#[gpui_kit::test]
fn the_arabic_interface_finds_the_tile_under_a_drag_from_the_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    testing::set_rtl(true);
    env.explorer.update(&mut env.visual, |_, cx| cx.notify());
    let files = Dragging::new(&[r"C:\other\ملف.txt"]);
    let (docs, _) = spots(&mut env, 0);
    let (pdf, _) = spots(&mut env, 3);
    assert!(docs.x > pdf.x, "docs is at the right");
    // (The drag's words are Arabic now, too: the tile is found by its name.)
    let named = |answer: Answer| match answer {
        Answer::Accept(under) => Some(under.name),
        _ => None,
    };
    assert_eq!(named(files.over(&mut env, docs, true)).as_deref(), Some("docs"));
    // The Arabic-named file is a file: the folder shown takes it.
    assert_eq!(named(files.over(&mut env, pdf, false)).as_deref(), Some("x"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn tiles_dragged_out_are_dim_until_the_drag_is_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    env.click(1);
    let dragging = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.dragging.clone());
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let from = window.find(("file-grid-tile", 1usize)).bounds().center();
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(from + point(px(12.), px(0.)), Some(MouseButton::Left), cx);
        window.pointer_up(from + point(px(12.), px(0.)), MouseButton::Left, cx);
    });
    let dim = dragging(&env).expect("the dragged items are dim");
    assert!(dim.iter().all(|path| path.ends_with("a.jpg")) && dim.len() == 1);
    // Windows has the pointer while it drags; the first move with no button down is after it.
    env.visual.update(|window, cx| {
        window.pointer_move(point(px(300.), px(300.)), None, cx);
    });
    assert!(dragging(&env).is_none());
    // Or the one who ran the drag says so.
    env.grid.update(&mut env.visual, |grid, cx| {
        grid.dragging = Some(Arc::new(HashSet::from([PathBuf::from("x")])));
        grid.end_drag(cx);
    });
    assert!(dragging(&env).is_none());
}

#[gpui_kit::test]
fn the_menu_key_opens_the_menu_at_the_focused_tiles_bottom_start_corner(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(20), plain());
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    env.visual.update(|_, cx| {
        cx.subscribe(&env.grid, move |_, event: &FileGridEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    let corner = |env: &mut Env, tile: usize, rtl: bool| {
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            let bounds = window.find(("file-grid-tile", tile)).bounds();
            point(if rtl { bounds.right() } else { bounds.left() }, bounds.bottom())
        })
    };
    let asked = |events: &Rc<RefCell<Vec<FileGridEvent>>>| match events.borrow().last() {
        Some(FileGridEvent::ContextMenu { position, .. }) => Some(*position),
        _ => None,
    };
    // A tile in the second row, not the first: the corner moves with the row and the column.
    env.click(1);
    env.press("down");
    env.press("shift-f10");
    let focused = env.grid.read_with(&env.visual, |grid, cx| {
        grid.snapshot(cx)
            .and_then(|(rows, selection)| FileGrid::focus_index(&rows, &selection))
    });
    let tile = focused.expect("a focused tile");
    let (want, got) = (corner(&mut env, tile, false), asked(&events).expect("a menu"));
    assert!(
        (f32::from(want.x - got.x)).abs() < 1.5 && (f32::from(want.y - got.y)).abs() < 1.5,
        "{got:?} is not the corner {want:?}"
    );
    // In Arabic it is the bottom right of the tile.
    testing::set_rtl(true);
    env.explorer.update(&mut env.visual, |_, cx| cx.notify());
    env.press("shift-f10");
    let (want, got) = (corner(&mut env, tile, true), asked(&events).expect("a menu"));
    assert!(
        (f32::from(want.x - got.x)).abs() < 1.5 && (f32::from(want.y - got.y)).abs() < 1.5,
        "{got:?} is not the corner {want:?}"
    );
    testing::set_rtl(false);
}

/// A folder of real SVG files, for the grid to draw itself.
fn svg_folder(name: &str, files: &[(&str, &str)]) -> (Scratch, Vec<FileEntry>) {
    let dir = Scratch::new(&format!("grid-{name}"));
    let mut entries = Vec::new();
    for (file_name, text) in files {
        std::fs::write(dir.join(file_name), text).expect("a temp file");
        entries.push(file(&dir.to_string_lossy(), file_name, text.len() as u64, 1));
    }
    (dir, entries)
}

#[gpui_kit::test]
fn svg_files_are_drawn_by_the_grid_crisp_in_their_own_shape_and_never_asked_of_windows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let wide = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="200" height="100" fill="#c00"/></svg>"##;
    let tall = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 50 200"><rect width="50" height="200" fill="#06c"/></svg>"##;
    let (dir, mut entries) = svg_folder(
        "tiles",
        &[
            ("wide.svg", wide),
            ("tall.svg", tall),
            ("broken.svg", "this is not a drawing"),
        ],
    );
    let dir_text = dir.to_string_lossy().to_string();
    entries.push(file(&dir_text, "photo.jpg", 10, 1));
    let disk = disk(0);
    disk.folder(&dir_text, entries.clone());
    let fake = plain();
    let mut env = env(cx, &disk, fake.clone());
    env.go(&dir_text);
    let scale = env.visual.update(|window, _| window.scale_factor());
    env.settle(|env| {
        env.service
            .read_with(&env.visual, |t, _| t.held_count() >= 3 && t.pending_count() == 0)
    });
    // Windows was asked about the photo only.
    let asked: Vec<String> = fake
        .asked
        .borrow()
        .iter()
        .map(|a| a.path.clone())
        .filter(|path| path.starts_with(&dir_text))
        .collect();
    assert!(
        !asked.is_empty() && asked.iter().all(|path| path.ends_with("photo.jpg")),
        "{asked:?}"
    );
    let look = |name: &str| {
        let entry = entries.iter().find(|e| e.name == name).expect("an entry").clone();
        env.service.read_with(&env.visual, |t, _| t.look(&entry, 96.0, scale))
    };
    let thumbnail::Look::Picture(wide) = look("wide.svg") else {
        panic!("the wide drawing is drawn");
    };
    let thumbnail::Look::Picture(tall) = look("tall.svg") else {
        panic!("the tall drawing is drawn");
    };
    // The shape is kept, and the long side fills the square.
    assert!(
        (wide.width / wide.height - 2.0).abs() < 0.1,
        "{}x{}",
        wide.width,
        wide.height
    );
    assert!(
        (tall.width / tall.height - 0.25).abs() < 0.05,
        "{}x{}",
        tall.width,
        tall.height
    );
    assert!((wide.width - 96.0).abs() < 2.0 && (tall.height - 96.0).abs() < 2.0);
    // What is not a drawing keeps its icon.
    assert!(matches!(look("broken.svg"), thumbnail::Look::Icon));
}

#[test]
fn only_svg_files_the_grid_can_read_are_drawn_by_it() {
    use glint_model::entries::attr;
    let svg = |size: u64| file("C:\\x", "logo.SVG", size, 1);
    assert!(thumbnail::is_vector(&svg(1_000)));
    assert!(thumbnail::is_vector(&svg(4 << 20)), "4 MB is the most");
    assert!(!thumbnail::is_vector(&svg((4 << 20) + 1)));
    assert!(!thumbnail::is_vector(&file("C:\\x", "a.png", 10, 1)));
    assert!(!thumbnail::is_vector(&folder("C:\\x", "d.svg")));
    let mut inside = svg(10);
    inside.attrs |= attr::IN_ARCHIVE;
    assert!(!thumbnail::is_vector(&inside), "not in archives");
    let mut cloud = svg(10);
    cloud.attrs |= attr::OFFLINE;
    assert!(
        !thumbnail::is_vector(&cloud),
        "an online-only file isn't downloaded to be drawn"
    );
}

#[test]
fn every_icon_the_grid_draws_is_in_the_embedded_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::StickyNote,
        IconName::ChevronUp,
        IconName::ChevronDown,
        IconName::SearchX,
        IconName::Trash,
        IconName::FolderOpen,
        IconName::Cloud,
        IconName::CircleCheck,
        IconName::RefreshCw,
        IconName::KeyRound,
        IconName::FileX,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

/// Space in the grid's rename box types a space. Space is Quick Look in the grid's context, and the box is
/// inside it, so the box's context switches it off (as the list's does).
#[gpui_kit::test]
fn space_in_the_rename_box_types_a_space_not_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    // What the keymap runs for `key` where the keyboard is now.
    let bound = |env: &mut Env, key: &'static str| -> Vec<KeyBinding> {
        env.visual.update(|window, cx| {
            let stack = window.context_stack();
            let keystroke = Keystroke::parse(key).expect("a keystroke written in the test");
            cx.key_bindings()
                .borrow()
                .bindings_for_input(&[keystroke], &stack)
                .0
                .into_vec()
        })
    };
    let quick_look = |bindings: &[KeyBinding]| {
        bindings
            .iter()
            .any(|binding| binding.action().as_any().is::<QuickLook>())
    };
    env.click(2);
    assert!(
        quick_look(&bound(&mut env, "space")),
        "in the grid, Space is Quick Look"
    );
    // F2 as the workspace answers it: the explorer starts renaming the focused item. Two frames, because one
    // makes the box and the next focuses it.
    env.explorer.update(&mut env.visual, |e, cx| e.begin_rename(None, cx));
    env.frame();
    env.frame();
    assert!(
        !quick_look(&bound(&mut env, "space")),
        "in the rename box, Space is typing"
    );
    // "b" is selected: typing replaces it, with a space in the middle.
    env.visual.update(|window, cx| window.input("my", cx));
    env.press("space");
    env.visual.update(|window, cx| window.input("file", cx));
    env.press("enter");
    env.settle(|env| env.tile_names().iter().any(|name| name == "my file.txt"));
    assert_eq!(env.selected(), ["my file.txt"]);
}

mod scrubbing {
    use super::*;
    use crate::components::preview::player::PlayerSources;
    use crate::components::preview::player::sources::init_with;
    use std::cell::Cell;

    /// Player sources that open nothing and read no frames of any video, counting the requests.
    fn quiet_sources(asked: Rc<Cell<usize>>) -> PlayerSources {
        PlayerSources {
            open: Rc::new(|_, _| unreachable!("a grid tile never plays")),
            peaks: Rc::new(|_| Box::pin(async { None })),
            cover: Rc::new(|_| Box::pin(async { None })),
            still: Rc::new(|_| Box::pin(async { None })),
            extract: Rc::new(|_| {
                Box::pin(async {
                    Err(crate::components::preview::sources::ArchiveError::Archive(
                        glint_core::archive::Error::NotInArchive,
                    ))
                })
            }),
            frames: Rc::new(move |_| {
                asked.set(asked.get() + 1);
                async_channel::unbounded().1
            }),
            tools: None,
        }
    }

    fn videos() -> FakeDisk {
        let disk = FakeDisk::new();
        let mut locked = file("C:\\x", "locked.mp4", 5, 3);
        locked.attrs |= glint_model::entries::attr::IN_ARCHIVE | glint_model::entries::attr::ENCRYPTED;
        disk.folder(
            "C:\\x",
            vec![
                file("C:\\x", "a.mp4", 1_000, 1),
                file("C:\\x", "b.mkv", 2_000, 2),
                file("C:\\x", "c.txt", 10, 3),
                locked,
            ],
        );
        disk
    }

    fn tile_of(env: &mut Env, name: &str) -> usize {
        env.tile_names().iter().position(|n| n == name).expect(name)
    }

    fn hover(env: &mut Env, tile: usize, hovered: bool) {
        let grid = env.grid.clone();
        env.visual.update(|window, cx| {
            grid.update(cx, |grid, cx| grid.tile_hover(tile, hovered, window, cx));
            window.render_frame(cx);
        });
    }

    fn over(env: &Env) -> Option<String> {
        env.grid.read_with(&env.visual, |g, _| g.scrub.path().map(into_text))
    }

    #[gpui_kit::test]
    fn only_the_video_tile_the_pointer_is_on_holds_a_scrub(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let asked = Rc::new(Cell::new(0));
        let sources = quiet_sources(asked.clone());
        let disk = videos();
        cx.update(|cx| {
            testing::init(cx);
            init_with(cx, sources);
        });
        let mut env = env(cx, &disk, Rc::new(Fake::default()));
        env.frame();
        let (a, b, text, locked) = (
            tile_of(&mut env, "a.mp4"),
            tile_of(&mut env, "b.mkv"),
            tile_of(&mut env, "c.txt"),
            tile_of(&mut env, "locked.mp4"),
        );
        assert_eq!(over(&env), None, "nothing is made until the pointer arrives");
        assert_eq!(asked.get(), 0);

        hover(&mut env, a, true);
        assert_eq!(over(&env).as_deref(), Some("C:\\x\\a.mp4"));
        env.visual
            .update(|window, _| assert!(window.try_find("video-scrub").is_some()));

        // The next tile's overlay replaces it: never two.
        hover(&mut env, b, true);
        hover(&mut env, a, false);
        assert_eq!(
            over(&env).as_deref(),
            Some("C:\\x\\b.mkv"),
            "leaving a late tile keeps the new one"
        );
        env.visual
            .update(|window, _| assert_eq!(window.find_all("video-scrub").len(), 1));

        hover(&mut env, b, false);
        assert_eq!(over(&env), None);
        env.visual
            .update(|window, _| assert!(window.try_find("video-scrub").is_none()));

        // Not a video, and a video that can't be read.
        hover(&mut env, text, true);
        hover(&mut env, locked, true);
        assert_eq!(over(&env), None);
    }

    /// Every file's tile takes part in Aware's resting, not only folders and videos: a file the pointer stays on
    /// is looked at ahead, one it only crosses is not, and a video still gets its scrub.
    #[gpui_kit::test]
    fn the_pointer_resting_on_any_file_tile_looks_at_it_ahead_and_a_video_still_scrubs(cx: &mut TestAppContext) {
        use crate::aware::{RESTS_FOR, Sources, init_with as aware_with};
        let _guard = testing::lock();
        let sources = quiet_sources(Rc::new(Cell::new(0)));
        let disk = videos();
        // Only a fixed drive's files are looked at ahead.
        disk.set_drives(vec![explorer::Drive {
            path: "C:\\".into(),
            label: String::new(),
            kind: explorer::DriveKind::Fixed,
            fs: "NTFS".into(),
            total: 100,
            free: 50,
        }]);
        cx.update(|cx| {
            testing::init(cx);
            init_with(cx, sources);
        });
        let mut env = env(cx, &disk, Rc::new(Fake::default()));
        let drives = env.explorer.update(cx, Explorer::refresh_drives);
        cx.foreground_executor().block_test(drives);
        let looked: Rc<RefCell<Vec<String>>> = Rc::default();
        let seen = looked.clone();
        cx.update(|cx| {
            aware_with(
                cx,
                Sources {
                    probe: Rc::new(move |asks, _, _| {
                        seen.borrow_mut().extend(asks.into_iter().map(|ask| ask.path));
                        async_channel::unbounded().1
                    }),
                    ..Sources::still()
                },
            );
        });
        env.frame();
        let (video, text) = (tile_of(&mut env, "a.mp4"), tile_of(&mut env, "c.txt"));
        let pointer_on = |env: &mut Env, tile: usize| {
            env.visual.update(|window, cx| {
                window.render_frame(cx);
                window.hover(("file-grid-tile", tile), cx);
            });
        };
        let rest = |env: &mut Env| {
            env.visual.executor().advance_clock(RESTS_FOR * 3);
            env.visual.run_until_parked();
            env.frame();
        };

        // A text file is found out about after the pointer has stayed on it.
        pointer_on(&mut env, text);
        rest(&mut env);
        assert!(
            looked.borrow().iter().any(|path| path == "C:\\x\\c.txt"),
            "{:?}",
            looked.borrow()
        );

        // A video is too, and its scrub is made as before.
        pointer_on(&mut env, video);
        rest(&mut env);
        assert!(looked.borrow().iter().any(|path| path == "C:\\x\\a.mp4"));
        assert_eq!(over(&env).as_deref(), Some("C:\\x\\a.mp4"));
    }

    #[test]
    fn a_scrub_is_asked_for_in_device_pixels() {
        use crate::components::preview::player::Scrub;
        assert_eq!(Scrub::width_for(160., 1.5), 240);
    }
}

mod empty_find;
mod parity;
mod rename;

#[gpui_kit::test]
fn a_folder_read_ahead_says_what_it_holds_under_its_tile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let said = |env: &mut Env| -> Option<String> {
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find(("file-grid-peek", 0usize))
                .and_then(|peek| peek.label().map(str::to_string))
        })
    };
    assert_eq!(said(&mut env), None);
    // The pointer rests on the folder (the grid asks the explorer to read it ahead then): the line under its name,
    // where a file says its size, says what is in it.
    env.explorer
        .update(&mut env.visual, |e, cx| e.prefetch_folder("C:\\x\\docs", cx));
    env.settle(|env| env.explorer.read_with(&env.visual, |e, _| !e.peeks().is_empty()));
    let words = said(&mut env).expect("the folder's tile says what it holds");
    assert!(words.starts_with("1 file"), "{words}");
}

#[gpui_kit::test]
fn a_tile_leaves_out_whole_facts_of_what_a_folder_holds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, docs) = (disk(0), "C:\\x\\docs");
    let mut items = vec![folder(docs, "a"), folder(docs, "b")];
    items.extend((0..13).map(|n| file(docs, &format!("{n}.txt"), 1_024, 0)));
    disk.folder(docs, items);
    let mut env = env(cx, &disk, plain());
    env.explorer
        .update(&mut env.visual, |e, cx| e.prefetch_folder(docs, cx));
    env.settle(|env| env.explorer.read_with(&env.visual, |e, _| !e.peeks().is_empty()));
    let drawn = drawn_instead(&mut env.visual, ("file-grid-peek", 0_usize));
    let drawn = drawn.expect("there is no room for all of it");
    assert!(
        ["2 folders · 13 files…", "2 folders…"].contains(&drawn.as_str()),
        "{drawn}"
    );
}

/// The wheel turned with Ctrl held over the middle of tile `tile`: three lines is a notch.
fn zoom_over(env: &mut Env, tile: usize, lines: f32) {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let at = window.find(("file-grid-tile", tile)).bounds().center();
        window.dispatch_event(
            ScrollEvent {
                position: at,
                delta: ScrollDelta::Lines(point(0., lines)),
                modifiers: Modifiers::control(),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    });
    env.visual.run_until_parked();
    env.frame();
}

/// What the grid tells whoever listens, from here on.
fn events_of(env: &mut Env) -> Rc<RefCell<Vec<FileGridEvent>>> {
    let events = Rc::new(RefCell::new(Vec::new()));
    let (sink, grid) = (events.clone(), env.grid.clone());
    env.visual.update(|_, cx| {
        cx.subscribe(&grid, move |_, event: &FileGridEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    events
}

#[gpui_kit::test]
fn the_zoom_ends_at_the_biggest_tiles_and_never_goes_into_the_folder_under_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let events = events_of(&mut env);
    // One size under the biggest there is in this window. The grid has the keyboard first.
    env.click(1);
    for _ in glint_model::grid::STEPS {
        env.act(&GridLarger);
    }
    let biggest = env.tile_size();
    env.act(&GridSmaller);
    let under = env.tile_size();
    assert_ne!(under, biggest);
    // A spin over the folder's tile: a notch to the biggest, and there the zoom ends. The pane is told to give,
    // once a spin; the folder under the pointer is not gone into, however far the wheel turns.
    zoom_over(&mut env, 0, 3.);
    assert_eq!(env.tile_size(), biggest);
    zoom_over(&mut env, 0, 3.);
    zoom_over(&mut env, 0, 3.);
    assert_eq!(env.path(), "C:\\x");
    assert!(
        matches!(events.borrow().as_slice(), [FileGridEvent::Limit { inward: true }]),
        "{} events",
        events.borrow().len()
    );
    // Another spin (the other way and back is one) says so again, and goes nowhere either.
    zoom_over(&mut env, 0, -3.);
    assert_eq!(env.tile_size(), under);
    zoom_over(&mut env, 0, 3.);
    zoom_over(&mut env, 0, 3.);
    assert_eq!((env.path().as_str(), env.tile_size()), ("C:\\x", biggest));
    assert_eq!(events.borrow().len(), 2);
}

/// In a narrow pane several sizes come to the same tiles: a notch goes on to the next that looks different.
#[gpui_kit::test]
fn every_notch_of_a_zoom_shows_until_the_tiles_are_at_their_biggest(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let events = events_of(&mut env);
    env.widen(520.);
    zoom_over(&mut env, 0, -3.);
    let mut pictures = vec![env.thumb()];
    for _ in glint_model::grid::STEPS {
        zoom_over(&mut env, 0, 3.);
        if !events.borrow().is_empty() {
            break;
        }
        pictures.push(env.thumb());
    }
    assert!(
        matches!(events.borrow().as_slice(), [FileGridEvent::Limit { inward: true }]),
        "{:?}",
        events.borrow()
    );
    assert!(pictures.is_sorted_by(|a, b| a < b), "{pictures:?}");
    assert!(pictures.len() > 2 && pictures.len() < glint_model::grid::STEPS.len());
}

#[gpui_kit::test]
fn past_the_smallest_tiles_the_zoom_asks_for_the_list(cx: &mut TestAppContext) {
    use glint_model::grid::TileSize;
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let events = events_of(&mut env);
    env.click(0);
    env.act(&GridSmaller);
    env.act(&GridSmaller);
    assert_eq!(env.tile_size(), TileSize::Small);
    // A notch out over a file's tile: the list is asked for, with that item where the pointer is. The folder
    // and the tiles' size are as they were (a notch back in is these tiles again).
    zoom_over(&mut env, 2, -3.);
    assert_eq!((env.path().as_str(), env.tile_size()), ("C:\\x", TileSize::Small));
    assert!(
        matches!(
            events.borrow().as_slice(),
            [FileGridEvent::ZoomOut { anchor: Some((path, Some(_))) }] if path == "C:\\x\\b.txt"
        ),
        "{:?}",
        events.borrow()
    );
}

/// Somebody wants another size and never another view ([#232](https://github.com/shadijhade/glint/issues/232)).
#[gpui_kit::test]
fn the_zoom_ends_at_the_smallest_tiles_for_whoever_keeps_the_view(cx: &mut TestAppContext) {
    use glint_model::grid::TileSize;
    let _guard = testing::lock();
    let mut env = env(cx, &disk(0), plain());
    let events = events_of(&mut env);
    env.visual.update(|_, cx| {
        state::update(cx, |settings| settings.grid.zoom_keeps_view = true);
    });
    env.click(0);
    env.act(&GridSmaller);
    env.act(&GridSmaller);
    for _ in 0..3 {
        zoom_over(&mut env, 2, -3.);
    }
    assert_eq!(env.tile_size(), TileSize::Small);
    // Once for a spin of the wheel. On a PC that is busy these can be several.
    let events = events.borrow();
    assert!(!events.is_empty(), "the pane gives a little");
    let is_limit = |event: &FileGridEvent| matches!(event, FileGridEvent::Limit { inward: false });
    assert!(events.iter().all(is_limit), "{events:?}");
}

#[gpui_kit::test]
fn a_tiles_picture_is_where_it_is_drawn_and_the_list_is_asked_to_show_what_the_grid_did(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(3), plain());
    env.frame();
    let drawn = env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("file-grid-picture", 2usize)).bounds()
    });
    let grid = env.grid.clone();
    let picture = env
        .visual
        .update(|_, cx| grid.read(cx).tiles()?.picture_of(Path::new("C:\\x\\b.txt")))
        .expect("the tile is drawn");
    // Where a row's picture flies from is the square the tile's picture is drawn in.
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 1.5;
    assert!(
        near(picture.origin.x, drawn.origin.x) && near(picture.origin.y, drawn.origin.y),
        "{picture:?} against {drawn:?}"
    );
    assert!(
        near(picture.size.width, drawn.size.width) && near(picture.size.height, drawn.size.height),
        "{picture:?} against {drawn:?}"
    );
    assert_eq!(
        env.visual
            .update(|_, cx| grid.read(cx).tiles()?.picture_of(Path::new("C:\\x\\nothing"))),
        None
    );
    // With no pointer on a tile, the first tile on screen is what the next view shows first.
    let anchor = env.visual.update(|_, cx| grid.read(cx).anchor_at(None));
    assert_eq!(anchor, Some((PathBuf::from("C:\\x\\docs"), None)));
    // The grid goes out of sight and lets go of what it drew. Where its tiles were, taken before that, still
    // answers: the list that takes its place asks only in the frame after.
    let tiles = env
        .visual
        .update(|_, cx| grid.read(cx).tiles())
        .expect("the tiles are drawn");
    env.grid.update(&mut env.visual, FileGrid::pause);
    assert!(env.visual.update(|_, cx| grid.read(cx).tiles()).is_none());
    assert_eq!(tiles.picture_of(Path::new("C:\\x\\b.txt")), Some(picture));
    assert_eq!(tiles.first(), Some((PathBuf::from("C:\\x\\docs"), None)));
}

#[gpui_kit::test]
fn a_tiles_spot_is_where_the_tile_is_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(3), plain());
    env.frame();
    let tile = env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("file-grid-tile", 2usize)).bounds()
    });
    let grid = env.grid.clone();
    let spot = env
        .visual
        .update(|_, cx| grid.read(cx).spot_of(Path::new("C:\\x\\b.txt")))
        .expect("the tile is drawn");
    let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 3.;
    assert!(
        near(spot.origin.x, tile.origin.x) && near(spot.origin.y, tile.origin.y),
        "{spot:?} against {tile:?}"
    );
    assert!(
        near(spot.size.width, tile.size.width) && near(spot.size.height, tile.size.height),
        "{spot:?} against {tile:?}"
    );
    // What the grid doesn't show has no spot.
    assert_eq!(
        env.visual
            .update(|_, cx| grid.read(cx).spot_of(Path::new("C:\\x\\nothing"))),
        None
    );
}

mod marked_tiles {
    use super::*;
    use crate::components::row_facts::{self, fake};
    use crate::explorer::tags;
    use crate::testing::marks;
    use glint_model::marks::Marks;
    use std::sync::Arc;

    const ARABIC: &str = "تقرير الربع.pdf";

    /// Has the marks read from `backend`, for the grid opened next.
    pub(super) fn read_from(cx: &mut TestAppContext, backend: &Arc<fake::MarksBackend>) {
        let media = fake::Media::with(vec![]);
        let (backend, source): (Arc<dyn tags::Backend>, Arc<dyn row_facts::MediaSource>) = (backend.clone(), media);
        cx.update(|cx| {
            tags::init_with(cx, backend);
            row_facts::init_with(cx, source);
        });
    }

    /// The grid on `C:\x` (docs, a.jpg, b.txt, the Arabic pdf) whose marks are `items`, before any is read.
    fn marked_env(cx: &mut TestAppContext, items: &[(&str, Marks)]) -> Env {
        read_from(cx, &fake::MarksBackend::with(items));
        env(cx, &disk(0), plain())
    }

    fn pill_of(env: &mut Env, tile: usize) -> Option<Bounds<Pixels>> {
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(("file-grid-pill", tile)).map(|pill| pill.bounds())
        })
    }

    #[gpui_kit::test]
    fn a_labeled_tile_has_the_pill_an_unlabeled_one_has_none_and_an_unread_one_has_none(cx: &mut TestAppContext) {
        use gpui_kit::AssetSource as _;
        use gpui_kit::assets::AllAssets;
        let _guard = testing::lock();
        let mut env = marked_env(cx, &[("C:\\x\\a.jpg", marks(Some("Red"), &[], None))]);
        env.settle(|env| pill_of(env, 1).is_some());
        assert_eq!(pill_of(&mut env, 2), None, "no label, no pill");
        assert_eq!(pill_of(&mut env, 0), None);
        let path = IconName::StickyNote.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }

    #[gpui_kit::test]
    fn a_labeled_folder_is_in_its_labels_color_until_the_label_is_taken_off(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let red = marks(Some("Red"), &[], None);
        let backend = fake::MarksBackend::with(&[("C:\\x\\a.jpg", red.clone())]);
        read_from(cx, &backend);
        let disk = disk(0);
        let mut env = env(cx, &disk, plain());
        let is_red = |env: &mut Env| testing::has_id(&mut env.visual, labeled_in(theme::label_tone(0x00ef_4444)));
        env.settle(|env| pill_of(env, 1).is_some());
        assert!(!is_red(&mut env), "no folder has a label");
        let listed = disk.listed();
        env.visual.update(|_, cx| backend.change("C:\\x\\docs", red, cx));
        env.settle(|env| is_red(env) && pill_of(env, 0).is_some());
        env.visual
            .update(|_, cx| backend.change("C:\\x\\docs", Marks::default(), cx));
        env.settle(|env| !is_red(env) && pill_of(env, 0).is_none());
        assert_eq!(disk.listed(), listed, "nothing was listed again for it");
    }

    #[gpui_kit::test]
    fn a_tile_whose_marks_are_not_read_yet_has_no_pill(cx: &mut TestAppContext) {
        // A backend that never answers: the marks are never read, and nothing is drawn for them.
        struct Never;
        impl tags::Backend for Never {
            fn read(&self, _: Vec<String>) -> tags::Fut<Vec<Vec<String>>> {
                Box::pin(std::future::pending())
            }
            fn set(
                &self,
                _: Vec<String>,
                _: Vec<String>,
                _: Vec<String>,
            ) -> tags::Fut<Vec<(String, glint_model::marks::NotMarked)>> {
                Box::pin(std::future::pending())
            }
        }
        let _guard = testing::lock();
        let never: Arc<dyn tags::Backend> = Arc::new(Never);
        let media: Arc<dyn row_facts::MediaSource> = fake::Media::with(vec![]);
        cx.update(|cx| {
            tags::init_with(cx, never);
            row_facts::init_with(cx, media);
        });
        let mut unread = env(cx, &disk(0), plain());
        unread.frame();
        unread.visual.run_until_parked();
        assert_eq!(pill_of(&mut unread, 1), None, "not read yet: no pill, no placeholder");
    }

    #[gpui_kit::test]
    fn a_labeled_tile_that_is_selected_keeps_the_selection_and_the_pill_is_the_labels_wash_not_the_accent(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let mut env = marked_env(cx, &[("C:\\x\\a.jpg", marks(Some("Red"), &[], None))]);
        env.settle(|env| pill_of(env, 1).is_some());
        env.click(1);
        assert_eq!(env.selected(), ["a.jpg"]);
        assert!(pill_of(&mut env, 1).is_some(), "the pill stays under the selection");
        env.visual.update(|_, cx| {
            let labels = state::settings(cx).labels.clone();
            let marks = marks(Some("Red"), &[], None);
            let wash = tile::pill_wash(&glint_model::marks::shown(&labels, &marks), cx).expect("a pill");
            assert_eq!(wash, theme::label_wash(0x00ef_4444));
            let t = theme::tokens(cx);
            assert_ne!(wash, t.primary);
            assert_ne!(wash, t.selected);
            // A label this PC lacks gets its name's tag color, washed as strongly.
            let lacking = glint_model::marks::shown(&labels, &testing::marks(Some("Zzz"), &[], None));
            let wash = tile::pill_wash(&lacking, cx).expect("a pill");
            assert_eq!(wash.a, theme::label_wash(0x00ef_4444).a);
        });
    }

    #[gpui_kit::test]
    fn a_016_item_with_a_color_tag_and_no_label_has_that_colors_pill_and_only_the_other_tag_as_a_dot(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let mut env = marked_env(cx, &[("C:\\x\\a.jpg", marks(None, &["Work", "Red"], None))]);
        env.settle(|env| pill_of(env, 1).is_some());
        env.visual.update(|window, _| {
            assert!(window.try_find_by_label("Tags: Work").is_some(), "one dot, for Work");
            assert!(window.try_find_by_label("Tags: Work and Red").is_none());
            assert!(window.try_find_by_label("Tags: Red").is_none());
        });
    }

    #[gpui_kit::test]
    fn a_tile_with_a_comment_has_the_note_named_comment_with_the_comment_as_its_words(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = marked_env(
            cx,
            &[("C:\\x\\b.txt", marks(None, &[], Some("see the totals\nand the notes")))],
        );
        env.settle(|env| {
            env.visual
                .update(|window, _| window.try_find(("file-grid-note", 2usize)).is_some())
        });
        env.visual.update(|window, _| {
            // (The header has a Comment sort too: ask for the tile's note by its id.)
            let note = window.try_find(("file-grid-note", 2usize)).expect("the note");
            assert_eq!(note.role(), Some(Role::Image));
            assert_eq!(note.description(), Some("see the totals\nand the notes"));
            assert!(window.try_find(("file-grid-note", 1usize)).is_none());
        });
    }

    #[gpui_kit::test]
    fn a_tiles_name_says_label_tags_and_comment_when_it_has_them_and_only_the_name_when_not(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = marked_env(
            cx,
            &[(
                "C:\\x\\b.txt",
                marks(Some("Red"), &["Work", "Q3"], Some("see the totals\nand the notes")),
            )],
        );
        env.settle(|env| env.tile_names().iter().any(|name| name.starts_with("b.txt,")));
        let names = env.tile_names();
        assert!(
            names.contains(&"b.txt, label Red, tags Work and Q3, comment: see the totals".to_string()),
            "{names:?}"
        );
        assert!(names.contains(&"a.jpg".to_string()), "{names:?}");
    }

    /// [#220](https://github.com/shadijhade/glint/issues/220)
    #[gpui_kit::test]
    fn tags_say_their_names_on_tiles_with_room_for_them_once_settings_say_so(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let path = "C:\\x\\تقرير الربع.pdf";
        let mut env = marked_env(
            cx,
            &[(path, marks(None, &["Work", "A tag with a rather long name"], None))],
        );
        let tags = |env: &mut Env| {
            env.visual.update(|window, cx| {
                window.render_frame(cx);
                let drawn = window.try_find(("file-grid-tags", 3usize))?.bounds();
                Some((drawn, window.find(("file-grid-tile", 3usize)).bounds()))
            })
        };
        env.settle(|env| tags(env).is_some());
        let (dots, _) = tags(&mut env).expect("two dots");
        env.visual
            .update(|_, cx| state::update(cx, |settings| settings.marks.names = true));
        let (names, tile) = tags(&mut env).expect("two names");
        assert!(names.size.width > dots.size.width * 2. && names.size.height > dots.size.height * 2.);
        assert!(tile.contains(&names.origin) && tile.contains(&names.bottom_right()));
        // The smallest tiles have room for the dots alone. The grid has the keyboard first.
        env.click(1);
        for _ in 0..2 {
            env.act(&GridSmaller);
        }
        let (small, _) = tags(&mut env).expect("two dots");
        assert_eq!(small.size, dots.size);
    }

    #[gpui_kit::test]
    fn right_to_left_the_pill_is_under_the_name_s_picture_and_nothing_overlaps(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = marked_env(
            cx,
            &[(
                "C:\\x\\تقرير الربع.pdf",
                marks(Some("Red"), &["عمل"], Some("ملاحظة مهمة")),
            )],
        );
        testing::set_rtl(true);
        env.settle(|env| pill_of(env, 3).is_some());
        env.visual.update(|window, _| {
            let tile = window.find(("file-grid-tile", 3usize)).bounds();
            let picture = window.find(("file-grid-picture", 3usize)).bounds();
            let pill = window.find(("file-grid-pill", 3usize)).bounds();
            let note = window.find(("file-grid-note", 3usize)).bounds();
            let dots = window.find(("file-grid-tags", 3usize)).bounds();
            assert!(pill.top() >= picture.bottom() - px(1.), "{pill:?} under {picture:?}");
            assert!(
                tile.contains(&pill.origin) && tile.contains(&pill.bottom_right()),
                "{pill:?} in {tile:?}"
            );
            assert!(!pill.intersects(&note) && !pill.intersects(&dots) && !note.intersects(&dots));
            assert!(dots.left() > note.left() || dots.right() < note.right(), "side by side");
            let name = window.find(("file-grid-tile", 3usize));
            assert_eq!(name.role(), Some(Role::ListBoxOption));
            assert!(
                name.label().is_some_and(|l| l.starts_with(ARABIC)),
                "{:?}",
                name.label()
            );
        });
        testing::set_rtl(false);
    }
}
