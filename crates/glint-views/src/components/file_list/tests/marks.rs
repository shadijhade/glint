//! The list's marks: a label's wash, the note mark after a name, the dots, and the Label, Tags and Comment columns.

use super::super::cells::{chips_fit, describe_marked, first_line, row_marks};
use super::*;
use crate::components::file_grid::labeled_in;
use crate::components::row_facts::{self, MediaCells, fake};
use crate::explorer::tags;
use crate::testing::marks;
use crate::{state, theme};
use glint_model::marks::{Marks, NotMarked, default_labels};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

/// A marks backend that answers once it is let: until then every row's marks are unread.
struct Gate {
    inner: Arc<fake::MarksBackend>,
    open: Arc<Opening>,
}

/// Whether [`Gate`]'s reads may answer, and the reads waiting until they may.
#[derive(Default)]
struct Opening(Mutex<(bool, Vec<Waker>)>);

impl Opening {
    /// Lets every read answer, those waiting and those to come.
    fn open(&self) {
        let waiting = match self.0.lock() {
            Ok(mut state) => {
                state.0 = true;
                std::mem::take(&mut state.1)
            }
            Err(_) => Vec::new(),
        };
        for read in waiting {
            read.wake();
        }
    }
}

impl tags::Backend for Gate {
    fn read(&self, paths: Vec<String>) -> tags::Fut<Vec<Vec<String>>> {
        self.inner.read(paths)
    }

    fn set(&self, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) -> tags::Fut<Vec<(String, NotMarked)>> {
        self.inner.set(paths, add, remove)
    }

    fn read_marks(&self, paths: Vec<String>) -> tags::Fut<Vec<Marks>> {
        let (inner, open) = (self.inner.clone(), self.open.clone());
        Box::pin(async move {
            // The read waits to be woken, not by polling again: the reads of `row_facts::init_with`'s tests run on
            // the test's executor, which a read that wakes itself would keep busy for good.
            std::future::poll_fn(|task| match open.0.lock() {
                Ok(mut state) if !state.0 => {
                    state.1.push(task.waker().clone());
                    Poll::Pending
                }
                _ => Poll::Ready(()),
            })
            .await;
            inner.read_marks(paths).await
        })
    }
}

/// [`open`] with the marks read from a map; the reads wait until the returned gate is opened.
fn open_marked(cx: &mut TestAppContext, disk: &FakeDisk, path: &str, items: &[(&str, Marks)]) -> (Ui, Arc<Opening>) {
    let open_gate = Arc::new(Opening::default());
    let backend: Arc<dyn tags::Backend> = Arc::new(Gate {
        inner: fake::MarksBackend::with(items),
        open: open_gate.clone(),
    });
    let media: Arc<dyn row_facts::MediaSource> = fake::Media::with(vec![]);
    cx.update(|cx| {
        tags::init_with(cx, backend);
        row_facts::init_with(cx, media);
    });
    (open(cx, disk, path), open_gate)
}

fn has(ui: &mut Ui, id: (&'static str, usize)) -> bool {
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
}

/// Whether the list draws a folder in the color of the label Red.
fn has_a_red_folder(ui: &mut Ui) -> bool {
    testing::has_id(&mut ui.visual, labeled_in(theme::label_tone(0x00ef_4444)))
}

/// Row 1 of [`small_disk`] is alpha.txt, 2 is berry.png, 3 is beta.md (by name); row 0 is the folder.
const DOCS: &str = "C:\\x\\docs";
const ALPHA: &str = "C:\\x\\alpha.txt";
const BETA: &str = "C:\\x\\beta.md";
const BERRY: &str = "C:\\x\\berry.png";

#[gpui_kit::test]
fn a_labeled_row_has_a_wash_and_an_unlabeled_or_unread_one_has_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, gate) = open_marked(
        cx,
        &small_disk(),
        "C:\\x",
        &[
            (ALPHA, marks(Some("Red"), &[], None)),
            (BETA, marks(None, &["Work"], None)),
        ],
    );
    // Nothing is read yet: no row has a wash, not even a faint one.
    ui.frame();
    assert!((0..4).all(|i| !has(&mut ui, ("file-row-wash", i))));
    gate.open();
    until(&mut ui, "the wash", |ui| has(ui, ("file-row-wash", 1usize)));
    assert!(!has(&mut ui, ("file-row-wash", 2usize)), "tags alone wash nothing");
    assert!(!has(&mut ui, ("file-row-wash", 0usize)) && !has(&mut ui, ("file-row-wash", 3usize)));
}

#[gpui_kit::test]
fn a_labeled_folder_is_in_its_labels_color_until_the_label_is_taken_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let red = marks(Some("Red"), &[], None);
    let backend = fake::MarksBackend::with(&[(ALPHA, red.clone())]);
    let marks_read: Arc<dyn tags::Backend> = backend.clone();
    cx.update(|cx| {
        tags::init_with(cx, marks_read);
        row_facts::init_with(cx, fake::Media::with(vec![]));
    });
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    until(&mut ui, "the marks", |ui| has(ui, ("file-row-wash", 1usize)));
    assert!(!has_a_red_folder(&mut ui), "a file keeps its kind's color");
    let listed = disk.listed();
    ui.visual.update(|_, cx| backend.change(DOCS, red, cx));
    until(&mut ui, "a red folder", has_a_red_folder);
    ui.visual.update(|_, cx| backend.change(DOCS, Marks::default(), cx));
    until(&mut ui, "an ordinary folder", |ui| !has_a_red_folder(ui));
    assert_eq!(disk.listed(), listed, "nothing was listed again for it");
}

#[gpui_kit::test]
fn a_known_folder_keeps_its_own_picture_with_a_label(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.set_known(vec![explorer::KnownFolder {
        id: glint_model::paths::KnownId::Documents,
        name: "Documents",
        path: DOCS.into(),
    }]);
    let (mut ui, gate) = open_marked(cx, &disk, "C:\\x", &[(DOCS, marks(Some("Red"), &[], None))]);
    let explorer = ui.explorer.clone();
    explorer
        .update(&mut ui.visual, |e, cx| e.init_explorer(Vec::new(), cx))
        .detach();
    until(&mut ui, "the known folder", |ui| {
        explorer.read_with(&ui.visual, |e, _| e.known_id_of(Path::new(DOCS)).is_some())
    });
    explorer.update(&mut ui.visual, |e, cx| {
        e.navigate(Location::parse("C:\\x"), NavOptions::default(), cx);
    });
    gate.open();
    until(&mut ui, "its wash", |ui| has(ui, ("file-row-wash", 0usize)));
    assert!(!has_a_red_folder(&mut ui));
}

/// Issue #140.
#[gpui_kit::test]
fn a_folder_has_the_icon_it_was_given_in_windows_and_its_label_washes_the_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.folder("C:\\x", vec![testing::folder_with_icon("C:\\x", "docs")]);
    testing::give_icon(&disk, DOCS);
    let (mut ui, gate) = open_marked(cx, &disk, "C:\\x", &[(DOCS, marks(Some("Red"), &[], None))]);
    gate.open();
    until(&mut ui, "its icon", |ui| testing::has_given_icon(&mut ui.visual));
    until(&mut ui, "its wash", |ui| has(ui, ("file-row-wash", 0usize)));
    assert!(!has_a_red_folder(&mut ui));
    // It was taken off in Windows meanwhile.
    disk.give_icon(DOCS, None);
    let explorer = ui.explorer.clone();
    explorer.update(&mut ui.visual, Explorer::look_again);
    until(&mut ui, "a red folder", has_a_red_folder);
    assert!(!testing::has_given_icon(&mut ui.visual));
}

/// Yellow on its own light wash is the weakest. The folder without a label is at 2.1 on the light sheet.
#[test]
fn a_folder_in_its_labels_color_stands_out_from_the_wash_of_its_row() {
    for t in [Tokens::light(), Tokens::dark()] {
        let sheet = theme::as_color(t.background);
        for label in default_labels() {
            let looks = row_marks(&marks(Some(&label.name), &[], None), &default_labels());
            let look = looks.label.expect("a label of this PC");
            let washed = sheet.toward(theme::as_color(look.wash), f64::from(look.wash.a));
            let reads = theme::as_color(look.tone).contrast(washed);
            let least = if t.dark { 3.5 } else { 1.65 };
            assert!(reads >= least, "{} at {reads:.2}", label.name);
        }
    }
}

#[gpui_kit::test]
fn a_labeled_row_is_washed_inside_its_line_and_once_selected_shows_the_selection_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, gate) = open_marked(cx, &small_disk(), "C:\\x", &[(ALPHA, marks(Some("Red"), &[], None))]);
    gate.open();
    until(&mut ui, "the wash", |ui| has(ui, ("file-row-wash", 1usize)));
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        let row = window.find(("file-row", 1usize));
        let wash = window.find(("file-row-wash", 1usize));
        // Inside the row's line, with its inset and a pixel of air above and below, as the selection's fill is;
        // it is a child of the line, drawn before the fill that holds the states.
        assert!(wash.path().starts_with(row.path()));
        let (line, fill) = (row.bounds(), wash.bounds());
        assert_eq!(fill.origin.x - line.origin.x, cells::ROW_INSET);
        assert_eq!(fill.origin.y - line.origin.y, px(1.));
        assert_eq!(line.size.width - fill.size.width, cells::ROW_INSET * 2.);
        assert_eq!(line.size.height - fill.size.height, px(2.));
        // Its color is the label's own wash, never the accent.
        let looks = row_marks(&marks(Some("Red"), &[], None), &state::settings(cx).labels);
        let wash = looks.label.map(|label| label.wash);
        assert_eq!(wash, Some(theme::label_wash(0x00ef_4444)));
        let t = theme::tokens(cx);
        assert_ne!(wash, Some(t.primary));
        assert_ne!(wash, Some(t.selected));
    });
    // Selected, the row has the selection's fill alone: the wash, stronger than that tint, would read as the
    // state. The label is still in its column, its pill and the preview.
    ui.click(1);
    assert_eq!(ui.selected(), ["alpha.txt"]);
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(("file-row", 1usize)).selected(), Some(true));
        assert!(window.try_find(("file-row-wash", 1usize)).is_none());
    });
}

#[gpui_kit::test]
fn a_row_with_a_comment_has_the_note_mark_named_comment_and_the_comment_is_what_it_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, gate) = open_marked(
        cx,
        &small_disk(),
        "C:\\x",
        &[(ALPHA, marks(None, &[], Some("first\nsecond")))],
    );
    gate.open();
    until(&mut ui, "the note", |ui| has(ui, ("file-list-note", 1usize)));
    ui.visual.update(|window, _| {
        let note = window.find(("file-list-note", 1usize));
        assert_eq!(note.label(), Some("Comment"));
        assert_eq!(
            note.description(),
            Some("first\nsecond"),
            "the whole comment, lines kept"
        );
    });
    assert!(!has(&mut ui, ("file-list-note", 2usize)));
    assert!(
        !has(&mut ui, ("file-row-wash", 1usize)),
        "a comment alone washes nothing"
    );
}

#[gpui_kit::test]
fn a_016_file_with_the_tags_work_and_red_is_washed_as_red_and_draws_one_dot(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, gate) = open_marked(
        cx,
        &small_disk(),
        "C:\\x",
        &[(ALPHA, marks(None, &["Work", "Red"], None))],
    );
    gate.open();
    until(&mut ui, "the wash", |ui| has(ui, ("file-row-wash", 1usize)));
    ui.visual.update(|window, _| {
        assert_eq!(window.find(("file-list-tags", 1usize)).label(), Some("Tags: Work"));
    });
}

#[gpui_kit::test]
fn the_label_tags_and_comment_columns_say_the_label_the_chips_that_fit_and_the_first_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let twelve: Vec<String> = (1..=12).map(|n| format!("tag{n:02}")).collect();
    let twelve_refs: Vec<&str> = twelve.iter().map(String::as_str).collect();
    let (mut ui, gate) = open_marked(
        cx,
        &small_disk(),
        "C:\\x",
        &[
            (ALPHA, marks(Some("Red"), &[], Some("first\nsecond\nthird"))),
            (BETA, marks(None, &["Ab", "Cd", "Ef"], None)),
            (BERRY, marks(None, &twelve_refs, None)),
        ],
    );
    set_columns(&mut ui, vec![ColumnId::Label, ColumnId::Tags, ColumnId::Comment]);
    gate.open();
    until(&mut ui, "the cells", |ui| has(ui, ("file-list-label", 1usize)));
    let rem = ui.frame_of().box_px / 1.25;
    until(&mut ui, "the chips", |ui| has(ui, ("file-list-tags-cell", 2usize)));
    ui.visual.update(|window, _| {
        assert_eq!(window.find(("file-list-label", 1usize)).label(), Some("Red"));
        let comment = window.find(("file-list-comment", 1usize));
        assert_eq!(comment.label(), Some("first"));
        assert_eq!(comment.description(), Some("first\nsecond\nthird"));
        assert!(
            window.try_find(("file-list-label", 2usize)).is_none(),
            "no label, an empty cell"
        );
        // Three short tags are three chips and nothing more.
        let chips = |row: usize| {
            (0..16)
                .filter(|&n| window.try_find(("file-list-tag-chip", row * 16 + n)).is_some())
                .count()
        };
        assert_eq!(chips(3), 3);
        assert!(window.try_find(("file-list-tag-more", 3usize)).is_none());
        // Twelve are as many as fit, then "+N" for the rest.
        let width = window.find(("file-list-tags-cell", 2usize)).bounds().size.width;
        let fit = chips_fit(&twelve, f32::from(width), rem);
        assert!((1..12).contains(&fit), "{fit}");
        assert_eq!(chips(2), fit);
        let more = format!("+{}", 12 - fit);
        assert_eq!(window.find(("file-list-tag-more", 2usize)).label(), Some(more.as_str()));
        let tags = window.find(("file-list-tags-cell", 2usize));
        assert!(
            tags.label()
                .is_some_and(|label| label.starts_with("Tags: tag01, tag02"))
        );
    });
}

#[test]
fn chips_fit_counts_what_fits_and_leaves_room_for_the_rest() {
    let tags = |n: usize| (1..=n).map(|i| format!("tag{i:02}")).collect::<Vec<_>>();
    assert_eq!(chips_fit(&[], 144., 16.), 0);
    assert_eq!(chips_fit(&tags(1), 144., 16.), 1);
    assert_eq!(chips_fit(&tags(2), 144., 16.), 2);
    let fit = chips_fit(&tags(12), 144., 16.);
    assert!((1..12).contains(&fit), "{fit}");
    assert_eq!(chips_fit(&tags(12), 1., 16.), 1, "at least one, cut by the cell");
    assert_eq!(chips_fit(&tags(12), 10_000., 16.), 12);
    assert_eq!(chips_fit(&tags(40), 10_000., 16.), 16, "never more than the cap");
    assert_eq!(first_line("\n\n  \nsecond\nthird"), "second");
    assert_eq!(first_line("\r\nonly"), "only");
}

#[gpui_kit::test]
fn the_dots_leave_the_names_cell_while_the_tags_column_shows_and_come_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, gate) = open_marked(cx, &small_disk(), "C:\\x", &[(ALPHA, marks(None, &["Work"], None))]);
    gate.open();
    until(&mut ui, "the dots", |ui| has(ui, ("file-list-tags", 1usize)));
    set_columns(&mut ui, vec![ColumnId::Modified, ColumnId::Tags]);
    assert!(!has(&mut ui, ("file-list-tags", 1usize)), "the Tags column says them");
    assert!(has(&mut ui, ("file-list-tags-cell", 1usize)));
    set_columns(&mut ui, vec![ColumnId::Modified]);
    assert!(has(&mut ui, ("file-list-tags", 1usize)));
    assert!(!has(&mut ui, ("file-list-tags-cell", 1usize)));
}

#[gpui_kit::test]
fn a_row_is_described_with_its_label_tags_and_comment_and_nothing_more_without_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, gate) = open_marked(
        cx,
        &small_disk(),
        "C:\\x",
        &[(ALPHA, marks(Some("Red"), &["Work", "Home"], Some("first\nsecond")))],
    );
    gate.open();
    until(&mut ui, "the wash", |ui| has(ui, ("file-row-wash", 1usize)));
    ui.visual.update(|window, _| {
        let said = window
            .find(("file-row", 1usize))
            .description()
            .unwrap_or_default()
            .to_string();
        assert!(
            said.ends_with(", label Red, tags Work and Home, comment: first"),
            "{said}"
        );
        let plain = window
            .find(("file-row", 2usize))
            .description()
            .unwrap_or_default()
            .to_string();
        assert!(
            !plain.contains("label") && !plain.contains("tags") && !plain.contains("comment"),
            "{plain}"
        );
    });
    let txt = file("C:\\x", "a.txt", 1, 0);
    let marked = row_marks(&marks(None, &[], None), &[]);
    let words = describe_marked(&txt, "1 B", "", &MediaCells::default(), Some(&marked));
    assert_eq!(words, "TXT file, 1 B");
}

#[gpui_kit::test]
fn in_a_mirrored_layout_the_note_is_at_the_names_end_the_pill_dot_at_its_start_and_nothing_overlaps(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder("C:\\ملفات", vec![file("C:\\ملفات", "تقرير.txt", 5, 0)]);
    let (mut ui, gate) = open_marked(
        cx,
        &disk,
        "C:\\ملفات",
        &[(
            "C:\\ملفات\\تقرير.txt",
            marks(Some("Red"), &["مهم"], Some("ملاحظة مهمة\nسطر ثان")),
        )],
    );
    set_columns(&mut ui, vec![ColumnId::Label, ColumnId::Tags, ColumnId::Comment]);
    gate.open();
    until(&mut ui, "the cells", |ui| {
        has(ui, ("file-list-note", 0usize)) && has(ui, ("file-list-comment", 0usize))
    });
    let mut places = Vec::new();
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        ui.list.update(&mut ui.visual, |_, cx| cx.notify());
        ui.frame();
        places.push(ui.visual.update(|window, _| {
            let note = window.find(("file-list-note", 0usize)).bounds();
            let label = window.find(("file-list-label", 0usize)).bounds();
            let pill = window.find(("file-list-label-pill", 0usize)).bounds();
            let dot = window.find(("file-list-label-dot", 0usize)).bounds();
            let tags = window.find(("file-list-tags-cell", 0usize)).bounds();
            let comment = window.find(("file-list-comment", 0usize)).bounds();
            let apart = |a: Bounds<Pixels>, b: Bounds<Pixels>| a.right() <= b.left() || b.right() <= a.left();
            let all = [note, label, tags, comment];
            for (n, a) in all.iter().enumerate() {
                for b in &all[n + 1..] {
                    assert!(apart(*a, *b), "{a:?} overlaps {b:?}");
                }
            }
            // The name's column is first in reading order: the note is nearer to the columns than the row's
            // own start, and the dot is at the pill's start.
            (note.center().x < label.center().x, dot.center().x < pill.center().x)
        }));
    }
    testing::set_rtl(false);
    assert_eq!(places[0], (true, true), "left to right");
    assert_eq!(places[1], (false, false), "right to left, all of it mirrored");
}
