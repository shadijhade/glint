//! The grid's compare marks: the pills over the thumbnails, in both reading directions, and the empty state of
//! "diff only".

use super::*;
use crate::components::file_list::no_differences_words;
use crate::explorer::Alike;
use gpui_kit::test::TestWindowExt;

const ARABIC: &str = "تقرير الربع.pdf";

impl Env {
    fn has_label(&mut self, label: &str) -> bool {
        self.visual
            .update(|window, _| window.try_find_by_label(label).is_some())
    }

    /// Where the middle of the element with this id is, from the window's left edge.
    fn middle(&mut self, id: (&'static str, usize)) -> f32 {
        self.visual
            .update(|window, _| f32::from(window.find(id).bounds().center().x))
    }
}

/// The folder `C:\x` of [`disk`] next to `C:\y`: `a.jpg` is the same, `b.txt` is newer there (so older here), the
/// Arabic file is only here and `docs` is a folder in both.
fn side_by_side(cx: &mut TestAppContext) -> Env {
    let disk = disk(0);
    disk.folder(
        "C:\\y",
        vec![
            folder("C:\\y", "docs"),
            file("C:\\y", "a.jpg", 2_000, 1),
            file("C:\\y", "b.txt", 10, 200_000),
            file("C:\\y", "other.txt", 3, 3),
        ],
    );
    disk.folder(
        "C:\\twin",
        vec![
            folder("C:\\twin", "docs"),
            file("C:\\twin", "a.jpg", 2_000, 1),
            file("C:\\twin", "b.txt", 10, 2),
            file("C:\\twin", ARABIC, 5_000, 3),
        ],
    );
    let mut env = env(cx, &disk, plain());
    env.explorer.update(&mut env.visual, Explorer::toggle_dual);
    env.go("C:\\y");
    env.explorer.update(&mut env.visual, Explorer::toggle_compare_panes);
    env.explorer.update(&mut env.visual, |e, cx| e.focus_pane(0, cx));
    env.settle(|env| env.has_label(&format!("Only here: {ARABIC}")));
    env
}

#[gpui_kit::test]
fn compare_panes_marks_the_tiles_that_differ_and_dims_the_same_ones(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = side_by_side(cx);
    assert!(env.has_label(&format!("Only here: {ARABIC}")));
    assert!(env.has_label("Older: b.txt"), "newer in the other pane");
    assert!(!env.has_label("Different: b.txt"));
    assert!(!env.has_label("Newer: a.jpg"), "the same has no pill");
    assert!(!env.has_label("Only here: a.jpg"));
    env.visual.update(|window, _| {
        let pill = window.find_by_label("Older: b.txt");
        assert_eq!(pill.description(), Some("Modified earlier than in the other pane"));
    });
    // Every tile is still there.
    assert_eq!(env.tile_names().len(), 4);
}

/// Bug: nothing told a junction from the folder it leads to, and who empties the one empties the other.
#[gpui_kit::test]
fn a_link_carries_a_sign_on_its_tile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(0);
    let mut way = folder("C:\\links", "way");
    way.attrs |= glint_model::entries::attr::LINK;
    disk.folder("C:\\links", vec![folder("C:\\links", "real"), way]);
    let mut env = env(cx, &disk, plain());
    assert!(!env.has_label("A link to another folder or drive"));
    env.go("C:\\links");
    env.frame();
    assert!(env.has_label("A link to another folder or drive"));
}

#[gpui_kit::test]
fn the_diff_pill_is_at_the_end_in_both_directions(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut env = side_by_side(cx);
        // The language is set once the app is (starting it resets it).
        testing::set_rtl(rtl);
        env.visual.update(TestWindowExt::render_frame);
        // The Arabic file is the fourth tile.
        let pill = env.middle(("file-grid-diff", 3usize));
        let tile = env.middle(("file-grid-tile", 3usize));
        if rtl {
            assert!(pill < tile, "the end is on the left: {pill} against {tile}");
        } else {
            assert!(pill > tile, "the end is on the right: {pill} against {tile}");
        }
        testing::set_rtl(false);
    }
}

#[gpui_kit::test]
fn diff_only_with_nothing_different_says_so_and_a_button_shows_the_identical_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = side_by_side(cx);
    env.explorer.update(&mut env.visual, Explorer::toggle_diff_only);
    env.settle(|env| env.tile_names().len() == 2);
    assert_eq!(env.tile_names().len(), 2, "b.txt and the Arabic file");
    // The left pane goes to a folder that matches the right one.
    env.explorer.update(&mut env.visual, |e, cx| e.focus_pane(1, cx));
    env.go("C:\\twin");
    env.explorer.update(&mut env.visual, |e, cx| e.focus_pane(0, cx));
    env.go("C:\\x");
    // Both have a folder docs, whose size nobody knows.
    let words = no_differences_words(Alike {
        same: 3,
        uncompared: 1,
        left_out: false,
        out_of_reach: false,
    });
    env.settle(|env| env.has_label("No differences found"));
    env.visual.update(|window, _| {
        let note = window.find_by_label(&words.0);
        assert_eq!(note.description(), Some(words.1.as_ref()));
    });
    env.visual
        .update(|window, cx| window.click("file-grid-show-identical", cx));
    env.settle(|env| env.tile_names().len() == 4);
    assert!(!env.has_label("No differences found"));
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.dual_view.diff_only));
}
