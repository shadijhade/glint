//! Tests of Compare files. Not exercised here: the Difftastic install button and the AST switch, which read the
//! Settings tools model, whose fake is private to that module.
#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

use super::MAX_SHOWN_CHARS;
use super::analysis::{
    Analysis, ChangeBlock, Item, Mark, RowFilter, Shaped, byte_row, change_blocks, differing, marks, matching_rows,
    visible_index_of, visible_items,
};
use super::backend::{Backend, BytesWindow, CompareError, Fut, Side, is_picture};
use super::bytes::{BytesPane, First};
use super::dialog::{CompareDialog, View, open_with};
use super::pictures::{PictureMode, PicturesPane, bmp_of, decode, is_sequence, pixel_diff, same_pixels};
use super::text::{TextModel, TextPane};
use crate::kit::prelude::*;
use crate::testing::pictures::{AVIF, gif, gzip, of_every_kind, webp};
use crate::testing::{self, Scratch, has, role_of, settle, window};
use glint_core::filediff::{self, CompareOptions, IgnoreWhitespace, TextCompare, TextEngine};
use glint_model::cut::Cut;
use glint_model::find::Words;
use gpui_kit::base::ScrollbarMode;
use gpui_kit::component::Theme;
use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt};
use gpui_kit::{MouseButton, RenderImage, SvgRenderer, TestAppContext, VisualTestContext, point};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_string).collect()
}

/// `start..end` (written out: clippy takes a one-range array for a mistake).
fn span(start: usize, end: usize) -> Range<usize> {
    Range { start, end }
}

/// A comparison by hand: `rows` by line on each side, and the changed lines.
fn compare_of(rows: &[[Option<u32>; 2]], left: &[u32], right: &[u32]) -> TextCompare {
    TextCompare {
        rows: rows.to_vec(),
        left_changes: left.iter().map(|&l| (l, Vec::new())).collect(),
        right_changes: right.iter().map(|&r| (r, Vec::new())).collect(),
        ..Default::default()
    }
}

fn paired(n: u32) -> Vec<[Option<u32>; 2]> {
    (0..n).map(|i| [Some(i), Some(i)]).collect()
}

/// A fold's label and how far apart the sizes are count in the forms the interface's language has for a count. The
/// sizes carry no separator of their own, since the toolbar sets them apart from the verdict with the language's.
#[test]
fn the_fold_and_the_sizes_count_in_the_languages_forms() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    assert_eq!(super::text::fold_label(18), "18 unchanged lines — click to expand");
    let same = super::bytes::sizes_text(2048, 2048);
    assert!(!same.contains('·') && !same.contains("apart"), "{same}");
    let (fold, lines, sizes, bytes) = speaking(Language::Ar, || {
        (
            super::text::fold_label(2),
            plural(2, "unchanged line"),
            super::bytes::sizes_text(2048, 2050),
            plural(2, "byte"),
        )
    });
    assert!(fold.contains(&lines), "{fold}");
    assert!(sizes.contains(&bytes), "{sizes}");
}

#[test]
fn blocks_group_changed_rows_and_keep_each_sides_lines() {
    // Rows 1-2 changed on both sides; row 5 only on the right, which has a line the left doesn't.
    let mut rows = paired(5);
    rows.push([None, Some(5)]);
    rows.push([Some(5), Some(6)]);
    let compare = compare_of(&rows, &[1, 2], &[1, 2, 5]);
    let blocks = change_blocks(&compare);
    assert_eq!(
        blocks,
        [
            ChangeBlock {
                start_row: 1,
                end_row: 3,
                left_range: (1, 3),
                right_range: (1, 3)
            },
            // Only the right has lines here: the left's range is where they would go in, after its line 4.
            ChangeBlock {
                start_row: 5,
                end_row: 6,
                left_range: (5, 5),
                right_range: (5, 6)
            },
        ]
    );
    let analysis = Analysis::of(compare);
    assert_eq!((analysis.removed, analysis.added), (2, 3));
    assert_eq!(analysis.block_of(0), None);
    assert_eq!(analysis.block_of(2), Some(0));
    assert_eq!(analysis.block_of(5), Some(1));
    assert_eq!(analysis.block_of(99), None);
}

#[test]
fn a_block_at_the_start_with_nothing_before_it_goes_in_at_line_zero() {
    let rows = vec![[None, Some(0)], [Some(0), Some(1)]];
    let blocks = change_blocks(&compare_of(&rows, &[], &[0]));
    assert_eq!(blocks[0].left_range, (0, 0));
    assert_eq!(blocks[0].right_range, (0, 1));
}

#[test]
fn rows_filter_to_all_context_or_diffs_with_folds_keyed_by_their_first_row() {
    // 30 rows, changes at 10 and 25.
    let analysis = Analysis::of(compare_of(&paired(30), &[10, 25], &[10, 25]));
    let none = HashSet::new();
    assert_eq!(visible_items(&analysis, RowFilter::All, &none).len(), 30);
    let diffs = visible_items(&analysis, RowFilter::Diffs, &none);
    assert_eq!(diffs.len(), 2);
    assert!(matches!(
        diffs[0],
        Item::Row {
            row: 10,
            block: Some(0)
        }
    ));
    // Three rows either side of each change; the rest folded.
    let context = visible_items(&analysis, RowFilter::Context, &none);
    let folds: Vec<_> = context
        .iter()
        .filter_map(|item| match item {
            Item::Fold { start, end, count } => Some((*start, *end, *count)),
            Item::Row { .. } => None,
        })
        .collect();
    assert_eq!(folds, [(0, 7, 7), (14, 22, 8)], "{context:?}");
    // Two folds, the seven rows kept around each change, and the one row after the last that isn't worth a fold.
    assert_eq!(context.len(), 2 + 7 + 7 + 1);
    // Opening a fold shows its rows.
    let open: HashSet<usize> = [14].into();
    let opened = visible_items(&analysis, RowFilter::Context, &open);
    assert_eq!(opened.len(), context.len() - 1 + 8);
    assert!(!opened.iter().any(|item| matches!(item, Item::Fold { start: 14, .. })));
    // A single unchanged row between kept ones isn't folded: there is no point.
    let analysis = Analysis::of(compare_of(&paired(12), &[0, 8], &[0, 8]));
    let items = visible_items(&analysis, RowFilter::Context, &none);
    assert!(!items.iter().any(|item| matches!(item, Item::Fold { .. })));
}

#[test]
fn a_row_is_found_in_the_list_whatever_the_filter() {
    let analysis = Analysis::of(compare_of(&paired(30), &[10, 25], &[10, 25]));
    let items = visible_items(&analysis, RowFilter::Diffs, &HashSet::new());
    assert_eq!(visible_index_of(&items, 25), Some(1));
    assert_eq!(visible_index_of(&items, 11), None);
    let context = visible_items(&analysis, RowFilter::Context, &HashSet::new());
    let at = visible_index_of(&context, 10).expect("row 10 is kept");
    assert!(matches!(context[at], Item::Row { row: 10, .. }));
    // A folded row isn't there.
    assert_eq!(visible_index_of(&context, 3), None);
}

#[test]
fn matching_rows_look_at_both_sides_ignoring_case() {
    let compare = TextCompare {
        left: lines("Alpha\nBeta\nGamma"),
        right: lines("alpha\ndelta"),
        rows: vec![[Some(0), Some(0)], [Some(1), Some(1)], [Some(2), None]],
        ..Default::default()
    };
    let rows = |typed| matching_rows(&compare, &Words::new(typed).expect("something is typed"));
    assert_eq!(rows("ALPHA"), [0]);
    assert_eq!(rows("ta"), [1], "beta on the left, delta on the right: one row");
    assert_eq!(rows("gam"), [2]);
    assert_eq!(rows("epsilon"), Vec::<usize>::new());
}

#[test]
fn shaping_spreads_tabs_and_maps_utf16_and_byte_positions_to_drawn_bytes() {
    let shaped = Shaped::new("a\tb");
    assert_eq!(shaped.text, "a   b", "the tab reaches the next stop of four");
    assert_eq!(shaped.offset_from_utf16(0), 0);
    assert_eq!(shaped.offset_from_utf16(1), 1, "before the tab");
    assert_eq!(shaped.offset_from_utf16(2), 4, "after it");
    assert_eq!(shaped.offset_from_utf16(3), 5);
    assert_eq!(shaped.offset_from_utf16(99), 5, "past the end is the end");
    // UTF-16: U+1F600 is two units and four bytes; é one unit and two bytes.
    let shaped = Shaped::new("é\u{1F600}x");
    assert_eq!(shaped.offset_from_utf16(1), 2);
    assert_eq!(shaped.offset_from_utf16(3), 6);
    assert_eq!(shaped.offset_from_byte(6), 6);
    assert_eq!(shaped.offset_from_byte(2), 2);
    // A long line is cut, and a position past the cut is the cut.
    let long = "x".repeat(MAX_SHOWN_CHARS + 500);
    let shaped = Shaped::new(&long);
    assert_eq!(shaped.text.chars().count(), MAX_SHOWN_CHARS + 1);
    assert!(shaped.text.ends_with('…'));
    assert_eq!(
        shaped.offset_from_utf16(u32::try_from(MAX_SHOWN_CHARS + 100).unwrap()),
        MAX_SHOWN_CHARS
    );
    assert_eq!(Shaped::new("").text, "");
}

#[test]
fn marks_put_finds_over_changes_and_never_overlap() {
    let shaped = Shaped::new("let name = world;");
    // The change is "name = world" (units 4 to 16); the find is "= wo" (units 9 to 13), inside it.
    let runs = marks(&shaped, &[[4, 16]], &[span(9, 13)]);
    assert_eq!(
        runs,
        [(4..9, Mark::Change), (9..13, Mark::Find), (13..16, Mark::Change)]
    );
    // Two touching changes are one run; a find alone is a find; nothing is nothing.
    assert_eq!(marks(&shaped, &[[0, 3], [3, 6]], &[]), [(0..6, Mark::Change)]);
    assert_eq!(marks(&shaped, &[], &[span(0, 3)]), [(0..3, Mark::Find)]);
    assert_eq!(marks(&shaped, &[], &[]), Vec::new());
    // An empty or backwards range, or one past the end, draws nothing wrong.
    assert_eq!(marks(&shaped, &[[5, 5], [9, 3]], &[]), Vec::new());
    assert_eq!(marks(&shaped, &[[10, 999]], &[]), [(10..17, Mark::Change)]);
    // Arabic: the second word sits at UTF-16 units 6 to 11, which are bytes 11 to 21.
    let shaped = Shaped::new("تقرير الربع");
    assert_eq!(marks(&shaped, &[[6, 11]], &[]), [(11..21, Mark::Change)]);
}

#[test]
fn a_row_of_bytes_is_hex_and_characters_with_each_bytes_place() {
    let row = byte_row(&[0x48, 0x69, 0x00, 0xFF]);
    assert!(row.cells.starts_with("48 69 00 FF "));
    assert_eq!(row.cell_ranges[1], 3..5);
    assert_eq!(
        row.cells.len(),
        16 * 3 - 1 + 1,
        "16 cells, the gaps, and one more after the eighth"
    );
    assert_eq!(row.chars.cut(..2), "Hi");
    assert_eq!(row.char_ranges.len(), 4);
    assert_eq!(row.chars.chars().count(), 16);
    // A full row has a wider gap after its eighth byte.
    let full = byte_row(&[0u8; 16]);
    assert_eq!(full.cells.cut(23..26), "  0", "the gap between the two halves");
    assert_eq!(
        differing(&[1, 2, 3], &[1, 9]),
        [false, true, true],
        "no byte on the other side differs"
    );
    assert_eq!(differing(&[], &[1]), Vec::<bool>::new());
}

#[test]
fn a_side_is_named_by_its_file() {
    assert_eq!(Side::new("C:\\a\\تقرير.txt").name(), "تقرير.txt");
    assert!(is_picture("C:\\a\\photo.PNG"));
    assert!(!is_picture("C:\\a\\notes.txt"));
    // What Photoshop writes is compared by its bytes, and so is an EPS drawing.
    for (name, as_a_picture) in [
        ("scan.tif", true),
        ("logo.svgz", true),
        ("shot.heic", true),
        ("raw.nef", true),
        ("art.psd", false),
        ("logo.eps", false),
    ] {
        assert_eq!(is_picture(&format!("C:\\a\\{name}")), as_a_picture, "{name}");
    }
}

#[test]
fn every_icon_the_dialog_draws_is_in_the_embedded_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::TriangleAlert,
        IconName::ArrowLeftRight,
        IconName::Binary,
        IconName::CaseSensitive,
        IconName::CircleCheck,
        IconName::ChevronDown,
        IconName::ChevronUp,
        IconName::ChevronLeft,
        IconName::ChevronRight,
        IconName::Download,
        IconName::FileText,
        IconName::Image,
        IconName::Minus,
        IconName::Plus,
        IconName::Search,
        IconName::Sparkles,
        IconName::UnfoldVertical,
        IconName::X,
        IconName::ZoomIn,
        IconName::ZoomOut,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

/// Text files in memory, compared by row (the real comparing is glint-core's, tested there), with a note of
/// what the dialog asked.
#[derive(Default)]
struct Fake {
    files: Mutex<HashMap<String, Vec<u8>>>,
    asked: Mutex<Vec<String>>,
    too_big: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Fake {
    fn with(files: &[(&str, &str)]) -> Arc<Self> {
        let fake = Fake::default();
        for (path, text) in files {
            lock(&fake.files).insert(path.to_string(), text.as_bytes().to_vec());
        }
        Arc::new(fake)
    }

    fn put_bytes(&self, path: &str, bytes: &[u8]) {
        lock(&self.files).insert(path.to_string(), bytes.to_vec());
    }

    /// The bytes of a file the fake holds.
    ///
    /// # Errors
    /// When no file was put at `path`.
    fn read(&self, path: &str) -> Result<Vec<u8>, CompareError> {
        lock(&self.files).get(path).cloned().ok_or_else(|| {
            CompareError::Read(filediff::Error::Open {
                path: path.to_string(),
                error: std::io::Error::other("not found"),
            })
        })
    }

    fn asked(&self) -> Vec<String> {
        lock(&self.asked).clone()
    }
}

fn utf16_len(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(0)
}

impl Backend for Fake {
    fn compare_text(&self, left: &str, right: &str, _: CompareOptions) -> Fut<TextCompare> {
        lock(&self.asked).push(format!("compare {left} {right}"));
        let sides = [self.read(left), self.read(right)];
        let too_big = self.too_big;
        Box::pin(async move {
            let [left_read, right_read] = sides;
            let (left_bytes, right_bytes) = (left_read?, right_read?);
            let mut c = TextCompare {
                engine: Some(TextEngine::Lines),
                elapsed: 3.0,
                ..Default::default()
            };
            if too_big {
                c.too_big = true;
                return Ok(c);
            }
            if left_bytes.contains(&0) || right_bytes.contains(&0) {
                c.binary = true;
                return Ok(c);
            }
            let text = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
            c.left = text(&left_bytes).lines().map(str::to_string).collect();
            c.right = text(&right_bytes).lines().map(str::to_string).collect();
            for i in 0..c.left.len().max(c.right.len()) {
                let at = |len: usize| u32::try_from(i).ok().filter(|_| i < len);
                c.rows.push([at(c.left.len()), at(c.right.len())]);
                let i32_ = u32::try_from(i).unwrap();
                match (c.left.get(i), c.right.get(i)) {
                    (Some(a), Some(b)) if a != b => {
                        let common = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
                        let start = utf16_len(&a.chars().take(common).collect::<String>());
                        let start_b = utf16_len(&b.chars().take(common).collect::<String>());
                        c.left_changes.insert(i32_, vec![[start, utf16_len(a)]]);
                        c.right_changes.insert(i32_, vec![[start_b, utf16_len(b)]]);
                    }
                    (Some(_), None) => {
                        c.left_changes.insert(i32_, Vec::new());
                    }
                    (None, Some(_)) => {
                        c.right_changes.insert(i32_, Vec::new());
                    }
                    _ => {}
                }
            }
            Ok(c)
        })
    }

    fn bytes(&self, left: &str, right: &str, offset: u64, len: u32) -> Fut<BytesWindow> {
        let both = (self.read(left), self.read(right));
        Box::pin(async move {
            let (l, r) = (both.0?, both.1?);
            let cut = |b: &[u8]| {
                let from = usize::try_from(offset).unwrap_or(usize::MAX).min(b.len());
                b[from..(from + len as usize).min(b.len())].to_vec()
            };
            Ok(BytesWindow {
                left_size: l.len() as u64,
                right_size: r.len() as u64,
                left: cut(&l),
                right: cut(&r),
            })
        })
    }

    fn next_difference(&self, left: &str, right: &str, from: u64) -> Fut<Option<u64>> {
        let both = (self.read(left), self.read(right));
        Box::pin(async move {
            let (l, r) = (both.0?, both.1?);
            let end = l.len().max(r.len());
            Ok((usize::try_from(from).unwrap_or(usize::MAX)..end)
                .find(|&i| l.get(i) != r.get(i))
                .map(|i| i as u64))
        })
    }

    fn prev_difference(&self, left: &str, right: &str, before: u64) -> Fut<Option<u64>> {
        let both = (self.read(left), self.read(right));
        Box::pin(async move {
            let (l, r) = (both.0?, both.1?);
            let end = usize::try_from(before).unwrap_or(usize::MAX).min(l.len().max(r.len()));
            // The first differing byte of the last row (of 16) that has one.
            Ok((0..end).rev().find(|&i| l.get(i) != r.get(i)).map(|i| {
                let row = i & !15;
                (row..=i).find(|&k| l.get(k) != r.get(k)).unwrap_or(i) as u64
            }))
        })
    }
}

fn rows_drawn(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(Role::Row)
            .iter()
            .filter(|row| row.label().is_some_and(|l| l.contains('|')))
            .count()
    })
}

fn open_fake(cx: &mut VisualTestContext, fake: &Arc<Fake>, left: Side, right: Side) -> Entity<CompareDialog> {
    let backend: Arc<dyn Backend> = fake.clone();
    let dialog = cx.update(|window, cx| open_with(window, cx, backend, None, left, right));
    cx.run_until_parked();
    dialog
}

/// Opens `a.txt` and `b.txt` of the fake and waits for their rows.
fn open_texts(cx: &mut VisualTestContext, fake: &Arc<Fake>) -> Entity<CompareDialog> {
    let dialog = open_fake(cx, fake, Side::new("C:\\w\\a.txt"), Side::new("C:\\w\\b.txt"));
    settle(cx, "the rows", |cx| has(cx, "Side by side"));
    dialog
}

fn text_pane(cx: &VisualTestContext, dialog: &Entity<CompareDialog>) -> Entity<TextPane> {
    dialog
        .read_with(cx, |d, _| d.text_pane().cloned())
        .expect("the text view")
}

fn model_of(cx: &VisualTestContext, dialog: &Entity<CompareDialog>) -> Entity<TextModel> {
    text_pane(cx, dialog).read_with(cx, |p, _| p.model().clone())
}

fn pair() -> Arc<Fake> {
    Fake::with(&[
        ("C:\\w\\a.txt", "one\ntwo\nthree\n"),
        ("C:\\w\\b.txt", "one\n2\nthree\nfour\n"),
    ])
}

#[gpui_kit::test]
fn rows_are_labelled_and_the_changes_counted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = pair();
    let dialog = open_texts(&mut visual, &fake);
    settle(&mut visual, "the rows", |cx| has(cx, "2 changes −1 +2 lines"));
    // The dialog, its title and the table have names and roles.
    assert!(has(&mut visual, "Compare a.txt and b.txt"));
    assert_eq!(role_of(&mut visual, "Side by side"), Some(Role::Table));
    assert_eq!(role_of(&mut visual, "2 changes −1 +2 lines"), Some(Role::Status));
    visual.update(|window, _| {
        assert!(!window.find_all_by_role(Role::Dialog).is_empty());
        // Every row says its lines on both sides.
        assert_eq!(
            window.try_find_by_label("1: one | 1: one").and_then(|e| e.role()),
            Some(Role::Row)
        );
        assert_eq!(
            window.try_find_by_label("2: two | 2: 2").and_then(|e| e.role()),
            Some(Role::Row)
        );
        assert_eq!(
            window.try_find_by_label(" | 4: four").and_then(|e| e.role()),
            Some(Role::Row)
        );
        // The files' names are groups, and the engine is told.
        assert_eq!(
            window.try_find_by_label("a.txt").and_then(|e| e.role()),
            Some(Role::Group)
        );
    });
    // The first change is the current one.
    assert_eq!(
        text_pane(&visual, &dialog).read_with(&visual, |p, _| p.current_change()),
        Some(0)
    );
    assert!(has(&mut visual, "1 of 2"));
    assert!(has(&mut visual, "Previous change (Alt+Up)") && has(&mut visual, "Next change (Alt+Down)"));
    // glint-core was asked once.
    assert_eq!(fake.asked(), ["compare C:\\w\\a.txt C:\\w\\b.txt"]);
}

#[gpui_kit::test]
fn the_same_text_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::with(&[("C:\\w\\a.txt", "same\n"), ("C:\\w\\b.txt", "same\n")]);
    let _dialog = open_texts(&mut visual, &fake);
    settle(&mut visual, "the verdict", |cx| has(cx, "The same text"));
    assert_eq!(role_of(&mut visual, "The same text"), Some(Role::Status));
    // Nothing to go to: the arrows are off.
    visual.update(|window, _| {
        let next = window.find("compare-next");
        assert_eq!(next.disabled(), Some(true), "no next change in the same text");
    });
}

#[gpui_kit::test]
fn alt_down_and_alt_up_walk_the_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = pair();
    let dialog = open_texts(&mut visual, &fake);
    let pane = text_pane(&visual, &dialog);
    let at = |cx: &VisualTestContext| pane.read_with(cx, |p, _| p.current_change());
    assert_eq!(at(&visual), Some(0));
    visual.update(|window, cx| window.press("alt-down", cx));
    assert_eq!(at(&visual), Some(1));
    assert!(has(&mut visual, "2 of 2"));
    // The last change: Next stops there.
    visual.update(|window, cx| window.press("alt-down", cx));
    assert_eq!(at(&visual), Some(1));
    visual.update(|window, cx| window.press("alt-up", cx));
    assert_eq!(at(&visual), Some(0));
    // The buttons do the same.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("compare-next", cx);
    });
    assert_eq!(at(&visual), Some(1));
}

#[gpui_kit::test]
fn a_click_on_the_minimap_goes_to_the_nearest_change(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let a = (0..40).fold(String::new(), |mut a, i| {
        let _ = writeln!(a, "line {i}");
        a
    });
    let b = a.replace("line 5\n", "LINE 5\n").replace("line 30\n", "LINE 30\n");
    let fake = Fake::with(&[("C:\\w\\a.txt", &a), ("C:\\w\\b.txt", &b)]);
    let dialog = open_texts(&mut visual, &fake);
    let pane = text_pane(&visual, &dialog);
    assert_eq!(pane.read_with(&visual, |p, _| p.current_change()), Some(0));
    // The strip's bounds are measured as it is drawn; the next frame knows them.
    visual.update(TestWindowExt::render_frame);
    visual.update(TestWindowExt::render_frame);
    let bounds = visual.update(|window, _| window.find("compare-minimap").bounds());
    // Near the bottom of the strip: the change at line 30 (row 30 of 40).
    visual.update(|window, cx| {
        window.click_at(
            "compare-minimap",
            point(bounds.size.width / 2., bounds.size.height * 0.8),
            cx,
        );
    });
    assert_eq!(pane.read_with(&visual, |p, _| p.current_change()), Some(1));
    visual.update(|window, cx| {
        window.click_at(
            "compare-minimap",
            point(bounds.size.width / 2., bounds.size.height * 0.1),
            cx,
        );
    });
    assert_eq!(pane.read_with(&visual, |p, _| p.current_change()), Some(0));
}

/// In Arabic they are at the left, and the lines, which read from the left there too, begin beside them.
#[gpui_kit::test]
fn the_minimap_is_beside_the_scrollbar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let a = "a line\n".repeat(400);
    let b = format!("one more\n{a}");
    let fake = Fake::with(&[("C:\\w\\a.txt", &a), ("C:\\w\\b.txt", &b)]);
    let _dialog = open_texts(&mut visual, &fake);
    visual.update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    let mut both = |is_rtl| {
        testing::mirror(&mut visual, is_rtl);
        testing::frames(&mut visual);
        ["compare-table", "compare-minimap"].map(|id| testing::bounds_of(&mut visual, id))
    };
    let [table, minimap] = both(false);
    assert_eq!(table.right(), minimap.left());
    let [table, minimap] = both(true);
    assert_eq!(minimap.right(), table.left());
    let first = ("compare-half", 0_usize);
    assert!(testing::has_id(&mut visual, first));
    let bar = testing::on_scrollbar(table, table.size.height / 2.);
    testing::press_at(&mut visual, bar, 1);
    assert!(!testing::has_id(&mut visual, first), "it scrolled");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn escape_closes_the_comparison(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = pair();
    let _dialog = open_texts(&mut visual, &fake);
    visual.update(|window, cx| {
        // The keyboard starts inside the dialog.
        assert!(window.focused(cx).is_some(), "the keyboard is in the dialog");
        window.press("escape", cx);
    });
    visual.run_until_parked();
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "Escape closes it"));
}

#[gpui_kit::test]
fn the_context_view_folds_what_is_the_same_and_a_click_unfolds_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let a = (0..40).fold(String::new(), |mut a, i| {
        let _ = writeln!(a, "line {i}");
        a
    });
    let b = a.replace("line 5\n", "LINE 5\n").replace("line 30\n", "LINE 30\n");
    let fake = Fake::with(&[("C:\\w\\a.txt", &a), ("C:\\w\\b.txt", &b)]);
    let dialog = open_texts(&mut visual, &fake);
    let pane = text_pane(&visual, &dialog);
    assert_eq!(pane.read_with(&visual, |p, _| p.shown().len()), 40);
    // Context: three rows around each change, the rest folded.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("compare-filter-1", cx);
    });
    visual.update(TestWindowExt::render_frame);
    let shown = pane.read_with(&visual, |p, _| p.shown().to_vec());
    let folds: Vec<usize> = shown
        .iter()
        .filter_map(|i| match i {
            Item::Fold { count, .. } => Some(*count),
            Item::Row { .. } => None,
        })
        .collect();
    assert_eq!(folds, [2, 18, 6], "{shown:?}");
    assert!(has(&mut visual, "18 unchanged lines — click to expand"));
    assert_eq!(
        role_of(&mut visual, "18 unchanged lines — click to expand"),
        Some(Role::Button)
    );
    // Clicking a fold opens it.
    let at = shown
        .iter()
        .position(|i| matches!(i, Item::Fold { count: 18, .. }))
        .expect("the fold");
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("compare-fold", at), cx);
    });
    visual.update(TestWindowExt::render_frame);
    assert_eq!(pane.read_with(&visual, |p, _| p.shown().len()), shown.len() - 1 + 18);
    // Diffs: the changed rows alone; All: back to every row.
    visual.update(|window, cx| window.click("compare-filter-2", cx));
    visual.update(TestWindowExt::render_frame);
    assert_eq!(pane.read_with(&visual, |p, _| p.shown().len()), 2);
    visual.update(|window, cx| window.click("compare-filter-0", cx));
    visual.update(TestWindowExt::render_frame);
    assert_eq!(pane.read_with(&visual, |p, _| p.shown().len()), 40);
    // Bug: the keyboard came to no fold. Tab does, and Enter opens it.
    visual.update(|window, cx| window.click("compare-filter-1", cx));
    visual.update(TestWindowExt::render_frame);
    let before = pane.read_with(&visual, |p, _| p.shown().len());
    let fold = "2 unchanged lines — click to expand, Button";
    for _ in 0..40 {
        if testing::heard(&mut visual) == fold {
            break;
        }
        testing::press(&mut visual, "tab");
    }
    assert_eq!(testing::heard(&mut visual), fold);
    testing::press(&mut visual, "enter");
    visual.update(|window, cx| window.key_up("enter", cx));
    visual.run_until_parked();
    assert_eq!(pane.read_with(&visual, |p, _| p.shown().len()), before - 1 + 2);
    // The row that had the keyboard is gone, and the keyboard is still in the dialog.
    assert_eq!(testing::heard(&mut visual), "Compare a.txt and b.txt, Group");
}

#[gpui_kit::test]
fn ctrl_f_finds_in_both_files_and_enter_steps_through_the_matches(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let a = (0..30).fold(String::new(), |mut a, i| {
        let _ = writeln!(a, "row {i} alpha");
        a
    });
    let b = a.replace("row 20 alpha", "row 20 beta alpha");
    let fake = Fake::with(&[("C:\\w\\a.txt", &a), ("C:\\w\\b.txt", &b)]);
    let dialog = open_texts(&mut visual, &fake);
    let pane = text_pane(&visual, &dialog);
    assert!(!has(&mut visual, "Find in files"));
    visual.update(|window, cx| window.press("ctrl-f", cx));
    visual.run_until_parked();
    assert_eq!(role_of(&mut visual, "Find in files"), Some(Role::Search));
    // The box has the keyboard: typing goes into it.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.input("row 2", cx);
    });
    settle(&mut visual, "the matches", |cx| has(cx, "1 of 11 matching rows"));
    // Enter goes to the first match, then the next; Shift+Enter back.
    visual.update(|window, cx| window.press("enter", cx));
    visual.run_until_parked();
    assert!(has(&mut visual, "1 of 11 matching rows"));
    visual.update(|window, cx| window.press("enter", cx));
    visual.run_until_parked();
    assert!(has(&mut visual, "2 of 11 matching rows"));
    visual.update(|window, cx| window.press("shift-enter", cx));
    visual.run_until_parked();
    assert!(has(&mut visual, "1 of 11 matching rows"));
    // No hit says so.
    visual.update(|window, cx| window.input("zzz", cx));
    settle(&mut visual, "no matches", |cx| has(cx, "No matches"));
    // Escape closes only the bar, and the dialog stays.
    visual.update(|window, cx| window.press("escape", cx));
    visual.run_until_parked();
    assert!(!has(&mut visual, "Find in files"));
    visual.update(|window, cx| {
        assert!(
            window.has_active_dialog(cx),
            "Escape closed the find bar, not the dialog"
        );
    });
    assert!(has(&mut visual, "Side by side"));
    drop(pane);
}

#[gpui_kit::test]
fn going_to_a_match_shows_it_through_a_fold_or_a_filter(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let a = (0..60).fold(String::new(), |mut a, i| {
        let _ = writeln!(a, "line {i}");
        a
    });
    let b = a.replace("line 5\n", "LINE 5\n").replace("line 50\n", "LINE 50\n");
    let fake = Fake::with(&[("C:\\w\\a.txt", &a), ("C:\\w\\b.txt", &b)]);
    let dialog = open_texts(&mut visual, &fake);
    let pane = text_pane(&visual, &dialog);
    let shown_row = |visual: &VisualTestContext, row: usize| {
        pane.read_with(visual, |p, _| {
            p.shown()
                .iter()
                .any(|i| matches!(i, Item::Row { row: at, .. } if *at == row))
        })
    };
    // Context folds the rows far from a change, row 30 among them.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("compare-filter-1", cx);
    });
    visual.update(TestWindowExt::render_frame);
    assert!(!shown_row(&visual, 30), "row 30 is folded");
    // Find it and go to it: the fold opens.
    visual.update(|window, cx| window.press("ctrl-f", cx));
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.input("line 30", cx);
    });
    settle(&mut visual, "the match", |cx| has(cx, "1 of 1 matching row"));
    visual.update(|window, cx| window.press("enter", cx));
    visual.run_until_parked();
    assert!(shown_row(&visual, 30), "the fold did not open");
    // Diffs keeps only the changed rows; going to the match switches back to All.
    visual.update(|window, cx| window.click("compare-filter-2", cx));
    visual.update(TestWindowExt::render_frame);
    assert!(!shown_row(&visual, 30), "row 30 isn't a change");
    visual.update(|window, cx| window.press("enter", cx));
    visual.run_until_parked();
    assert!(shown_row(&visual, 30), "the filter did not open");
    drop(pane);
}

/// The options are rows that go on and off: one kind of spaces at a time, and the code's structure alone, as Difftastic
/// takes everything into account. Its row is there where the structure can be gone by.
#[test]
fn the_options_go_on_and_off() {
    use super::text::{Pick, options_rows};
    let labels = |options, structural| -> Vec<(String, bool)> {
        let rows = options_rows(options, structural).into_iter();
        rows.filter_map(|node| match node {
            crate::components::menus::Node::Item(entry) => Some((entry.label.to_string(), entry.check == Some(true))),
            _ => None,
        })
        .collect()
    };
    let row = |label: &str, on| (label.to_string(), on);
    let plain = CompareOptions::default();
    let ends = Pick::Whitespace(IgnoreWhitespace::Trailing).of(plain, true);
    assert_eq!(
        labels(ends, Some(false)),
        [
            row("By the code's structure", false),
            row("Ignore spaces at the ends of lines", true),
            row("Ignore all spaces", false),
            row("Ignore case differences", false),
        ]
    );
    assert_eq!(labels(plain, None).len(), 3, "Difftastic isn't there");
    let all = Pick::Whitespace(IgnoreWhitespace::All).of(ends, false);
    assert_eq!(all.ignore_whitespace, IgnoreWhitespace::All);
    assert_eq!(Pick::Whitespace(IgnoreWhitespace::All).of(all, false), plain);
    let case = Pick::Case.of(all, false);
    assert!(case.ignore_case && case.ignore_whitespace == IgnoreWhitespace::All);
    assert_eq!(Pick::Structure.of(case, false), plain, "nothing is left out of account");
    assert!(Pick::Structure.of(plain, true).line_mode, "it was on");
}

#[gpui_kit::test]
fn an_option_chosen_in_the_menu_compares_again(cx: &mut TestAppContext) {
    use super::text::Pick;
    use crate::components::menus::{MenuViewEvent, Run};
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = pair();
    let dialog = open_texts(&mut visual, &fake);
    let (model, pane) = (model_of(&visual, &dialog), text_pane(&visual, &dialog));
    let choose = |visual: &mut VisualTestContext, pick: Pick| {
        testing::click(visual, "compare-options");
        let menu = pane.read_with(visual, |pane, _| pane.options_menu().expect("a menu").view().clone());
        let checked = pane.read_with(visual, |pane, cx| pane.options_menu().expect("a menu").checked(cx));
        visual.update(|_, cx| menu.update(cx, |_, cx| cx.emit(MenuViewEvent::Chose(Run::pick(pick)))));
        visual.run_until_parked();
        checked
    };
    assert_eq!(choose(&mut visual, Pick::Whitespace(IgnoreWhitespace::All)), [""; 0]);
    assert_eq!(
        model.read_with(&visual, |m, _| m.options().ignore_whitespace),
        IgnoreWhitespace::All
    );
    assert_eq!(choose(&mut visual, Pick::Case), ["Ignore all spaces"]);
    assert!(model.read_with(&visual, |m, _| m.options().ignore_case));
    settle(&mut visual, "the comparison", |cx| {
        model.read_with(cx, |m, _| !m.running())
    });
}

/// Enter and Escape are the dialog's keys: an open menu has them before it does.
#[gpui_kit::test]
fn the_options_menu_is_driven_by_the_keyboard_inside_the_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = pair();
    let dialog = open_texts(&mut visual, &fake);
    let (model, pane) = (model_of(&visual, &dialog), text_pane(&visual, &dialog));
    let press = |visual: &mut VisualTestContext, key: &str| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        });
        visual.run_until_parked();
    };
    let open = |visual: &VisualTestContext| pane.read_with(visual, |pane, _| pane.options_menu().is_some());
    testing::click(&mut visual, "compare-options");
    assert!(open(&visual));
    press(&mut visual, "escape");
    assert!(!open(&visual), "Escape closed the menu");
    assert!(has(&mut visual, "Compare a.txt and b.txt"), "and left the dialog");
    // The click isn't the press that closed it.
    visual.executor().advance_clock(Duration::from_secs(1));
    testing::click(&mut visual, "compare-options");
    press(&mut visual, "end");
    press(&mut visual, "enter");
    assert!(!open(&visual));
    assert!(
        model.read_with(&visual, |m, _| m.options().ignore_case),
        "Enter chose the last row"
    );
    settle(&mut visual, "the comparison", |cx| {
        model.read_with(cx, |m, _| !m.running())
    });
}

#[gpui_kit::test]
fn a_hundred_thousand_lines_draw_only_the_rows_on_screen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let a = (0..100_000).fold(String::new(), |mut a, i| {
        let _ = writeln!(a, "{i} the quick brown fox jumps over the lazy dog");
        a
    });
    // A change every thousand lines.
    let mut b = String::with_capacity(a.len());
    for (i, line) in a.lines().enumerate() {
        if i % 1000 == 500 {
            let _ = writeln!(b, "{i} changed: the quick brown cat");
        } else {
            b.push_str(line);
            b.push('\n');
        }
    }
    let fake = Fake::with(&[("C:\\w\\a.txt", &a), ("C:\\w\\b.txt", &b)]);
    let started = std::time::Instant::now();
    let dialog = open_texts(&mut visual, &fake);
    settle(&mut visual, "the changes", |cx| has(cx, "100 changes −100 +100 lines"));
    let first_frame = started.elapsed();
    let pane = text_pane(&visual, &dialog);
    assert_eq!(pane.read_with(&visual, |p, _| p.shown().len()), 100_000);
    // A screenful is drawn, not a hundred thousand.
    let drawn = rows_drawn(&mut visual);
    assert!(drawn > 5 && drawn < 120, "{drawn} rows drawn");
    // Next change a hundred times: each is a jump that draws a screenful again.
    let walked = std::time::Instant::now();
    for _ in 0..50 {
        visual.update(|window, cx| window.press("alt-down", cx));
        visual.update(TestWindowExt::render_frame);
    }
    assert_eq!(pane.read_with(&visual, |p, _| p.current_change()), Some(50));
    let drawn = rows_drawn(&mut visual);
    assert!(drawn > 5 && drawn < 120, "{drawn} rows drawn after walking");
    // The row of the current change (line 50,500, which is the 51st change) is on screen.
    assert!(has(
        &mut visual,
        "50501: 50500 the quick brown fox jumps over the lazy dog | 50501: 50500 changed: the quick brown cat"
    ));
    let jumps = walked.elapsed();
    // A frame with nothing new (scrolling redraws the list the same way).
    let still = std::time::Instant::now();
    for _ in 0..20 {
        visual.update(|window, cx| {
            cx.notify(pane.entity_id());
            window.render_frame(cx);
        });
    }
    eprintln!(
        "100,000 lines: first frame {first_frame:?}, 50 jumps {jumps:?}, a redraw {:?}",
        still.elapsed() / 20
    );
}

#[gpui_kit::test]
fn arabic_names_and_lines_and_the_mirrored_chrome_keep_the_files_in_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    testing::set_rtl(true);
    let fake = Fake::with(&[
        ("C:\\w\\تقرير.txt", "السطر الأول\nالسطر الثاني\n"),
        ("C:\\w\\نسخة.txt", "السطر الأول\nسطر آخر\nثالث\n"),
    ]);
    let dialog = open_fake(
        &mut visual,
        &fake,
        Side::new("C:\\w\\تقرير.txt"),
        Side::new("C:\\w\\نسخة.txt"),
    );
    settle(&mut visual, "the rows", |cx| has(cx, "Side by side"));
    // Names appear as the files are called, without the layout-only isolates, in the order given.
    assert_eq!(role_of(&mut visual, "تقرير.txt"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "نسخة.txt"), Some(Role::Group));
    assert!(has(&mut visual, "Compare تقرير.txt and نسخة.txt"));
    assert!(has(&mut visual, "2: السطر الثاني | 2: سطر آخر"));
    assert_eq!(dialog.read_with(&visual, |d, _| d.sides().0.name()), "تقرير.txt");
    // Find in Arabic.
    visual.update(|window, cx| window.press("ctrl-f", cx));
    visual.run_until_parked();
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.input("سطر", cx);
    });
    settle(&mut visual, "the matches", |cx| has(cx, "1 of 2 matching rows"));
    // Swap puts the Arabic names the other way round.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("compare-swap", cx);
    });
    visual.run_until_parked();
    assert_eq!(dialog.read_with(&visual, |d, _| d.sides().0.name()), "نسخة.txt");
    assert!(has(&mut visual, "Compare نسخة.txt and تقرير.txt"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn swap_exchanges_the_sides_and_the_view_buttons_switch_views(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = pair();
    let dialog = open_texts(&mut visual, &fake);
    assert_eq!(dialog.read_with(&visual, |d, _| d.views()), [View::Text, View::Bytes]);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("compare-swap", cx);
    });
    visual.run_until_parked();
    settle(&mut visual, "the swapped rows", |cx| has(cx, "Compare b.txt and a.txt"));
    assert_eq!(dialog.read_with(&visual, |d, _| d.sides().0.path), "C:\\w\\b.txt");
    settle(&mut visual, "the rows", |cx| has(cx, "2: 2 | 2: two"));
    // Bug: Enter did nothing on a button. It presses the one with the keyboard.
    for _ in 0..40 {
        if testing::heard(&mut visual) == "Swap the sides, Button" {
            break;
        }
        testing::press(&mut visual, "tab");
    }
    testing::press(&mut visual, "enter");
    assert_eq!(dialog.read_with(&visual, |d, _| d.sides().0.path), "C:\\w\\a.txt");
    // Bytes, then back to text.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("compare-view-1", cx);
    });
    visual.run_until_parked();
    assert_eq!(dialog.read_with(&visual, |d, _| d.view()), View::Bytes);
    settle(&mut visual, "the bytes", |cx| has(cx, "Bytes side by side"));
    visual.update(|window, cx| window.click("compare-view-0", cx));
    visual.run_until_parked();
    assert_eq!(dialog.read_with(&visual, |d, _| d.view()), View::Text);
}

#[gpui_kit::test]
fn files_that_are_not_text_say_so_and_offer_their_bytes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = pair();
    fake.put_bytes("C:\\w\\a.txt", b"MZ\0\0\x01\x02\x03");
    fake.put_bytes("C:\\w\\b.txt", b"MZ\0\0\x01\x09\x03\x04");
    let dialog = open_fake(&mut visual, &fake, Side::new("C:\\w\\a.txt"), Side::new("C:\\w\\b.txt"));
    settle(&mut visual, "the note", |cx| {
        has(cx, "They aren't text: their bytes can be compared.")
    });
    assert_eq!(
        role_of(&mut visual, "They aren't text: their bytes can be compared."),
        Some(Role::Status)
    );
    assert_eq!(role_of(&mut visual, "Compare their bytes"), Some(Role::Button));
    visual.update(|window, cx| window.click("compare-their-bytes", cx));
    settle(&mut visual, "the bytes", |cx| has(cx, "Bytes side by side"));
    assert_eq!(dialog.read_with(&visual, |d, _| d.view()), View::Bytes);
}

#[gpui_kit::test]
fn files_over_eight_megabytes_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Arc::new(Fake {
        too_big: true,
        ..Default::default()
    });
    fake.put_bytes("C:\\w\\a.log", b"x");
    fake.put_bytes("C:\\w\\b.log", b"y");
    let _dialog = open_fake(&mut visual, &fake, Side::new("C:\\w\\a.log"), Side::new("C:\\w\\b.log"));
    settle(&mut visual, "the note", |cx| {
        has(cx, "Too big to compare as text here (over 8 MB).")
    });
    assert_eq!(role_of(&mut visual, "Compare their bytes"), Some(Role::Button));
}

#[gpui_kit::test]
fn a_comparison_that_fails_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::with(&[("C:\\w\\a.txt", "x")]);
    let _dialog = open_fake(
        &mut visual,
        &fake,
        Side::new("C:\\w\\a.txt"),
        Side::new("C:\\w\\missing.txt"),
    );
    settle(&mut visual, "the error", |cx| {
        has(cx, "Couldn't open “C:\\w\\missing.txt”: not found")
    });
    assert_eq!(
        role_of(&mut visual, "Couldn't open “C:\\w\\missing.txt”: not found"),
        Some(Role::Alert)
    );
}

fn open_bytes(cx: &mut VisualTestContext, fake: &Arc<Fake>) -> (Entity<CompareDialog>, Entity<BytesPane>) {
    let dialog = open_fake(cx, fake, Side::new("C:\\w\\a.bin"), Side::new("C:\\w\\b.bin"));
    cx.update(|window, cx| {
        dialog.update(cx, |d, cx| d.set_view(View::Bytes, window, cx));
    });
    settle(cx, "the bytes", |cx| has(cx, "Bytes side by side"));
    let pane = dialog
        .read_with(cx, |d, _| d.bytes_pane().cloned())
        .expect("the bytes view");
    (dialog, pane)
}

#[gpui_kit::test]
fn the_bytes_view_goes_to_each_difference_in_turn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let mut a = vec![7u8; 5000];
    let mut b = a.clone();
    b[0x20] = 1;
    b[0x25] = 2;
    b[0x1000] = 3;
    a.push(9);
    let fake = Fake::with(&[]);
    fake.put_bytes("C:\\w\\a.bin", &a);
    fake.put_bytes("C:\\w\\b.bin", &b);
    let (dialog, pane) = open_bytes(&mut visual, &fake);
    settle(&mut visual, "the first difference", |cx| {
        pane.read_with(cx, |p, _| p.shown_offset().is_some())
    });
    assert_eq!(pane.read_with(&visual, |p, _| p.first_difference()), First::At(0x20));
    assert_eq!(pane.read_with(&visual, |p, _| p.shown_offset()), Some(0x20));
    assert!(has(&mut visual, "At 0x00000020"));
    // The row of it is drawn, labelled with its offset and both sides' bytes.
    visual.update(|window, cx| {
        window.render_frame(cx);
        let row = window
            .find_all_by_role(Role::Row)
            .into_iter()
            .find(|r| r.label().is_some_and(|l| l.starts_with("00000020:")));
        assert!(row.is_some(), "the row at 0x20 is drawn");
    });
    // Next: the same row has another (0x25), which is not a new row: the next after the row is 0x1000.
    visual.update(|window, cx| window.press("alt-down", cx));
    settle(&mut visual, "the next difference", |cx| {
        pane.read_with(cx, |p, _| p.shown_offset() == Some(0x1000))
    });
    assert!(has(&mut visual, "At 0x00001000"));
    // Past the last difference in the bytes both have: 0x1388 is where a is longer.
    visual.update(|window, cx| window.press("alt-down", cx));
    settle(&mut visual, "the end", |cx| {
        pane.read_with(cx, |p, _| p.shown_offset() == Some(5000))
    });
    // Previous goes back.
    visual.update(|window, cx| window.press("alt-up", cx));
    settle(&mut visual, "back", |cx| {
        pane.read_with(cx, |p, _| p.shown_offset() == Some(0x1000))
    });
    visual.update(|window, cx| window.press("alt-up", cx));
    settle(&mut visual, "back again", |cx| {
        pane.read_with(cx, |p, _| p.shown_offset() == Some(0x20))
    });
    // The first one: Previous is off.
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("compare-bytes-previous").disabled(), Some(true));
    });
    drop(dialog);
}

#[gpui_kit::test]
fn the_bytes_view_says_when_they_are_the_same_and_goes_to_an_offset(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::with(&[]);
    fake.put_bytes("C:\\w\\a.bin", &[1u8; 300]);
    fake.put_bytes("C:\\w\\b.bin", &[1u8; 300]);
    let (_dialog, pane) = open_bytes(&mut visual, &fake);
    settle(&mut visual, "the verdict", |cx| has(cx, "The same, byte for byte"));
    assert_eq!(role_of(&mut visual, "The same, byte for byte"), Some(Role::Status));
    assert_eq!(pane.read_with(&visual, |p, _| p.first_difference()), First::Same);
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("compare-bytes-next").disabled(), Some(true));
    });
    // "Go to": hex with 0x, and a number beyond the end is ignored.
    pane.update_in(&mut visual, |p, window, cx| {
        p.offset.update(cx, |input, cx| input.set_value("0x40", window, cx));
    });
    visual.update(|window, cx| {
        window.render_frame(cx);
        pane.update(cx, |p, cx| p.offset.update(cx, |input, cx| input.focus(window, cx)));
    });
    visual.update(|window, cx| window.press("enter", cx));
    visual.run_until_parked();
    assert_eq!(pane.read_with(&visual, |p, _| p.shown_offset()), Some(0x40));
    pane.update_in(&mut visual, |p, window, cx| {
        p.offset.update(cx, |input, cx| input.set_value("0x9999", window, cx));
    });
    visual.update(|window, cx| window.press("enter", cx));
    visual.run_until_parked();
    assert_eq!(
        pane.read_with(&visual, |p, _| p.shown_offset()),
        Some(0x40),
        "past the end: ignored"
    );
}

/// A BMP of `w` x `h` pixels, every one `bgra`, written to the file `name` in `dir`.
fn write_bmp(dir: &Path, name: &str, w: u32, h: u32, bgra: [u8; 4]) -> String {
    let path = dir.join(name);
    let pixels: Vec<u8> = (0..w * h).flat_map(|_| bgra).collect();
    std::fs::write(&path, bmp_of(w, h, &pixels)).expect("the picture is written");
    path.to_string_lossy().into_owned()
}

#[gpui_kit::test]
fn two_pictures_open_in_the_pictures_view_and_the_pixel_diff_counts_what_differs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("compare-pictures");
    let mut visual = window(cx);
    let first_path = write_bmp(&dir, "a.bmp", 8, 4, [10, 20, 30, 255]);
    let same_path = write_bmp(&dir, "b.bmp", 8, 4, [10, 20, 30, 255]);
    let third_path = write_bmp(&dir, "c.bmp", 8, 4, [200, 20, 30, 255]);
    let fake = Fake::with(&[]);
    let dialog = open_fake(&mut visual, &fake, Side::new(&first_path), Side::new(&same_path));
    assert_eq!(
        dialog.read_with(&visual, |d, _| d.views()),
        [View::Text, View::Pictures, View::Bytes]
    );
    assert_eq!(
        dialog.read_with(&visual, |d, _| d.view()),
        View::Pictures,
        "pictures open as pictures"
    );
    let pane = dialog
        .read_with(&visual, |d, _| d.pictures_pane().cloned())
        .expect("the pictures view");
    settle(&mut visual, "both pictures", |cx| {
        pane.read_with(cx, |p, _| p.dimensions() == [Some((8, 4)); 2])
    });
    assert!(has(&mut visual, "8 × 4 · 8 × 4"));
    // The two sizes are set apart by the separator the language words, not by a " · " written in the code.
    {
        use glint_model::i18n::{Language, speaking};
        let apart = speaking(Language::Pseudo, || {
            crate::i18n::join(&["8 × 4", "8 × 4"], crate::i18n::Separator::Dot)
        });
        assert!(speaking(Language::Pseudo, || has(&mut visual, &apart)), "{apart}");
    }
    assert_eq!(role_of(&mut visual, "Show them"), Some(Role::RadioGroup));
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window
                .find_all_by_label("a.bmp")
                .iter()
                .any(|e| e.role() == Some(Role::Image))
        );
    });
    // The modes.
    for (n, mode) in [
        (1usize, PictureMode::Swipe),
        (2, PictureMode::Onion),
        (0, PictureMode::Side),
    ] {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(format!("compare-picture-mode-{n}"), cx);
        });
        visual.run_until_parked();
        assert_eq!(pane.read_with(&visual, |p, _| p.mode()), mode);
        visual.update(TestWindowExt::render_frame);
    }
    // The same pixels: nothing differs.
    visual.update(|window, cx| window.click("compare-picture-mode-3", cx));
    settle(&mut visual, "the diff", |cx| {
        pane.read_with(cx, |p, _| p.difference().is_some())
    });
    assert_eq!(pane.read_with(&visual, |p, _| p.difference()), Some((0, 32)));
    assert!(has(&mut visual, "Identical pixels"));
    // Zoom.
    visual.update(|window, cx| window.click("compare-zoom-in", cx));
    assert_eq!(pane.read_with(&visual, |p, _| p.zoom), 1.25);
    visual.update(|window, cx| window.click("compare-zoom-reset", cx));
    assert_eq!(pane.read_with(&visual, |p, _| p.zoom), 1.);
    // Pictures that do differ: every pixel of the third is another blue.
    let renderer = visual.update(|_, cx| cx.svg_renderer());
    let (first, third) = (
        decode(&first_path, renderer.clone()).expect("a"),
        decode(&third_path, renderer).expect("c"),
    );
    let (bmp, w, h, changed, total) = pixel_diff(&first, &third, 5).expect("a difference");
    assert_eq!((w, h, changed, total), (8, 4, 32, 32));
    assert_eq!(&bmp[..2], b"BM");
    let (_, _, _, same_changed, same_total) = pixel_diff(&first, &first, 0).expect("a result");
    assert_eq!((same_changed, same_total), (0, 32));
    // Pictures of other sizes compare over the bigger: what only one has differs.
    let small = decode(
        &write_bmp(&dir, "small.bmp", 4, 4, [10, 20, 30, 255]),
        visual.update(|_, cx| cx.svg_renderer()),
    )
    .expect("small");
    let (_, w, h, changed, total) = pixel_diff(&first, &small, 5).expect("a difference");
    assert_eq!((w, h, total), (8, 4, 32));
    assert_eq!(
        changed, 16,
        "the right half of the first picture has nothing across from it"
    );
}

/// A screen reader is told of each side that has no picture, though both say the same.
#[gpui_kit::test]
fn both_sides_say_why_they_show_no_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("compare-no-pictures");
    let mut visual = window(cx);
    let [left, right] = ["a.bmp", "b.bmp"].map(|name| {
        let path = dir.join(name);
        std::fs::write(&path, "no picture").expect("the file is written");
        Side::new(path.to_string_lossy())
    });
    open_fake(&mut visual, &Fake::with(&[]), left, right);
    testing::heard(&mut visual);
    settle(&mut visual, "both reasons", |cx| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_all_by_role(Role::Alert).len() == 2
        })
    });
}

/// The pictures view on two pictures of 8 x 4 pixels, `first` and `second` their colors.
fn two_pictures(cx: &mut VisualTestContext, dir: &Path, first: [u8; 4], second: [u8; 4]) -> Entity<PicturesPane> {
    let sides = [("first.bmp", first), ("second.bmp", second)].map(|(name, bgra)| write_bmp(dir, name, 8, 4, bgra));
    let dialog = open_fake(cx, &Fake::with(&[]), Side::new(&sides[0]), Side::new(&sides[1]));
    let pane = dialog
        .read_with(cx, |d, _| d.pictures_pane().cloned())
        .expect("the pictures view");
    settle(cx, "both pictures", |cx| {
        pane.read_with(cx, |p, _| p.dimensions() == [Some((8, 4)); 2])
    });
    pane
}

/// Drags over `id` with the left button, from a quarter of its width to three quarters.
fn drag_across(cx: &mut VisualTestContext, id: impl Into<ElementId>) {
    let area = testing::by_id(cx, id).bounds();
    let at = |part: f32| point(area.left() + area.size.width * part, area.center().y);
    cx.simulate_mouse_down(at(0.25), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(at(0.75), MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(at(0.75), MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_drag_moves_the_swipes_line_and_side_by_side_the_pictures(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("compare-pictures");
    let mut visual = window(cx);
    let pane = two_pictures(&mut visual, &dir, [10, 20, 30, 255], [200, 20, 30, 255]);
    testing::click(&mut visual, "compare-picture-mode-1");
    drag_across(&mut visual, "compare-picture-blend");
    assert!(has(&mut visual, "Where the swipe is: 75%"));
    assert_eq!(pane.read_with(&visual, |p, _| p.pan), Point::default());
    testing::click(&mut visual, "compare-picture-mode-0");
    drag_across(&mut visual, ("compare-picture", 0usize));
    assert!(pane.read_with(&visual, |p, _| p.pan.x) > px(0.));
}

#[gpui_kit::test]
fn pixels_within_the_tolerance_are_not_called_identical(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("compare-pictures");
    let mut visual = window(cx);
    two_pictures(&mut visual, &dir, [10, 20, 30, 255], [13, 20, 30, 255]);
    testing::click(&mut visual, "compare-picture-mode-3");
    settle(&mut visual, "the diff", |cx| {
        has(cx, "No difference found above the tolerance")
    });
    assert!(!has(&mut visual, "Identical pixels"));
    testing::click(&mut visual, ("compare-tolerance", 0usize));
    settle(&mut visual, "the share that differs", |cx| {
        !has(cx, "No difference found above the tolerance")
    });
    assert!(!has(&mut visual, "Identical pixels"));
}

/// A difference picture worked out again (another mode and back, or another tolerance) lets the one it replaces go
/// of the GPU's atlas.
#[gpui_kit::test]
fn a_replaced_difference_picture_leaves_the_atlas(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("compare-pictures");
    let mut visual = window(cx);
    let first_path = write_bmp(&dir, "atlas-a.bmp", 8, 4, [10, 20, 30, 255]);
    let other_path = write_bmp(&dir, "atlas-c.bmp", 8, 4, [200, 20, 30, 255]);
    let fake = Fake::with(&[]);
    let dialog = open_fake(&mut visual, &fake, Side::new(&first_path), Side::new(&other_path));
    let pane = dialog
        .read_with(&visual, |d, _| d.pictures_pane().cloned())
        .expect("the pictures view");
    settle(&mut visual, "both pictures", |cx| {
        pane.read_with(cx, |p, _| p.dimensions() == [Some((8, 4)); 2])
    });
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("compare-picture-mode-3", cx);
    });
    settle(&mut visual, "the diff", |cx| {
        pane.read_with(cx, |p, _| p.difference().is_some())
    });
    visual.update(TestWindowExt::render_frame);
    let first = pane
        .read_with(&visual, |p, _| p.diff_image())
        .expect("a difference picture");
    assert!(
        visual.update(|window, _| window.has_image_atlas_entry(&first)),
        "drawn, it is in the atlas"
    );
    for n in [0usize, 3] {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(format!("compare-picture-mode-{n}"), cx);
        });
        visual.run_until_parked();
    }
    settle(&mut visual, "the diff worked out again", |cx| {
        pane.read_with(cx, |p, _| {
            p.diff_image().is_some_and(|image| !Arc::ptr_eq(&image, &first))
        })
    });
    visual.update(TestWindowExt::render_frame);
    assert!(
        !visual.update(|window, _| window.has_image_atlas_entry(&first)),
        "the replaced picture is still in the atlas"
    );
}

/// The percentage is of the picture's own pixels, as in the preview: a big picture that fits is less than 100%, and a
/// press goes to actual size and back.
#[gpui_kit::test]
fn the_pictures_percentage_is_of_their_own_pixels_and_a_press_shows_actual_size(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("compare-pictures-actual");
    let mut visual = window(cx);
    let paths = ["big-a.bmp", "big-b.bmp"].map(|name| write_bmp(&dir, name, 4000, 1000, [10, 20, 30, 255]));
    let dialog = open_fake(
        &mut visual,
        &Fake::with(&[]),
        Side::new(&paths[0]),
        Side::new(&paths[1]),
    );
    let pane = dialog
        .read_with(&visual, |d, _| d.pictures_pane().cloned())
        .expect("the pictures view");
    settle(&mut visual, "both pictures", |cx| {
        pane.read_with(cx, |p, _| p.dimensions() == [Some((4000, 1000)); 2])
    });
    // The percentage drawn, and what a press on it says it does.
    let now = |visual: &mut VisualTestContext, press: bool| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            if press {
                window.click("compare-zoom-reset", cx);
            }
            window.render_frame(cx);
        });
        let percent = pane.read_with(visual, |p, _| p.zoom * p.fitted().expect("it is measured") * 100.);
        let actual = has(visual, "Actual size");
        assert_ne!(actual, has(visual, "Reset zoom and pan"));
        (percent, actual)
    };
    let (fits, offers) = now(&mut visual, false);
    assert!(fits < 90. && offers, "{fits}");
    let (percent, offers) = now(&mut visual, true);
    assert!((percent - 100.).abs() < 0.01 && !offers, "{percent}");
    // Each is drawn with as many of the screen's pixels as it has, about the middle of its frame.
    visual.update(|window, _| {
        let drawn = window.find_all("compare-picture-drawn");
        assert_eq!(drawn.len(), 2);
        for (n, drawn) in drawn.iter().enumerate() {
            let (drawn, frame) = (drawn.bounds(), window.find(("compare-picture", n)).bounds());
            let across = f32::from(drawn.size.width) * window.scale_factor();
            assert!((across - 4000.).abs() <= 1., "{across} pixels across");
            assert!(
                (drawn.center().x - frame.center().x).abs() < px(2.),
                "{drawn:?} in {frame:?}"
            );
        }
    });
    assert_eq!(now(&mut visual, true), (fits, true));
    // Swiped, each has the whole width: twice the size, as the width is what holds these back.
    visual.update(|window, cx| window.click("compare-picture-mode-1", cx));
    visual.update(TestWindowExt::render_frame);
    let swiped = pane.read_with(&visual, |p, _| p.fitted().expect("it is measured") * 100.);
    assert!((swiped - 2. * fits).abs() < 0.01, "{fits} and {swiped}");
}

/// Zoomed in, a scroll with no vertical part (a tilt wheel, a touchpad moved sideways) zooms neither in nor out.
#[gpui_kit::test]
fn a_sideways_scroll_leaves_the_pictures_zoom_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("compare-pictures");
    let mut visual = window(cx);
    let first_path = write_bmp(&dir, "tilt-a.bmp", 8, 4, [10, 20, 30, 255]);
    let other_path = write_bmp(&dir, "tilt-b.bmp", 8, 4, [10, 20, 30, 255]);
    let fake = Fake::with(&[]);
    let dialog = open_fake(&mut visual, &fake, Side::new(&first_path), Side::new(&other_path));
    let pane = dialog
        .read_with(&visual, |d, _| d.pictures_pane().cloned())
        .expect("the pictures view");
    settle(&mut visual, "both pictures", |cx| {
        pane.read_with(cx, |p, _| p.dimensions() == [Some((8, 4)); 2])
    });
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("compare-zoom-in", cx);
    });
    assert_eq!(pane.read_with(&visual, |p, _| p.zoom), 1.25);
    for sideways in [px(40.), px(-40.)] {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.scroll(
                ("compare-picture", 0usize),
                ScrollDelta::Pixels(point(sideways, px(0.))),
                cx,
            );
        });
        assert_eq!(pane.read_with(&visual, |p, _| p.zoom), 1.25);
    }
    // A turn of the wheel still zooms.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.scroll(
            ("compare-picture", 0usize),
            ScrollDelta::Pixels(point(px(0.), px(-40.))),
            cx,
        );
    });
    assert!(pane.read_with(&visual, |p, _| p.zoom) < 1.25);
}

#[test]
fn the_pixel_diff_picture_is_a_bmp_gpui_can_read() {
    let bmp = bmp_of(2, 1, &[1, 2, 3, 255, 4, 5, 6, 255]);
    assert_eq!(&bmp[..2], b"BM");
    assert_eq!(bmp.len(), 14 + 108 + 8);
    // Height is stored negative: the rows run top to bottom.
    assert_eq!(i32::from_le_bytes(bmp[22..26].try_into().unwrap()), -1);
    assert_eq!(&bmp[bmp.len() - 8..], &[1, 2, 3, 255, 4, 5, 6, 255]);
}

/// The picture in `bytes` as it is decoded for the comparison, or None when it can't be. The decode runs on a thread of
/// its own so that one that never ends fails the test instead of hanging it.
fn decoded(name: &str, bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let dir = Scratch::new("compare");
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let (sender, receiver) = mpsc::channel();
    let file = path.to_string_lossy().into_owned();
    std::thread::spawn(move || {
        sender.send(decode(&file, SvgRenderer::new(Arc::new(()))).ok()).ok();
    });
    receiver.recv_timeout(Duration::from_secs(60)).expect("the decode ends")
}

/// Bug: two AVIF files that move had "Identical pixels" when their first pictures were alike.
#[test]
fn a_picture_that_moves_is_told_by_the_start_of_its_file() {
    let dir = Scratch::new("sequence");
    let put = |name: &str, bytes: &[u8]| {
        std::fs::write(dir.join(name), bytes).unwrap();
        is_sequence(&dir.join(name).to_string_lossy())
    };
    assert!(put("moves.avif", b"\0\0\0\x20ftypavis\0\0\0\0"));
    for (name, still) in [
        ("still.avif", b"\0\0\0\x20ftypavif".as_slice()),
        ("cut.avif", b"\0\0"),
        ("a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"),
    ] {
        assert!(!put(name, still), "{name}");
    }
}

/// Every type that the comparison takes for a picture by its name is one that it reads.
#[test]
fn a_picture_of_every_kind_taken_for_one_by_its_name_is_decoded() {
    for (kind, file) in of_every_kind(6, 4) {
        let name = format!("picture.{kind}");
        assert!(is_picture(&name), "{name}");
        let image = decoded(&name, &file).unwrap_or_else(|| panic!("{name} decodes"));
        assert_eq!(image.size(0).map(|side| side.0), size(6, 4), "{name}");
    }
    let drawing =
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12"><rect width="12" height="12"/></svg>"#;
    assert!(
        decoded("logo.svgz", &gzip(drawing)).is_some(),
        "a packed drawing is unpacked"
    );
    assert!(decoded("broken.svgz", &[0x1F, 0x8B, 8, 0]).is_none());
}

/// Bug: two photos of an iPhone or a camera's RAW files were compared as bytes.
#[test]
fn a_photo_for_windows_codecs_is_decoded_by_them() {
    let kinds: HashMap<_, _> = of_every_kind(6, 4).into_iter().collect();
    // A camera's RAW file begins as a TIFF does, and Windows reads this one by what is in it.
    let raw = decoded("photo.nef", &kinds["tif"]).expect("Windows reads it");
    let here = decoded("photo.tif", &kinds["tif"]).expect("GPUI reads it");
    assert!(same_pixels(&raw, &here));
    let misnamed = decoded("photo.heic", &kinds["png"]).expect("a PNG by its first bytes");
    assert_eq!(misnamed.size(0).map(|side| side.0), size(6, 4));
    assert!(decoded("broken.heic", b"no photo").is_none());
}

/// An AVIF needs no codec, and some that were saved from the web have another picture's name.
#[test]
fn an_avif_is_decoded_whatever_its_name_says() {
    for name in ["photo.avif", "photo.jpg", "photo.webp"] {
        let image = decoded(name, AVIF).unwrap_or_else(|| panic!("{name} decodes"));
        assert_eq!(image.size(0).map(|side| side.0), size(48, 32), "{name}");
    }
    assert!(decoded("cut.jpg", &AVIF[..200]).is_none());
}

#[test]
fn animations_that_differ_after_their_first_frame_are_not_the_same() {
    // A second frame of one white pixel.
    let white = [0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x4C, 0x01, 0];
    let black = decoded("black.gif", &gif((4, 4), (1, 1), 2, &[])).expect("two black frames decode");
    let other = decoded("white.gif", &gif((4, 4), (1, 1), 1, &white)).expect("a black and a white frame decode");
    assert_eq!((black.frame_count(), other.frame_count()), (2, 2));
    assert_eq!(black.as_bytes(0), other.as_bytes(0));
    assert!(same_pixels(&black, &black));
    assert!(!same_pixels(&black, &other));
}

#[test]
fn an_animation_within_the_cap_keeps_every_frame() {
    let image = decoded("small.gif", &gif((100, 100), (1, 1), 8, &[])).expect("a small animation decodes");
    assert_eq!(image.frame_count(), 8);
    assert_eq!(image.as_bytes(7).map(<[u8]>::len), Some(100 * 100 * 4));
}

#[test]
fn an_animation_past_the_cap_is_kept_as_its_first_frame() {
    // 17 frames of 2048 x 2048 take 272 MiB decoded, past the 256 MiB the frames may take.
    let image = decoded("long.gif", &gif((2048, 2048), (1, 1), 17, &[])).expect("its first frame decodes");
    assert_eq!(image.frame_count(), 1);
}

#[test]
fn a_canvas_too_big_for_one_frame_is_refused() {
    // 9000 x 9000 is 309 MiB a frame, past the cap. 65535 x 65535 would be 16 GiB, from a file of a few dozen bytes.
    assert!(decoded("wide.gif", &gif((9000, 9000), (1, 1), 1, &[])).is_none());
    assert!(decoded("widest.gif", &gif((65535, 65535), (1, 1), 1, &[])).is_none());
}

#[test]
fn a_frame_bigger_than_the_limits_of_a_still_picture_is_refused() {
    // A frame can say it is bigger than its canvas. 11600 x 11600 is 513 MiB, past the 512 MiB a still picture may take.
    assert!(decoded("frame.gif", &gif((1, 1), (11600, 11600), 1, &[])).is_none());
    let image = decoded("smaller.gif", &gif((1, 1), (2000, 2000), 1, &[])).expect("a smaller one decodes");
    assert_eq!(image.frame_count(), 1);
}

#[test]
fn a_broken_block_ends_the_animation_with_the_frames_before_it() {
    // 0x99 starts no GIF block. The decoder gives the same error each time it is asked again.
    let image = decoded("broken.gif", &gif((10, 10), (1, 1), 2, &[0x99])).expect("the frames before it decode");
    assert_eq!(image.frame_count(), 2);
}

#[test]
fn an_animated_webp_is_held_to_the_same_cap() {
    let image = decoded("small.webp", &webp((4, 4), 3)).expect("a small animation decodes");
    assert_eq!(image.frame_count(), 3);
    // WebP's decoder sets no limit of its own. 9000 x 9000 is 309 MiB a frame, and 65536 x 65535 would be 16 GiB.
    assert!(decoded("wide.webp", &webp((9000, 9000), 1)).is_none());
    assert!(decoded("widest.webp", &webp((65536, 65535), 1)).is_none());
}
