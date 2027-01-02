//! The head of a pane: what it says of a folder, and that a chip narrows the list to its kind and back.

use super::band::Pointed;
use super::draw::{Fit, chip_width, split_room};
use super::*;
use crate::components::menus::OpenMenu;
use crate::components::shortened::drawn_instead;
use crate::components::status_bar::summary::{Category, FOLDERS};
use crate::explorer::NavOptions;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::plugins::fake::fake_with_marks;
use crate::testing;
use glint_kit::testing::passes_on;
use glint_model::entries::attr;
use glint_model::paths::RECYCLE_BIN;
use glint_model::style::HeadEffect;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::time::Duration;

/// A folder whose name is longer than any pane is wide.
const LONG: &str = "C:\\A folder with a name that no pane has the room for, however wide somebody makes their window";

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\Work",
        vec![
            folder("C:\\Work", "src"),
            folder("C:\\Work", "docs"),
            file("C:\\Work", "a.png", 1000, 0),
            file("C:\\Work", "b.png", 2000, 0),
            file("C:\\Work", "notes.txt", 24, 0),
        ],
    );
    disk.folder("C:\\Work\\src", Vec::new());
    disk.folder(LONG, Vec::new());
    disk
}

/// An app whose marks are read without core: nothing has any.
fn init(cx: &mut App) {
    testing::init(cx);
    tags_hub::init_with(cx, facts_fake::MarksBackend::with(&[]));
    row_facts::init_with(cx, facts_fake::Media::with(vec![]));
}

/// A window holding the head of pane 0, with `C:\Work` open.
fn open(cx: &mut TestAppContext) -> (Entity<PaneHead>, VisualTestContext) {
    let disk = disk();
    cx.update(|cx| {
        init(cx);
        explorer::init_with(cx, disk.source());
    });
    let (head, visual) = cx.add_window_view(|window, cx| PaneHead::new(0, window, cx));
    let mut visual = visual.clone();
    go(&mut visual, "C:\\Work");
    (head, visual)
}

fn go(visual: &mut VisualTestContext, path: &str) {
    let location = Location::parse(path);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.navigate(location, NavOptions::default(), cx)));
    visual.run_until_parked();
}

/// A folder's facts are set apart by the separator the language words, not by one written in the code, so the
/// pseudo-language marks each joint.
#[test]
fn the_facts_are_set_apart_by_the_languages_separator() {
    use glint_model::file_types::TYPE_GROUPS;
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let kind = |group, count, bytes| Category {
        group,
        count,
        bytes,
        query: String::new(),
    };
    let kinds = [kind(FOLDERS, 2, 0), kind(TYPE_GROUPS.documents, 3, 0)];
    let (said, folders, files) = speaking(Language::Pseudo, || {
        (holds(5, &kinds), plural(2, "folder"), plural(3, "file"))
    });
    assert_eq!(said.as_ref(), format!("[{folders} · {files} ·]"));
}

#[gpui_kit::test]
fn it_names_the_folder_and_counts_what_is_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open(cx);
    let said = visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).cloned()));
    let said = said.expect("a folder has a head");
    assert_eq!(said.title.as_ref(), "Work");
    assert_eq!(said.facts.words.as_ref(), "2 folders · 3 files (3.0 KB)");
    // The kinds, commonest first; two of each of the first two, in the order they came.
    let names: Vec<&str> = said.kinds.iter().map(|kind| kind.group.name).collect();
    assert_eq!(names[..2], ["Folders", "Images"], "{names:?}");
    assert_eq!(said.kinds.iter().map(|kind| kind.count).sum::<usize>(), 5);
}

/// Issue #187: the size of the files alone stood where the folder's would be. Once each folder in it has a size, the whole is
/// said, and until then whose size it is.
#[gpui_kit::test]
fn the_size_of_the_whole_folder_is_said_once_that_of_each_folder_in_it_is_known(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open(cx);
    let mut words = |sizes: Option<&[(&str, u64)]>| {
        visual.update(|_, cx| {
            head.update(cx, |head, cx| {
                let explorer = explorer::explorer(cx);
                let explorer = explorer.read(cx);
                let tab = explorer.active_tab().expect("a tab");
                let run = sizes.map(|sizes| {
                    let sizes = sizes.iter().map(|(name, bytes)| ((*name).to_owned(), *bytes));
                    explorer::SizeRun::measured(sizes.collect(), 1)
                });
                let whole = crate::components::status_bar::summary::weight_of(tab, run.as_ref());
                let kinds = head.head.as_ref().expect("a head").kinds.clone();
                head::facts(tab, &kinds, whole).words
            })
        })
    };
    assert_eq!(words(None).as_ref(), "2 folders · 3 files (3.0 KB)");
    let one = [("src", 1024)];
    assert_eq!(
        words(Some(&one)).as_ref(),
        "2 folders · 3 files (3.0 KB)",
        "one isn't known"
    );
    let both = [("src", 1024), ("docs", 4096)];
    assert_eq!(words(Some(&both)).as_ref(), "2 folders · 3 files · 8.0 KB");
}

#[gpui_kit::test]
fn hidden_items_the_list_leaves_out_are_not_counted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    // A repository: its `.git` is hidden, and with "Show hidden items" off the list shows only the file.
    disk.folder(
        "C:\\Repo",
        vec![
            explorer::fake::hidden("C:\\Repo", ".git"),
            file("C:\\Repo", "a.txt", 10, 0),
        ],
    );
    cx.update(|cx| {
        init(cx);
        explorer::init_with(cx, disk.source());
    });
    let (head, visual) = cx.add_window_view(|window, cx| PaneHead::new(0, window, cx));
    let mut visual = visual.clone();
    go(&mut visual, "C:\\Repo");
    let said = visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).cloned()));
    let said = said.expect("a folder has a head");
    assert_eq!(said.facts.words.as_ref(), "1 file · 10 B");
    assert_eq!(
        said.kinds.iter().map(|kind| kind.count).sum::<usize>(),
        1,
        "{:?}",
        said.kinds
    );
}

#[gpui_kit::test]
fn in_the_recycle_bin_the_size_is_that_of_the_folders_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut old, mut hidden) = (folder(RECYCLE_BIN, "Old"), explorer::fake::hidden(RECYCLE_BIN, ".git"));
    (old.size, hidden.size) = (2048, 5000);
    old.attrs |= attr::RECYCLED;
    let disk = disk();
    disk.folder(RECYCLE_BIN, vec![old, hidden, file(RECYCLE_BIN, "a.txt", 1024, 0)]);
    cx.update(|cx| {
        init(cx);
        explorer::init_with(cx, disk.source());
    });
    let (head, visual) = cx.add_window_view(|window, cx| PaneHead::new(0, window, cx));
    let mut visual = visual.clone();
    go(&mut visual, RECYCLE_BIN);
    let said = visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).cloned()));
    assert_eq!(
        said.expect("the bin has a head").facts.words.as_ref(),
        "1 folder · 1 file · 3.0 KB"
    );
}

#[gpui_kit::test]
fn an_empty_folder_says_so_and_this_pc_and_a_search_have_no_head(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open(cx);
    go(&mut visual, "C:\\Work\\src");
    let said = visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).cloned()));
    assert_eq!(said.expect("a head").facts.words.as_ref(), "Empty");
    // This PC has its own page.
    go(&mut visual, glint_model::paths::THIS_PC);
    assert!(visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).is_none())));
    // A search's results are headed by the search bar.
    go(&mut visual, "C:\\Work");
    visual
        .update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.run_find("png", &explorer::Wider::default(), cx)))
        .detach();
    visual.run_until_parked();
    assert!(visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).is_none())));
}

#[gpui_kit::test]
fn a_chip_shows_only_its_kind_and_pressed_again_everything(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open(cx);
    let filter = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let explorer = explorer::explorer(cx).read(cx);
            explorer.active_tab().map(|tab| tab.filter.clone()).unwrap_or_default()
        })
    };
    // The chips are in the kinds' order: Folders, then Images.
    let press = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(("pane-head-chip", 1usize), cx);
        });
        visual.run_until_parked();
    };
    let label = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("pane-head-chip", 1usize)).label().map(str::to_string)
    });
    assert_eq!(label.as_deref(), Some("Images: 2"));
    press(&mut visual);
    let images = filter(&mut visual);
    assert!(!images.is_empty(), "the kind's filter is in the box");
    let said = visual
        .update(|_, cx| head.update(cx, |head, cx| head.head(cx).cloned()))
        .expect("a head");
    assert_eq!(said.facts.words.as_ref(), "2 of 5 shown");
    assert_eq!(said.filter, images);
    // Again: everything.
    press(&mut visual);
    assert_eq!(filter(&mut visual), "");
}

#[test]
fn only_the_chips_that_fit_are_drawn() {
    // 100 px each, 6 between them; the chip for the rest is 40, or 70 where it stands for them all.
    let drawn = |kinds: usize, room: f32| split_room(&vec![100.; kinds], 40., 70., &[], 6., room);
    let fit = |kinds: usize, rest: bool| Fit {
        kinds,
        rest,
        ..Fit::default()
    };
    assert_eq!(drawn(0, 500.), fit(0, false));
    // Room for all of them, to the pixel: none is left out, so nothing counts the rest.
    assert_eq!(drawn(3, 312.), fit(3, false));
    // A pixel less: the last one's room goes to the chip for the rest.
    assert_eq!(drawn(3, 311.), fit(2, true));
    // That chip takes its room before the others do.
    assert_eq!(drawn(3, 251.), fit(1, true));
    // Too narrow for it beside another: it stands for them all, down to its own width.
    assert_eq!(drawn(3, 145.), fit(0, true));
    assert_eq!(drawn(3, 70.), fit(0, true));
    assert_eq!(drawn(3, 69.), fit(0, false));
    // A commonest kind with less to say than that has the room instead.
    assert_eq!(split_room(&[50., 50.], 40., 70., &[], 6., 69.), fit(1, false));
    // There is nothing else to count where there is one kind.
    assert_eq!(drawn(1, 99.), fit(0, false));
    // Never more than the commonest few, and the rest counted.
    assert_eq!(drawn(12, 10_000.), fit(CHIPS, true));
    assert_eq!(drawn(CHIPS, 10_000.), fit(CHIPS, false));
}

#[test]
fn the_band_is_the_whole_width_and_no_part_is_too_thin_to_see() {
    let kind = |count: usize| Category {
        group: FOLDERS,
        count,
        bytes: 0,
        query: String::new(),
    };
    let parts = shares(&[kind(990), kind(9), kind(1)]);
    assert!((parts.iter().sum::<f32>() - 1.).abs() < 0.001, "{parts:?}");
    assert!(parts.iter().all(|share| *share >= 0.014), "{parts:?}");
    assert!(parts[0] > 0.9);
    assert_eq!(shares(&[]), Vec::<f32>::new());
}

/// What the search box of the active tab holds.
fn filter_of(visual: &mut VisualTestContext) -> String {
    visual.update(|_, cx| {
        let explorer = explorer::explorer(cx).read(cx);
        explorer.active_tab().map(|tab| tab.filter.clone()).unwrap_or_default()
    })
}

/// A window holding the head of pane 0 over a folder of every kind there is: two folders, then one file of each kind.
fn open_every_kind(cx: &mut TestAppContext) -> (Entity<PaneHead>, VisualTestContext) {
    let dir = "C:\\Mixed";
    let disk = FakeDisk::new();
    let names = [
        "a.png", "b.mp4", "c.mp3", "d.zip", "e.pdf", "f.rs", "g.exe", "h.dll", "i.iso", "j.sqlite", "k.ttf", "l.nokind",
    ];
    let mut entries = vec![folder(dir, "one"), folder(dir, "two")];
    entries.extend(names.iter().map(|name| file(dir, name, 1000, 0)));
    disk.folder(dir, entries);
    disk.folder("C:\\Work", vec![file("C:\\Work", "notes.txt", 24, 0)]);
    disk.folder("C:\\Empty", Vec::new());
    cx.update(|cx| {
        init(cx);
        // The line grows to its width as a folder opens: here it has it at once.
        cx.set_reduce_motion(true);
        explorer::init_with(cx, disk.source());
    });
    let (head, visual) = cx.add_window_view(|window, cx| PaneHead::new(0, window, cx));
    let mut visual = visual.clone();
    go(&mut visual, dir);
    testing::frames(&mut visual);
    (head, visual)
}

fn kinds_of(head: &Entity<PaneHead>, visual: &mut VisualTestContext) -> Vec<Category> {
    let said = visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).cloned()));
    said.expect("a head").kinds
}

fn hover(visual: &mut VisualTestContext, id: impl Into<ElementId>) {
    let id = id.into();
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.hover(id, cx);
    });
    visual.run_until_parked();
}

#[gpui_kit::test]
fn a_part_of_the_band_shows_its_kind_alone_and_pressed_again_everything(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open_every_kind(cx);
    let kinds = kinds_of(&head, &mut visual);
    assert_eq!(kinds.len(), 13, "{kinds:?}");
    for (i, kind) in kinds.iter().enumerate() {
        let part = testing::by_id(&mut visual, ("pane-head-part", i));
        let name = kind.group.name;
        // What the pointer finds is taller than the line it sees.
        assert!(part.bounds().size.height >= px(12.), "{name}: {:?}", part.bounds());
        assert!(
            part.label().is_some_and(|said| said.starts_with(name)),
            "{:?}",
            part.label()
        );
        testing::click(&mut visual, ("pane-head-part", i));
        assert_eq!(filter_of(&mut visual), kind.query, "{name}");
        if kind.query.is_empty() {
            // No filter names these: the part says what they are and can't be pressed.
            assert_eq!((name, part.role()), ("Other files", Some(Role::Label)));
            continue;
        }
        assert_eq!(part.role(), Some(Role::Button), "{name}");
        testing::click(&mut visual, ("pane-head-part", i));
        assert_eq!(filter_of(&mut visual), "", "{name}");
    }
}

#[gpui_kit::test]
fn the_band_and_the_chips_answer_the_pointer_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open_every_kind(cx);
    let pointed = |visual: &mut VisualTestContext| head.read_with(visual, |head, _| head.pointed);
    assert_eq!(pointed(&mut visual), None);
    hover(&mut visual, ("pane-head-part", 0usize));
    assert_eq!(pointed(&mut visual), Some(Pointed::Part("Folders")));
    // Straight onto another: whichever of the two is told first, the one under the pointer is what stays.
    hover(&mut visual, ("pane-head-part", 1usize));
    assert_eq!(pointed(&mut visual), Some(Pointed::Part("Images")));
    hover(&mut visual, ("pane-head-chip", 0usize));
    assert_eq!(pointed(&mut visual), Some(Pointed::Chip("Folders")));
    hover(&mut visual, "pane-head-rest");
    assert_eq!(pointed(&mut visual), Some(Pointed::Rest));
    hover(&mut visual, "pane-head-title");
    assert_eq!(pointed(&mut visual), None);
}

#[gpui_kit::test]
fn a_still_pointer_is_on_what_the_next_folder_brings_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open_every_kind(cx);
    let pointed = |visual: &mut VisualTestContext| head.read_with(visual, |head, _| head.pointed);
    // Whether the folder's head comes in with its animations or is there at once.
    for still in [true, false] {
        visual.update(|_, cx| cx.set_reduce_motion(still));
        go(&mut visual, "C:\\Mixed");
        testing::frames(&mut visual);
        hover(&mut visual, ("pane-head-part", 0usize));
        assert_eq!(pointed(&mut visual), Some(Pointed::Part("Folders")), "{still}");
        go(&mut visual, "C:\\Work");
        testing::frames(&mut visual);
        assert_eq!(pointed(&mut visual), Some(Pointed::Part("Code and text")), "{still}");
        // And on nothing where there is no line.
        go(&mut visual, "C:\\Empty");
        testing::frames(&mut visual);
        assert_eq!(pointed(&mut visual), None, "{still}");
    }
}

#[gpui_kit::test]
fn the_kinds_with_no_chip_are_in_a_menu_of_their_own_chip(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open_every_kind(cx);
    let kinds = kinds_of(&head, &mut visual);
    let chips = (0..kinds.len())
        .filter(|&i| testing::has_id(&mut visual, ("pane-head-chip", i)))
        .count();
    assert!(chips > 0 && chips < kinds.len(), "{chips}");
    let rows =
        |visual: &mut VisualTestContext| head.read_with(visual, |head, cx| head.rest.menu().map(|menu| menu.rows(cx)));
    let said = testing::by_id(&mut visual, "pane-head-rest");
    let more = kinds.len() - chips;
    assert!(
        said.label().is_some_and(|said| said.starts_with(&format!("+{more}: "))),
        "{:?}",
        said.label()
    );
    // Every kind is in the head by name: on a chip, or in the menu.
    testing::click(&mut visual, "pane-head-rest");
    let listed = rows(&mut visual).expect("the menu is open");
    let left: Vec<(String, Option<bool>)> = kinds[chips..]
        .iter()
        .map(|kind| (format!("{}: {}", kind.group.name, kind.count), Some(false)))
        .collect();
    assert_eq!(listed, left);
    // It hangs under its chip.
    let chip = testing::bounds_of(&mut visual, "pane-head-rest");
    let at = head.read_with(&visual, |head, _| head.rest.menu().map(OpenMenu::at));
    assert!(
        at.is_some_and(|at| at.y > chip.bottom() && (at.x - chip.right()).abs() < px(1.)),
        "{at:?} {chip:?}"
    );
    // A press on the chip closes it, and that same press doesn't open it again.
    testing::press_at(&mut visual, chip.center(), 1);
    assert_eq!(rows(&mut visual), None);
    // The first row shows its kind alone, and is then the checked one; chosen again, everything is back.
    visual.executor().advance_clock(Duration::from_millis(400));
    for (query, checked) in [(kinds[chips].query.as_str(), false), ("", true)] {
        testing::click(&mut visual, "pane-head-rest");
        assert_eq!(rows(&mut visual).expect("open")[0].1, Some(checked));
        testing::press(&mut visual, "enter");
        assert_eq!(filter_of(&mut visual), query);
        assert_eq!(rows(&mut visual), None);
    }
    // Escape closes it, and is used up by that: the window is not minimized.
    testing::click(&mut visual, "pane-head-rest");
    assert!(!passes_on(&mut visual, "escape"));
    assert_eq!(rows(&mut visual), None);
}

/// Two panes side by side leave little room for the count too, which was cut in the middle of a word or a number.
#[gpui_kit::test]
fn in_a_narrow_pane_the_count_leaves_out_whole_facts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_head, mut visual) = open_every_kind(cx);
    assert_eq!(
        drawn_instead(&mut visual, "pane-head-facts"),
        None,
        "there is room for it"
    );
    let mut drawn: Vec<String> = Vec::new();
    for width in (120..=600u16).rev().step_by(20) {
        visual.simulate_resize(size(px(f32::from(width)), px(600.)));
        testing::frames(&mut visual);
        drawn.extend(drawn_instead(&mut visual, "pane-head-facts"));
    }
    drawn.dedup();
    assert!(
        drawn.starts_with(&["2 folders · 12 files…".into(), "2 folders…".into()]),
        "{drawn:?}"
    );
}

/// Two panes side by side leave the chips little room: one is then the legend of the whole line.
#[gpui_kit::test]
fn in_a_narrow_pane_one_chip_names_every_kind(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open_every_kind(cx);
    let kinds = kinds_of(&head, &mut visual);
    // Narrower and narrower: chips of their own with one for the rest, until that is the only one.
    let one = (200..=900u16).rev().step_by(40).find(|&width| {
        visual.simulate_resize(size(px(f32::from(width)), px(600.)));
        testing::frames(&mut visual);
        assert!(
            testing::has_id(&mut visual, "pane-head-rest"),
            "no chip for the rest at {width}"
        );
        !testing::has_id(&mut visual, ("pane-head-chip", 0usize))
    });
    assert!(one.is_some(), "the commonest kind had a chip however narrow the pane");
    let chip = testing::by_id(&mut visual, "pane-head-rest");
    let said = chip.label().map(str::to_string).unwrap_or_default();
    assert!(said.starts_with("13 kinds: Folders, Images, "), "{said}");
    let wide = visual.update(|window, _| chip_width(&["13 kinds".into()], window));
    let drawn = chip.bounds().size.width;
    // It has room for the dot it shows while one of them is shown alone.
    assert!(
        f32::from(drawn) < wide && f32::from(drawn) > wide - 20.,
        "{drawn:?}, {wide}"
    );
    testing::click(&mut visual, "pane-head-rest");
    let listed = head.read_with(&visual, |head, cx| head.rest.menu().map(|menu| menu.rows(cx)));
    let listed: Vec<String> = listed
        .expect("the menu is open")
        .into_iter()
        .map(|(row, _)| row)
        .collect();
    let every: Vec<String> = kinds
        .iter()
        .map(|kind| format!("{}: {}", kind.group.name, kind.count))
        .collect();
    assert_eq!(listed, every);
}

#[gpui_kit::test]
fn the_band_is_mirrored_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_, mut visual) = open_every_kind(cx);
    let ends = |visual: &mut VisualTestContext| {
        let first = testing::by_id(visual, ("pane-head-part", 0usize)).bounds();
        let last = testing::by_id(visual, ("pane-head-part", 12usize)).bounds();
        (first, last)
    };
    let (first, last) = ends(&mut visual);
    assert!(first.right() < last.left(), "{first:?} {last:?}");
    testing::set_rtl(true);
    visual.update(|window, _| window.refresh());
    let (first, last) = ends(&mut visual);
    testing::set_rtl(false);
    assert!(last.right() < first.left(), "{first:?} {last:?}");
}

/// The chips are the line's legend: they end where it ends, at the left in Arabic.
#[gpui_kit::test]
fn the_chips_end_where_the_line_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_, mut visual) = open_every_kind(cx);
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        visual.update(|window, _| window.refresh());
        let line = testing::by_id(&mut visual, ("pane-head-part", 12usize)).bounds();
        let rest = testing::bounds_of(&mut visual, "pane-head-rest");
        testing::set_rtl(false);
        let apart = if rtl {
            rest.left() - line.left()
        } else {
            line.right() - rest.right()
        };
        assert!(apart.abs() <= px(1.), "rtl {rtl}: {rest:?} over {line:?}");
    }
}

use super::lenses::Lens;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Folders for the buttons: no pictures, three, twenty, five, and one with a history.
fn photo_disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder("C:\\Empty", Vec::new());
    let pictures = |dir: &str, n: usize| {
        (0..n)
            .map(|i| file(dir, &format!("p{i}.jpg"), 1000, 0))
            .collect::<Vec<_>>()
    };
    disk.folder("C:\\Three", pictures("C:\\Three", 3));
    disk.folder("C:\\Twenty", pictures("C:\\Twenty", 20));
    disk.folder("C:\\Trip", pictures("C:\\Trip", 5));
    disk.folder(
        "C:\\Repo",
        vec![file("C:\\Repo", "main.rs", 10, 0), folder("C:\\Repo", "src")],
    );
    disk.folder("C:\\Docs", vec![file("C:\\Docs", "a.txt", 10, 0)]);
    disk
}

/// How many times each probe was asked.
#[derive(Clone, Default)]
struct Asked {
    history: Arc<AtomicUsize>,
}

/// Probes that say "C:\Repo" has a history, and count the asks.
fn answer(asked: &Asked) -> Probes {
    let history = asked.history.clone();
    Probes {
        history: Arc::new(move |folder| {
            history.fetch_add(1, Ordering::SeqCst);
            folder == Location::parse("C:\\Repo")
        }),
        ..Probes::quiet()
    }
}

fn open_photos(cx: &mut TestAppContext) -> (Entity<PaneHead>, VisualTestContext, Asked) {
    let disk = photo_disk();
    cx.update(|cx| {
        init(cx);
        explorer::init_with(cx, disk.source());
    });
    let (head, visual) = cx.add_window_view(|window, cx| PaneHead::new(0, window, cx));
    let asked = Asked::default();
    let mut visual = visual.clone();
    visual.update(|_, cx| head.update(cx, |head, _| head.probes = answer(&asked)));
    (head, visual, asked)
}

/// The buttons the head draws now, in order.
fn lenses_of(head: &Entity<PaneHead>, visual: &mut VisualTestContext) -> Vec<Lens> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        head.update(cx, |head, cx| {
            let said = head.head(cx).cloned().expect("a head");
            head.lenses_now(&said, cx).into_iter().map(|(lens, _)| lens).collect()
        })
    })
}

/// Whether the pill of `lens` is on screen.
fn drawn(visual: &mut VisualTestContext, lens: Lens) -> bool {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find((lens.id(), 0usize)).is_some()
    })
}

#[gpui_kit::test]
fn an_empty_folder_and_a_few_pictures_have_no_smart_buttons(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual, _) = open_photos(cx);
    for folder in ["C:\\Empty", "C:\\Three", "C:\\Docs"] {
        go(&mut visual, folder);
        assert!(lenses_of(&head, &mut visual).is_empty(), "{folder}");
        assert!(!drawn(&mut visual, Lens::History), "{folder}");
    }
}

#[gpui_kit::test]
fn a_folder_with_a_history_offers_it_once_known_and_not_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual, asked) = open_photos(cx);
    go(&mut visual, "C:\\Repo");
    assert_eq!(lenses_of(&head, &mut visual), [Lens::History]);
    // Not known (as in the frames before the answer comes from the background): not shown, and not drawn.
    visual.update(|_, cx| head.update(cx, |head, _| head.history.clear()));
    assert!(lenses_of(&head, &mut visual).is_empty(), "not known yet: not shown");
    assert!(!drawn(&mut visual, Lens::History));
    visual.update(|_, cx| {
        head.update(cx, |head, cx| {
            head.stale.head = true;
            head.refresh(cx);
            head.ask(cx);
        });
    });
    visual.run_until_parked();
    assert_eq!(lenses_of(&head, &mut visual), [Lens::History]);
    assert!(drawn(&mut visual, Lens::History));
    // Coming back soon doesn't ask again.
    go(&mut visual, "C:\\Docs");
    go(&mut visual, "C:\\Repo");
    assert_eq!(
        asked.history.load(Ordering::SeqCst),
        3,
        "C:\\Repo (twice: its answer was dropped by the test), the other folder once; coming back asks nothing"
    );
    assert_eq!(lenses_of(&head, &mut visual), [Lens::History]);
}

#[gpui_kit::test]
fn a_panel_that_is_open_keeps_its_pill_lit(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual, _) = open_photos(cx);
    go(&mut visual, "C:\\Docs");
    assert_eq!(
        lenses_of(&head, &mut visual),
        Vec::<crate::components::pane_head::lenses::Lens>::new()
    );
    let tab = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    visual.update(|_, cx| {
        use crate::components::time_machine::{self, Source};
        time_machine::init_with(cx, Source::none());
        time_machine::set(cx, tab, true);
    });
    visual.run_until_parked();
    assert_eq!(lenses_of(&head, &mut visual), [Lens::History]);
    assert!(drawn(&mut visual, Lens::History));
    // Pressing the lit pill closes the panel, and with nothing to show the pill goes.
    visual.update(|window, cx| window.click((Lens::History.id(), 0usize), cx));
    visual.run_until_parked();
    assert!(!visual.update(|_, cx| crate::components::time_machine::shows(cx, tab)));
    assert_eq!(
        lenses_of(&head, &mut visual),
        Vec::<crate::components::pane_head::lenses::Lens>::new()
    );
}

/// Two panes beside a preview leave a head little room: the button gives way before it would run out of it.
#[gpui_kit::test]
fn in_a_narrow_pane_a_smart_button_loses_its_word_then_goes_and_never_leaves_the_head(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual, _) = open_photos(cx);
    go(&mut visual, "C:\\Repo");
    assert_eq!(lenses_of(&head, &mut visual), [Lens::History]);
    let pill = |visual: &mut VisualTestContext| {
        testing::frames(visual);
        visual.update(|window, cx| {
            window.render_frame(cx);
            let head = window.find(("pane-head", 0usize)).bounds();
            window
                .try_find((Lens::History.id(), 0usize))
                .map(|pill| (pill.bounds(), head))
        })
    };
    let (whole, _) = pill(&mut visual).expect("a wide pane shows it");
    let (mut icon, mut gone) = (false, false);
    for width in (160..=700u16).rev().step_by(20) {
        visual.simulate_resize(size(px(f32::from(width)), px(600.)));
        match pill(&mut visual) {
            Some((pill, head)) => {
                assert!(
                    pill.left() >= head.left() && pill.right() <= head.right(),
                    "at {width}: {pill:?} in {head:?}"
                );
                assert!(
                    !gone,
                    "at {width}: left out of a wider pane, it is not back in a narrower one"
                );
                icon |= pill.size.width < whole.size.width;
            }
            None => gone = true,
        }
    }
    assert!(icon, "its icon alone, where its word had no room");
    assert!(gone, "and not drawn where not even that had");
    // Wide again, it is whole again.
    visual.simulate_resize(size(px(900.), px(600.)));
    let (again, _) = pill(&mut visual).expect("it is back");
    assert_eq!(again.size.width, whole.size.width);
}

/// What stands at the head's end is made for the width the head has in the frame that draws it. A pane made
/// narrower at once (another opens beside it) shows no frame of the chips it had room for before, and a button
/// never one frame out of its pane. (A head too narrow for an end at all gives it up, and has it back, a frame
/// later: it goes by its own width as last drawn. Where the end is there it is right for the width it has.)
#[gpui_kit::test]
fn the_heads_end_is_right_in_the_first_frame_of_a_new_width(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // What the frame on screen shows, without drawing another.
    let shown = |visual: &mut VisualTestContext| {
        visual.update(|window, _| {
            let chips = (0..CHIPS)
                .filter(|&chip| window.try_find(("pane-head-chip", chip)).is_some())
                .count();
            let rest = window
                .try_find("pane-head-rest")
                .and_then(|rest| rest.label().map(str::to_string));
            let pill = window.try_find((Lens::History.id(), 0usize)).map(|pill| pill.bounds());
            let end = window.try_find("pane-head-end").map(|end| end.bounds());
            (chips, rest, pill, end)
        })
    };
    {
        let (_head, mut visual) = open_every_kind(cx);
        let mut before = shown(&mut visual);
        let mut changes = 0;
        for width in [520u16, 340, 760, 900] {
            // The resize draws one frame.
            visual.simulate_resize(size(px(f32::from(width)), px(600.)));
            let first = shown(&mut visual);
            testing::frames(&mut visual);
            let settled = shown(&mut visual);
            assert!(settled.3.is_some(), "at {width}: the head has an end");
            assert_eq!(first, settled, "at {width}");
            changes += usize::from((settled.0, &settled.1) != (before.0, &before.1));
            before = settled;
        }
        assert!(changes >= 3, "the widths ask for different chips: {changes}");
    }
    let (head, mut visual, _) = open_photos(cx);
    go(&mut visual, "C:\\Repo");
    assert_eq!(lenses_of(&head, &mut visual), [Lens::History]);
    testing::frames(&mut visual);
    let (.., whole, _) = shown(&mut visual);
    let whole = whole.expect("a wide pane shows the button");
    let mut seen = [false; 3];
    for width in [330u16, 900, 200, 900, 160, 900] {
        visual.simulate_resize(size(px(f32::from(width)), px(600.)));
        let first = shown(&mut visual);
        testing::frames(&mut visual);
        let settled = shown(&mut visual);
        match (first.3, settled.3) {
            (Some(_), Some(_)) => assert_eq!(first, settled, "at {width}"),
            (_, None) => assert_eq!(first.2, None, "at {width}: no button in a head too narrow for one"),
            (None, Some(_)) => {}
        }
        let (.., pill, end) = first;
        if let Some(pill) = pill {
            let end = end.expect("the button is in the end");
            assert!(
                pill.left() >= end.left() && pill.right() <= end.right() && pill.size.height <= end.size.height,
                "at {width}: {pill:?} in {end:?}"
            );
        }
        seen[pill.map_or(2, |pill| usize::from(pill.size.width < whole.size.width))] = true;
    }
    assert_eq!(seen, [true; 3], "whole, its icon alone, and gone");
}

#[gpui_kit::test]
fn an_arrival_is_a_different_place_not_a_refresh_or_a_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual, _) = open_photos(cx);
    let arrivals = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            head.update(cx, |head, _| head.arrivals)
        })
    };
    go(&mut visual, "C:\\Twenty");
    let first = arrivals(&mut visual);
    // A filter changes the explorer but not the place.
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.set_filter("p1", None, cx)));
    visual.run_until_parked();
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.set_filter("", None, cx)));
    visual.run_until_parked();
    assert_eq!(arrivals(&mut visual), first, "a filter is not an arrival");
    // A search hides the head; closing it comes back to the same place without arriving again.
    visual
        .update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.run_find("p1", &explorer::Wider::default(), cx)))
        .detach();
    visual.run_until_parked();
    assert!(visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).is_none())));
    let tab = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.clear_find_in(tab, cx)));
    visual.run_until_parked();
    assert_eq!(arrivals(&mut visual), first, "back from a search is the same place");
    // Another tab on the folder draws the same head: the name does not come to its place a second time.
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.new_tab(None, cx)));
    visual.run_until_parked();
    assert_ne!(
        visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id()),
        tab
    );
    assert_eq!(
        arrivals(&mut visual),
        first,
        "a tab on the same folder is the same place"
    );
    go(&mut visual, "C:\\Three");
    assert_eq!(arrivals(&mut visual), first + 1);
    // Back to the first tab, which shows another folder.
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.close_tab(None, cx)));
    visual.run_until_parked();
    assert_eq!(arrivals(&mut visual), first + 2);
}

#[gpui_kit::test]
fn the_chips_are_there_on_the_first_frame_and_the_buttons_are_mirrored(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual, _) = open_photos(cx);
    go(&mut visual, "C:\\Repo");
    // Before anything has been measured the chips already show (the room is the window's, and what doesn't fit
    // wraps out of sight): one frame, and the first chip is there.
    let chip = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(("pane-head-chip", 0usize)).is_some()
    });
    assert!(chip, "no pop-in of the chips on the first frame");
    // Mirrored: the buttons come first (at the start of the row, which is the left), and the name after the picture.
    testing::set_rtl(true);
    visual.update(|_, cx| head.update(cx, |_, cx| cx.notify()));
    let (pill, title) = visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find((Lens::History.id(), 0usize)).bounds(),
            window.find("pane-head-title").bounds(),
        )
    });
    testing::set_rtl(false);
    assert!(
        pill.center().x < title.center().x,
        "in a mirrored head the buttons are on the left: {pill:?} vs {title:?}"
    );
}

use crate::components::file_grid::labeled_in;
use crate::components::row_facts::{self, fake as facts_fake};
use crate::explorer::tags::{self as tags_hub, TagsChanged};
use glint_core::marks::MarkedIn;
use glint_model::marks::Label;
use std::sync::Mutex;

fn label(name: &str, color: u32, was: &[&str]) -> Label {
    Label {
        name: name.to_string(),
        color,
        was: was.iter().map(ToString::to_string).collect(),
    }
}

fn marked(label: Option<&str>, tags: &[&str]) -> Marks {
    Marks {
        label: label.map(String::from),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment: None,
    }
}

fn item(name: &str, label: Option<&str>, tags: &[&str]) -> MarkedIn {
    MarkedIn {
        name: name.to_string(),
        label: label.map(String::from),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment: false,
    }
}

/// What a fake index and a fake drive say, and how often they were asked.
#[derive(Clone, Default)]
struct World {
    /// None: the index doesn't know the folder.
    index: Arc<Mutex<Option<Vec<MarkedIn>>>>,
    index_asks: Arc<AtomicUsize>,
    /// Never answers.
    silent: Arc<Mutex<bool>>,
    beside: Arc<AtomicUsize>,
    beside_asks: Arc<AtomicUsize>,
    moved: Arc<AtomicUsize>,
    changed: Arc<AtomicUsize>,
}

impl World {
    fn probes(&self) -> Probes {
        let (index, asks, silent) = (self.index.clone(), self.index_asks.clone(), self.silent.clone());
        let (beside, beside_asks, moved) = (self.beside.clone(), self.beside_asks.clone(), self.moved.clone());
        Probes {
            marks_in: Arc::new(move |_| {
                asks.fetch_add(1, Ordering::SeqCst);
                let (answer, silent) = (
                    index.lock().map(|i| i.clone()).unwrap_or_default(),
                    silent.lock().is_ok_and(|s| *s),
                );
                Box::pin(async move {
                    if silent {
                        std::future::pending::<()>().await;
                    }
                    Ok(answer)
                })
            }),
            beside: Arc::new(move |_| {
                beside_asks.fetch_add(1, Ordering::SeqCst);
                let n = beside.load(Ordering::SeqCst) as u64;
                Box::pin(async move { Ok(n) })
            }),
            move_in: Arc::new(move |_| {
                let n = moved.fetch_add(1, Ordering::SeqCst) as u64 + 12;
                Box::pin(async move { Ok(n) })
            }),
            ..Probes::quiet()
        }
    }
}

/// `C:\Work` with `n` files named f0000.txt.., the marks backend knowing `marks`, and a head on the fake index. There is
/// an empty folder on another computer to go to.
fn open_marks(
    cx: &mut TestAppContext,
    n: usize,
    marks: &[(&str, Marks)],
    world: &World,
) -> (Entity<PaneHead>, VisualTestContext, Arc<facts_fake::MarksBackend>) {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\Work",
        (0..n)
            .map(|i| file("C:\\Work", &format!("f{i:04}.txt"), 10, 0))
            .collect(),
    );
    disk.folder("\\\\nas\\media", Vec::new());
    let backend = facts_fake::MarksBackend::with(marks);
    cx.executor().allow_parking();
    cx.update(|cx| {
        testing::init(cx);
        let dyn_backend: Arc<dyn tags_hub::Backend> = backend.clone();
        tags_hub::init_with(cx, dyn_backend);
        row_facts::init_with(cx, facts_fake::Media::with(vec![]));
        explorer::init_with(cx, disk.source());
    });
    let (mut visual, head) = testing::open_window(cx, |window, cx| cx.new(|cx| PaneHead::new(0, window, cx)));
    visual.update(|_, cx| head.update(cx, |head, _| head.probes = world.probes()));
    go(&mut visual, "C:\\Work");
    (head, visual, backend)
}

fn chips_of(head: &Entity<PaneHead>, visual: &mut VisualTestContext) -> Vec<(String, usize)> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        head.update(cx, |head, cx| {
            head.head(cx)
                .map(|h| h.labels.iter().map(|l| (l.name.clone(), l.count)).collect())
                .unwrap_or_default()
        })
    })
}

/// Waits (the fakes answer on other threads) until the chips are `want`.
fn wait_for_chips(head: &Entity<PaneHead>, visual: &mut VisualTestContext, want: &[(&str, usize)]) {
    let want: Vec<(String, usize)> = want.iter().map(|(n, c)| (n.to_string(), *c)).collect();
    testing::settle(visual, &format!("the chips {want:?}"), |visual| {
        chips_of(head, visual) == want
    });
}

fn set_labels(visual: &mut VisualTestContext, labels: Vec<Label>) {
    visual.update(|_, cx| state::update(cx, |s| s.labels = labels));
}

/// How many marks were read from files in `C:\Work`, without those of the folder itself.
fn rows_read(backend: &facts_fake::MarksBackend) -> usize {
    let read = backend.calls().concat();
    read.iter().filter(|path| path.starts_with("C:\\Work\\")).count()
}

fn quiet_for(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    std::thread::sleep(Duration::from_millis(30));
    visual.run_until_parked();
}

#[gpui_kit::test]
fn the_index_s_answer_gives_a_chip_a_label_in_the_settings_order_after_the_kinds_and_no_row_is_read(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let world = World::default();
    let items: Vec<MarkedIn> = ["Pending", "Important", "Pending", "Important", "Important", "Important"]
        .iter()
        .enumerate()
        .map(|(i, l)| item(&format!("f{i:04}.txt"), Some(l), &[]))
        .collect();
    *world.index.lock().unwrap() = Some(items);
    let (head, mut visual, backend) = open_marks(cx, 3, &[], &world);
    set_labels(
        &mut visual,
        vec![label("Important", 0x003b_82f6, &[]), label("Pending", 0x00ea_b308, &[])],
    );
    wait_for_chips(&head, &mut visual, &[("Important", 4), ("Pending", 2)]);
    let (said, label0, kind0) = visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find(("pane-head-label", 1usize)).label().map(str::to_string),
            window.find(("pane-head-label", 0usize)).bounds(),
            window.find(("pane-head-chip", 0usize)).bounds(),
        )
    });
    assert_eq!(said.as_deref(), Some("Label Pending: 2"));
    assert!(label0.center().x > kind0.center().x, "labels come after the kinds");
    assert_eq!(rows_read(&backend), 0, "ask_all is never asked");
}

#[gpui_kit::test]
fn without_the_index_a_small_folder_is_counted_from_its_rows_and_a_big_one_is_not_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = World::default();
    let red = marked(Some("Red"), &[]);
    let (head, mut visual, backend) = open_marks(
        cx,
        100,
        &[
            ("C:\\Work\\f0001.txt", red.clone()),
            ("C:\\Work\\f0002.txt", red.clone()),
            ("C:\\Work\\f0003.txt", marked(None, &["Blue"])),
        ],
        &world,
    );
    wait_for_chips(&head, &mut visual, &[("Red", 2), ("Blue", 1)]);
    assert!(rows_read(&backend) >= 100);
    // Over 5,000 items: nothing is asked and nothing is drawn.
    let world = World::default();
    let (head, mut visual, backend) = open_marks(cx, 5_001, &[("C:\\Work\\f0001.txt", red)], &world);
    quiet_for(&mut visual);
    assert_eq!(rows_read(&backend), 0);
    assert_eq!(chips_of(&head, &mut visual), Vec::<(String, usize)>::new());
    assert!(!visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(("pane-head-label", 0usize)).is_some()
    }));
}

#[gpui_kit::test]
fn until_an_answer_is_in_no_label_chip_is_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = World::default();
    *world.silent.lock().unwrap() = true;
    *world.index.lock().unwrap() = Some(vec![item("f0000.txt", Some("Red"), &[])]);
    let (head, mut visual, backend) = open_marks(cx, 3, &[], &world);
    quiet_for(&mut visual);
    assert_eq!(chips_of(&head, &mut visual), Vec::<(String, usize)>::new());
    assert!(!visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(("pane-head-label", 0usize)).is_some()
    }));
    assert_eq!(rows_read(&backend), 0, "the rows wait for the index's answer");
}

#[test]
fn a_color_tag_counts_under_its_label_and_a_renamed_label_under_its_name_now() {
    let labels = [
        label("Red", 0x00ef_4444, &[]),
        label("Important", 0x003b_82f6, &["Pending"]),
    ];
    let items = [
        marked(None, &["Red"]),
        marked(Some("Red"), &[]),
        marked(Some("pending"), &[]),
        marked(Some("Lost"), &[]),
    ];
    let chips = label_chips(&labels, &items);
    let said: Vec<(&str, usize)> = chips.iter().map(|c| (c.name.as_str(), c.count)).collect();
    assert_eq!(said, [("Red", 2), ("Important", 1), ("Lost", 1)]);
    assert_eq!(
        chips[0].color,
        theme::label_tone(0x00ef_4444),
        "the label's own color is the dot's"
    );
    // The tags come after the labels, the commonest first, whatever their letters' case.
    let tagged = [
        marked(None, &["rust", "Config"]),
        marked(Some("Red"), &["config"]),
        marked(None, &["Red", "config"]),
    ];
    let chips = label_chips(&labels, &tagged);
    let said: Vec<(String, String)> = chips.iter().map(|c| (c.query(), c.said().to_string())).collect();
    let said: Vec<(&str, &str)> = said
        .iter()
        .map(|(query, said)| (query.as_str(), said.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("label:\"Red\"", "Label Red: 2"),
            ("tag:\"Config\"", "Tag Config: 3"),
            ("tag:\"rust\"", "Tag rust: 1"),
        ]
    );
}

/// The tags of the items in a folder are in its head too, and those with no room for a chip in a menu of one
/// ([#220](https://github.com/shadijhade/glint/issues/220)).
#[gpui_kit::test]
fn a_tag_is_filtered_by_from_its_chip_and_from_the_menu_of_those_without_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = World::default();
    let tags: Vec<String> = (0..30).map(|i| format!("tag {i:02}")).collect();
    let all: Vec<&str> = tags.iter().map(String::as_str).collect();
    *world.index.lock().unwrap() = Some(vec![
        item("f0000.txt", None, &all),
        item("f0001.txt", None, &["tag 07"]),
    ]);
    let (head, mut visual, _) = open_marks(cx, 3, &[], &world);
    testing::settle(&mut visual, "the tags", |visual| chips_of(&head, visual).len() == 30);
    assert_eq!(chips_of(&head, &mut visual)[0], ("tag 07".to_owned(), 2));
    testing::click(&mut visual, ("pane-head-label", 0usize));
    assert_eq!(filter_of(&mut visual), "tag:\"tag 07\"");
    testing::click(&mut visual, ("pane-head-label", 0usize));
    assert_eq!(filter_of(&mut visual), "");
    testing::click(&mut visual, "pane-head-more-labels");
    testing::choose(&mut visual, "Tag tag 29: 1");
    assert_eq!(filter_of(&mut visual), "tag:\"tag 29\"");
}

#[gpui_kit::test]
fn pressing_a_label_chip_puts_its_filter_in_the_box_again_takes_it_out_and_a_kind_still_works(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = World::default();
    *world.index.lock().unwrap() = Some(vec![item("f0000.txt", Some("Important"), &[])]);
    let (head, mut visual, _) = open_marks(cx, 3, &[], &world);
    set_labels(&mut visual, vec![label("Important", 0x003b_82f6, &[])]);
    wait_for_chips(&head, &mut visual, &[("Important", 1)]);
    let filter = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            explorer::explorer(cx)
                .read(cx)
                .active_tab()
                .map(|t| t.filter.clone())
                .unwrap_or_default()
        })
    };
    let press = |visual: &mut VisualTestContext, id: &'static str| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click((id, 0usize), cx);
        });
        visual.run_until_parked();
    };
    press(&mut visual, "pane-head-label");
    assert_eq!(filter(&mut visual), "label:\"Important\"");
    let lit = visual.update(|_, cx| head.update(cx, |h, cx| h.head(cx).map(|h| h.filter.clone())));
    assert_eq!(lit.as_deref(), Some("label:\"Important\""));
    press(&mut visual, "pane-head-label");
    assert_eq!(filter(&mut visual), "");
    press(&mut visual, "pane-head-chip");
    assert!(!filter(&mut visual).is_empty(), "a kind's chip beside it still works");
}

#[gpui_kit::test]
fn marks_changed_in_the_folder_ask_again_and_the_count_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = World::default();
    *world.index.lock().unwrap() = Some(vec![item("f0000.txt", Some("Red"), &[])]);
    let (head, mut visual, _) = open_marks(cx, 3, &[], &world);
    wait_for_chips(&head, &mut visual, &[("Red", 1)]);
    let before = world.index_asks.load(Ordering::SeqCst);
    *world.index.lock().unwrap() = Some(vec![
        item("f0000.txt", Some("Red"), &[]),
        item("f0001.txt", Some("Red"), &[]),
    ]);
    // A mark elsewhere asks nothing; one in the folder does.
    let hub = visual.update(|_, cx| tags_hub::hub(cx));
    hub.update(&mut visual, |_, cx| {
        cx.emit(TagsChanged {
            paths: vec!["C:\\Other\\x.txt".into()],
        });
    });
    quiet_for(&mut visual);
    assert_eq!(world.index_asks.load(Ordering::SeqCst), before);
    hub.update(&mut visual, |_, cx| {
        cx.emit(TagsChanged {
            paths: vec!["C:\\Work\\f0001.txt".into()],
        });
    });
    wait_for_chips(&head, &mut visual, &[("Red", 2)]);
    assert_eq!(world.index_asks.load(Ordering::SeqCst), before + 1);
}

#[gpui_kit::test]
fn the_folder_in_the_head_is_in_the_color_of_its_label_and_follows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let red = marked(Some("Red"), &[]);
    let marks = [("C:\\Work", red.clone()), ("\\\\nas\\media", red)];
    let (_, mut visual, backend) = open_marks(cx, 3, &marks, &World::default());
    let is_red = |visual: &mut VisualTestContext| testing::has_id(visual, labeled_in(theme::label_tone(0x00ef_4444)));
    testing::settle(&mut visual, "a red folder", is_red);
    visual.update(|_, cx| backend.change("c:\\work", Marks::default(), cx));
    testing::settle(&mut visual, "an ordinary folder", |visual| !is_red(visual));
    let calls = backend.calls();
    go(&mut visual, "\\\\nas\\media");
    quiet_for(&mut visual);
    assert!(!is_red(&mut visual));
    assert_eq!(backend.calls(), calls, "nothing is asked over the network");
}

#[test]
fn in_a_narrow_pane_the_kinds_keep_their_chips_and_the_labels_take_what_is_left() {
    // Two kinds' chips (206 px with the 6 between them) and three labels', each 56 more with its gap.
    let drawn = |room: f32| split_room(&[100., 100.], 40., 70., &[50., 50., 50.], 6., room);
    let fit = |kinds: usize, rest: bool, labels: usize| Fit {
        kinds,
        rest,
        labels,
        more_labels: false,
    };
    assert_eq!(drawn(374.), fit(2, false, 3));
    assert_eq!(drawn(373.), fit(2, false, 2));
    // Room for the kinds, not for a label: the kinds are whole.
    assert_eq!(drawn(206.), fit(2, false, 0));
    // Too narrow for every kind: no label, though one would fit.
    assert_eq!(drawn(205.), fit(1, true, 0));
    assert_eq!(drawn(0.), fit(0, false, 0));
    // The labels come after the chip for the kinds past the sixth.
    let many = |room: f32| split_room(&[100.; 8], 40., 70., &[50.], 6., room);
    assert_eq!(many(630. + 46. + 56.), fit(CHIPS, true, 1));
    assert_eq!(many(630. + 46.), fit(CHIPS, true, 0));
    assert_eq!(many(630. + 45.), fit(CHIPS - 1, true, 0));
}

/// A chip that is wider than it was reckoned to be pushes the last one out of sight.
#[gpui_kit::test]
fn a_chip_is_as_wide_as_it_was_reckoned_to_be(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open_every_kind(cx);
    let kinds = kinds_of(&head, &mut visual);
    let width =
        |words: &[SharedString], visual: &mut VisualTestContext| visual.update(|window, _| chip_width(words, window));
    for id in [0usize, 1] {
        let words = [t!(kinds[id].group.name), format!("{}", kinds[id].count).into()];
        let (reckoned, drawn) = (
            width(&words, &mut visual),
            testing::by_id(&mut visual, ("pane-head-chip", id)).bounds().size.width,
        );
        assert!(
            (f32::from(drawn) - reckoned).abs() < 0.5,
            "{words:?}: {drawn:?}, not {reckoned}"
        );
    }
    // The chip for the rest has room for its dot, which is there while one of its kinds is shown alone.
    let rest = testing::by_id(&mut visual, "pane-head-rest");
    let words: Vec<SharedString> = rest
        .label()
        .and_then(|said| said.split(':').next())
        .map(SharedString::from)
        .into_iter()
        .collect();
    let (reckoned, still) = (width(&words, &mut visual), rest.bounds().size.width);
    testing::click(&mut visual, ("pane-head-part", kinds.len() - 2));
    let lit = testing::bounds_of(&mut visual, "pane-head-rest").size.width;
    assert!(
        f32::from(still) < reckoned && (f32::from(lit) - reckoned).abs() < 0.5,
        "{still:?}, {lit:?}, {reckoned}"
    );
}

#[gpui_kit::test]
fn marks_beside_the_files_show_a_line_and_a_button_that_moves_them_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = World::default();
    world.beside.store(12, Ordering::SeqCst);
    let (head, mut visual, _) = open_marks(cx, 3, &[], &world);
    let hub = visual.update(|_, cx| tags_hub::hub(cx));
    let changed = world.changed.clone();
    visual.update(|_, cx| {
        cx.subscribe(&hub, move |_, _: &TagsChanged, _| {
            changed.fetch_add(1, Ordering::SeqCst);
        })
        .detach();
    });
    quiet_for(&mut visual);
    let drawn = |visual: &mut VisualTestContext, id: &'static str| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
    };
    assert!(drawn(&mut visual, "pane-head-beside"));
    let named = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("pane-head-move-in", 0usize)).label().map(str::to_string)
    });
    assert_eq!(named.as_deref(), Some("Move them into the files"));
    // The drive has none beside once they are moved.
    world.beside.store(0, Ordering::SeqCst);
    visual.update(|window, cx| window.click(("pane-head-move-in", 0usize), cx));
    testing::settle(&mut visual, "the tags' change", |_| {
        world.changed.load(Ordering::SeqCst) > 0
    });
    assert_eq!(world.moved.load(Ordering::SeqCst), 1);
    assert_eq!(
        world.changed.load(Ordering::SeqCst),
        1,
        "TagsChanged for the folder's items"
    );
    assert_eq!(visual.update(|window, cx| window.notifications(cx).len()), 1);
    quiet_for(&mut visual);
    assert!(!drawn(&mut visual, "pane-head-beside"), "nothing is beside any more");
    // A search's results never ask.
    let asks = world.beside_asks.load(Ordering::SeqCst);
    visual
        .update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.run_find("f00", &explorer::Wider::default(), cx)))
        .detach();
    quiet_for(&mut visual);
    assert!(visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).is_none())));
    assert_eq!(world.beside_asks.load(Ordering::SeqCst), asks);
}

#[gpui_kit::test]
fn an_arabic_label_name_mirrors_the_chips_and_nothing_overlaps(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = World::default();
    *world.index.lock().unwrap() = Some(vec![
        item("f0000.txt", Some("مهم جدا"), &["وسم"]),
        item("f0001.txt", Some("قيد المراجعة"), &[]),
    ]);
    let (head, mut visual, _) = open_marks(cx, 3, &[], &world);
    wait_for_chips(&head, &mut visual, &[("قيد المراجعة", 1), ("مهم جدا", 1), ("وسم", 1)]);
    testing::set_rtl(true);
    visual.update(|_, cx| head.update(cx, |_, cx| cx.notify()));
    let (a, b, title) = visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find(("pane-head-label", 0usize)).bounds(),
            window.find(("pane-head-label", 1usize)).bounds(),
            window.find("pane-head-title").bounds(),
        )
    });
    testing::set_rtl(false);
    assert!(a.right() <= b.left() || b.right() <= a.left(), "{a:?} {b:?}");
    assert!(a.center().x < title.center().x, "mirrored: the chips are on the left");
}

/// Prints how long the chips take to be worked out once every mark of 5,000 items is in.
#[gpui_kit::test]
#[ignore = "prints a timing and asserts nothing; run it by hand"]
fn five_thousand_items_with_five_hundred_marked_through_has_all(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = World::default();
    let marks: Vec<(String, Marks)> = (0..500)
        .map(|i| {
            (
                format!("C:\\Work\\f{i:04}.txt"),
                marked(Some(if i % 2 == 0 { "Red" } else { "Blue" }), &["t"]),
            )
        })
        .collect();
    let marks: Vec<(&str, Marks)> = marks.iter().map(|(p, m)| (p.as_str(), m.clone())).collect();
    let (head, mut visual, _) = open_marks(cx, 5_000, &marks, &world);
    wait_for_chips(&head, &mut visual, &[("Red", 250), ("Blue", 250)]);
    let start = Instant::now();
    visual.update(|_, cx| {
        head.update(cx, |head, cx| {
            head.stale.labels = true;
            head.refresh(cx);
        });
    });
    println!("chips of 5,000 items (500 marked) worked out in {:?}", start.elapsed());
}

#[gpui_kit::test]
fn the_folders_picture_opens_the_drives_and_places_and_the_menu_goes_with_the_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open_every_kind(cx);
    let rows = |visual: &mut VisualTestContext| {
        head.read_with(visual, |head, cx| head.places.menu().map(|menu| menu.rows(cx)))
    };
    assert_eq!(
        testing::by_id(&mut visual, "pane-head-places").label(),
        Some("Drives and places")
    );
    testing::click(&mut visual, "pane-head-places");
    let listed = rows(&mut visual).expect("the menu is open");
    let at = listed
        .iter()
        .position(|(name, _)| name == "Recycle Bin")
        .expect("the bin is there");
    for _ in 0..at {
        testing::press(&mut visual, "down");
    }
    testing::press(&mut visual, "enter");
    assert_eq!(rows(&mut visual), None);
    let here = visual.update(|_, cx| explorer::explorer(cx).read(cx).current_location().clone());
    assert!(here.is_recycle_bin(), "{here:?}");
}

/// What is drawn round the letters of a name has room round them, and takes none of the name's: one that fits is whole, and
/// one that doesn't is cut where it is without.
#[gpui_kit::test]
fn a_name_is_not_cut_for_what_is_drawn_round_its_letters(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_, mut visual) = open(cx);
    let place = |effect: HeadEffect, visual: &mut VisualTestContext| {
        testing::restyle(visual, |style| style.head.effect = effect);
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.find("pane-head-title").bounds()
        })
    };
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(1.);
    let mut widest = px(0.);
    for folder in ["C:\\Work", LONG] {
        go(&mut visual, folder);
        let plain = place(HeadEffect::None, &mut visual);
        assert!(plain.size.width > widest, "{folder}: {plain:?}");
        widest = plain.size.width;
        for &effect in HeadEffect::ALL {
            let has_room = matches!(effect, HeadEffect::Shadow | HeadEffect::Glow | HeadEffect::Outline);
            let round = if has_room { px(3.) } else { px(0.) };
            let (now, letters) = (place(effect, &mut visual), plain.dilate(round));
            assert!(
                near(now.left(), letters.left()) && near(now.right(), letters.right()),
                "{effect:?} in {folder}: {now:?} for {letters:?}"
            );
        }
    }
    let pane = visual.update(|window, _| window.viewport_size().width);
    assert!(widest < pane, "the long one is cut: {widest:?} of {pane:?}");
}

/// What a plugin says of the folder itself, such as the branch that a repository is on, stands behind the folder's name.
#[gpui_kit::test]
fn a_plugins_mark_on_the_folder_stands_behind_its_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (head, mut visual) = open(cx);
    let plugins = visual.update(|_, cx| fake_with_marks(cx));
    visual.run_until_parked();
    plugins.marks_items(&[(".", "main ↑2", Some("2 commits to push"))]);
    visual.run_until_parked();
    let places = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            let sign = window.find(("pane-head-sign", 0_usize));
            assert_eq!(sign.label(), Some("main ↑2"));
            assert_eq!(sign.description(), Some("2 commits to push"));
            (window.find("pane-head-title").bounds(), sign.bounds())
        })
    };
    let (title, sign) = places(&mut visual);
    assert!(sign.left() >= title.right(), "{sign:?} after {title:?}");
    assert!((sign.center().y - title.center().y).abs() < px(1.));
    testing::set_rtl(true);
    head.update(&mut visual, |_, cx| cx.notify());
    let (title, sign) = places(&mut visual);
    assert!(sign.right() <= title.left(), "{sign:?} after {title:?}");
    testing::set_rtl(false);
    // Another folder has none until the plugin says something of it.
    go(&mut visual, "C:\\Work\\src");
    let said = visual.update(|_, cx| head.update(cx, |head, cx| head.head(cx).cloned()));
    assert_eq!(said.expect("a head").signs, []);
}
