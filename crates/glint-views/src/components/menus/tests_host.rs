//! Tests of the menu host using what Glint knows.
//!
//! The window tests start the app's pieces as `tests.rs`'s `open` does, plus a saved state and an Aware entity whose
//! probe is a fake the test holds both ends of.

use super::spec::HeadPicture;
use super::tests::*;
use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{Choosing, NavOptions};
use crate::explorer::{Drive, DriveKind, Explorer};
use crate::persistence;
use crate::testing;
use glint_core::aware::{Answer, Ask, Lane};
use glint_model::aware::Kind;
use glint_model::aware::{Clip, Origin, Part, Want, copied_hash};
use glint_model::entries::attr;
use glint_model::file_dialog::FileKind;
use glint_model::store::AppState;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestQueryExt as _;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// One call of the fake probe.
struct Call {
    paths: Vec<String>,
    /// What each path was asked, in the order of `paths`.
    wants: Vec<Want>,
    lane: Lane,
    stop: Arc<AtomicBool>,
}

/// What the fake probe was asked, and the way to answer.
#[derive(Clone, Default)]
struct Fake {
    calls: Rc<RefCell<Vec<Call>>>,
    senders: Rc<RefCell<Vec<async_channel::Sender<Answer>>>>,
    /// What the fake clipboard holds, and its change count.
    clip: Rc<RefCell<Clip>>,
    seq: Rc<std::cell::Cell<u32>>,
}

impl Fake {
    fn sources(&self) -> aware::Sources {
        let (calls, senders) = (self.calls.clone(), self.senders.clone());
        let (clip, seq) = (self.clip.clone(), self.seq.clone());
        aware::Sources {
            probe: Rc::new(move |asks: Vec<Ask>, lane, stop| {
                let (paths, wants) = asks.into_iter().map(|ask| (ask.path, ask.want)).unzip();
                calls.borrow_mut().push(Call {
                    paths,
                    wants,
                    lane,
                    stop,
                });
                let (sender, receiver) = async_channel::unbounded();
                senders.borrow_mut().push(sender);
                receiver
            }),
            clip_seq: Rc::new(move || seq.get()),
            clip: Rc::new(move |_| gpui_kit::Task::ready(clip.borrow().clone())),
        }
    }

    /// The first call that asked about `path`.
    fn call_of(&self, path: &str) -> usize {
        self.calls
            .borrow()
            .iter()
            .position(|call| call.paths.iter().any(|p| p == path))
            .unwrap_or_else(|| panic!("nothing was asked about {path}"))
    }

    fn send(&self, call: usize, path: &str, part: Part) {
        testing::send_answer(&self.senders, call, path, part);
    }

    /// Ends the run of `call`. What was sent is still taken in, and nothing more comes.
    fn end(&self, call: usize) {
        self.senders.borrow()[call].close();
    }
}

/// The window and the fake.
struct Rig {
    ui: Ui,
    fake: Fake,
}

fn drive(path: &str) -> Drive {
    Drive {
        path: path.into(),
        label: String::new(),
        kind: DriveKind::Fixed,
        fs: "NTFS".into(),
        total: 100,
        free: 50,
    }
}

/// `tests.rs`'s disk, and a folder of 201 files.
fn host_disk() -> FakeDisk {
    let disk = disk();
    let many = (0..201).map(|i| file("C:\\many", &format!("f{i}.txt"), 1, 0)).collect();
    disk.folder("C:\\many", many);
    disk.folder("C:\\apps", vec![file("C:\\apps", "setup.exe", 4_000_000, 0)]);
    disk
}

/// The app's pieces, opened on `path`, with saved state and an Aware entity that asks the fake.
fn rig(cx: &mut TestAppContext, path: &str) -> Rig {
    let disk = host_disk();
    disk.set_drives(vec![drive("C:\\")]);
    rig_on(cx, &disk, path)
}

/// [`rig`] on a disk of the test's own.
fn rig_on(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> Rig {
    let ui = open(cx, disk, path);
    let task = ui.explorer.update(cx, Explorer::refresh_drives);
    cx.foreground_executor().block_test(task);
    let fake = Fake::default();
    cx.update(|cx| {
        persistence::init_with(cx, AppState::default());
        aware::init_with(cx, fake.sources());
    });
    Rig { ui, fake }
}

impl Rig {
    fn opened_on(&mut self, path: &str) {
        self.ui.select(&[path]);
        self.ui.open_menu(Some(path), Some(at(100., 10.)), false);
    }

    fn head(&mut self) -> Head {
        match self.ui.nodes().into_iter().next() {
            Some(Node::Head(head)) => head,
            other => panic!("the menu doesn't start with a head: {other:?}"),
        }
    }
}

const PACK: &str = "C:\\x\\pack.zip";
const BETA: &str = "C:\\x\\beta.md";

#[gpui_kit::test]
fn a_files_menu_starts_with_a_head_named_for_it_and_then_the_strip(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.opened_on(ALPHA);
    let nodes = rig.ui.nodes();
    assert!(
        matches!(&nodes[0], Node::Head(head) if head.title == "alpha.txt"),
        "{:?}",
        labels(&nodes)
    );
    assert!(matches!(&nodes[1], Node::Strip(_)), "{:?}", labels(&nodes));
}

/// The date of a photo in the Gallery is when it was taken, so its menu there says nothing of when it changed.
#[gpui_kit::test]
fn a_photos_menu_in_the_gallery_doesnt_say_it_changed_the_day_it_was_taken(cx: &mut TestAppContext) {
    let _guard = english();
    let disk = host_disk();
    let photo = file("C:\\x", "beach.jpg", 100, 1_590_000_000_000);
    disk.folder("C:\\x", vec![photo.clone()]);
    disk.folder(glint_model::paths::GALLERY, vec![photo]);
    let mut rig = rig_on(cx, &disk, "C:\\x");
    for (place, says) in [("C:\\x", true), (glint_model::paths::GALLERY, false)] {
        rig.ui.visual.update(|_, cx| {
            crate::explorer::explorer(cx).update(cx, |e, cx| {
                e.navigate(Location::parse(place), NavOptions::default(), cx);
            });
        });
        rig.ui.frame();
        rig.opened_on("C:\\x\\beach.jpg");
        let head = rig.head();
        assert_eq!(head.title, "beach.jpg");
        assert_eq!(head.changed.is_some(), says, "{place}: {head:?}");
        rig.ui.press("escape");
    }
}

/// Bug: the head of a labeled folder's menu drew it in the color of any other folder, over its own row in the label's.
#[gpui_kit::test]
fn a_labeled_folders_menu_draws_it_in_the_color_of_its_label(cx: &mut TestAppContext) {
    use crate::components::row_facts::{self, fake};
    use glint_model::marks::Marks;
    let _guard = english();
    let red = Marks {
        label: Some("Red".into()),
        ..Marks::default()
    };
    let backend = fake::MarksBackend::with(&[(DOCS, red)]);
    let mut rig = rig(cx, "C:\\x");
    rig.ui.visual.update(|_, cx| {
        crate::explorer::tags::init_with(cx, backend.clone());
        row_facts::init_with(cx, fake::Media::with(vec![]));
    });
    let docs = |label| HeadPicture::Folder {
        place: Some(Location::parse(DOCS)),
        label,
    };
    // Nothing is read for a menu: the marks are those that the rows have.
    rig.opened_on(DOCS);
    assert_eq!(rig.head().picture, docs(None));
    rig.ui.press("escape");
    let facts = rig.ui.visual.update(|_, cx| row_facts::shared(cx));
    facts.update(&mut rig.ui.visual, |facts, cx| {
        facts.ask_tags_of("dir:C:\\x", [DOCS], cx);
    });
    fake::settle(&mut rig.ui.visual, |cx| {
        facts.read_with(cx, |facts, _| facts.marks_anywhere(DOCS).is_some())
    });
    let label = Some(crate::theme::label_tone(0x00ef_4444));
    rig.opened_on(DOCS);
    assert_eq!(rig.head().picture, docs(label));
    rig.ui.press("escape");
    // Its own menu, as the sidebar opens it.
    rig.ui.open_folder(DOCS, at(100., 10.));
    assert_eq!(rig.head().picture, docs(label));
}

/// Issue #140.
#[gpui_kit::test]
fn a_folders_menu_draws_it_by_the_icon_it_was_given_in_windows(cx: &mut TestAppContext) {
    let _guard = english();
    let disk = host_disk();
    disk.set_drives(vec![drive("C:\\")]);
    testing::give_icon(&disk, DOCS);
    let mut rig = rig_on(cx, &disk, "C:\\x");
    assert!(!testing::has_given_icon(&mut rig.ui.visual));
    rig.opened_on(DOCS);
    testing::settle(&mut rig.ui.visual, "its icon", testing::has_given_icon);
    rig.ui.press("escape");
    testing::settle(&mut rig.ui.visual, "no menu", |visual| !testing::has_given_icon(visual));
    // Its own menu, as the sidebar opens it.
    rig.ui.open_folder(DOCS, at(100., 10.));
    testing::settle(&mut rig.ui.visual, "its icon", testing::has_given_icon);
}

#[gpui_kit::test]
fn beside_a_programs_dialog_a_file_is_chosen_and_nothing_opens_elsewhere(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.visual.update(|_, cx| {
        let every = Choosing::Files(FileKind::default());
        crate::explorer::explorer(cx).update(cx, |e, cx| e.set_choosing(every, cx));
    });
    rig.ui.frame();
    rig.opened_on(ALPHA);
    let nodes = rig.ui.nodes();
    assert!(matches!(&nodes[0], Node::Head(head) if head.title == "alpha.txt"));
    assert!(find(&nodes, "Choose").is_some() && find(&nodes, "Open").is_none());
    rig.ui.press("escape");
    rig.ui.open_folder("C:\\many", at(100., 10.));
    let nodes = rig.ui.nodes();
    assert!(find(&nodes, "Open").is_some(), "{:?}", labels(&nodes));
    for gone in ["Open in new tab", "Pin to sidebar", "Open in new window"] {
        assert!(find(&nodes, gone).is_none(), "{gone}");
    }
}

#[gpui_kit::test]
fn this_pcs_menu_has_no_head(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.open_folder(glint_model::paths::THIS_PC, at(100., 10.));
    let nodes = rig.ui.nodes();
    assert_eq!(labels(&nodes), ["Open", "Open in new tab", "-", "Refresh"]);
    assert!(!nodes.iter().any(|node| matches!(node, Node::Head(_))));
}

#[gpui_kit::test]
fn a_menu_is_not_dressed_while_the_app_has_no_aware_entity(cx: &mut TestAppContext) {
    let _guard = english();
    let mut ui = open(cx, &host_disk(), "C:\\x");
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    let nodes = ui.nodes();
    assert!(matches!(&nodes[0], Node::Strip(_)), "{:?}", labels(&nodes));
}

#[gpui_kit::test]
fn an_archive_that_was_extracted_leads_with_its_folder_and_says_so_in_its_head(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.select(&[PACK]);
    let zip = file("C:\\x", "pack.zip", 5000, 0);
    rig.ui.visual.update(|_, cx| {
        aware::shared(cx).update(cx, |aware, cx| aware.look_ahead(std::slice::from_ref(&zip), cx));
    });
    let call = rig.fake.call_of(PACK);
    rig.fake.send(call, PACK, Part::Extracted(Some("C:\\x\\pack".into())));
    rig.ui.frame();
    rig.opened_on(PACK);
    assert!(
        rig.head().badges.iter().any(|b| b.label == "Already extracted"),
        "{:?}",
        rig.head()
    );
    let nodes = rig.ui.nodes();
    let rows: Vec<&str> = nodes
        .iter()
        .filter_map(|n| match n {
            Node::Item(e) => Some(e.label.as_ref()),
            _ => None,
        })
        .take(3)
        .collect();
    assert_eq!(
        rows,
        ["Open", "Open extracted folder", "Extract here"],
        "{:?}",
        labels(&nodes)
    );
}

#[gpui_kit::test]
fn a_file_is_said_to_match_or_not_match_the_checksum_copied_and_the_head_follows_the_answer(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.visual.update(|window, _| window.activate_window());
    let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    // The page's checksum is copied; the file the person is on is looked at for it.
    *rig.fake.clip.borrow_mut() = Clip::Text(copied_hash(sha));
    rig.fake.seq.set(1);
    rig.ui.visual.executor().advance_clock(Duration::from_millis(800));
    rig.ui.frame();
    let entry = file("C:\\x", "alpha.txt", 100, 0);
    rig.ui.visual.update(|_, cx| {
        aware::shared(cx).update(cx, |aware, cx| aware.look_ahead(std::slice::from_ref(&entry), cx));
    });
    let call = rig.fake.call_of(ALPHA);
    let made = |sha256: &str| {
        Part::Sums(glint_model::aware::Sums {
            sha256: Some(sha256.into()),
            blake3: Some("0".repeat(64)),
            ..Default::default()
        })
    };
    rig.fake.send(call, ALPHA, made(sha));
    rig.ui.frame();
    rig.opened_on(ALPHA);
    let labels_of = |rig: &mut Rig| {
        rig.head()
            .badges
            .iter()
            .map(|b| (b.label.to_string(), b.tone))
            .collect::<Vec<_>>()
    };
    assert!(
        labels_of(&mut rig).contains(&("Matches copied SHA-256".to_string(), Tone::Good)),
        "{:?}",
        rig.head()
    );
    rig.ui.press("escape");

    // Another file, whose checksums are other ones.
    let other = file("C:\\x", "beta.md", 3000, 0);
    rig.ui.visual.update(|_, cx| {
        aware::shared(cx).update(cx, |aware, cx| aware.look_ahead(std::slice::from_ref(&other), cx));
    });
    let call = rig.fake.call_of(BETA);
    rig.fake.send(call, BETA, made(&"1".repeat(64)));
    rig.ui.frame();
    rig.opened_on(BETA);
    assert!(
        labels_of(&mut rig).contains(&("Doesn't match the copied SHA-256".to_string(), Tone::Warn)),
        "{:?}",
        rig.head()
    );
}

#[gpui_kit::test]
fn a_checksum_files_menu_can_check_the_files_it_lists_and_choosing_that_asks_for_the_check(cx: &mut TestAppContext) {
    let _guard = english();
    let disk = host_disk();
    disk.folder(
        "C:\\sums",
        vec![
            file("C:\\sums", "pack.sha256", 200, 0),
            file("C:\\sums", "pack.md5", 100, 0),
        ],
    );
    disk.set_drives(vec![drive("C:\\")]);
    let mut rig = rig_on(cx, &disk, "C:\\sums");
    rig.opened_on("C:\\sums\\pack.sha256");
    let nodes = rig.ui.nodes();
    let run = find(&nodes, "Check files in this folder").expect("the row").run.clone();
    assert_eq!(
        run,
        Run::Ask(MenuEvent::CheckSums {
            path: "C:\\sums\\pack.sha256".into()
        })
    );
    rig.ui.press("escape");
    // An MD5 file is checked too (Windows makes the sums).
    rig.opened_on("C:\\sums\\pack.md5");
    assert!(
        find(&rig.ui.nodes(), "Check files in this folder").is_some(),
        "{:?}",
        labels(&rig.ui.nodes())
    );
}

/// The moment a menu's "Rename as" rows were named at.
fn named_at(nodes: &[Node]) -> Option<i64> {
    nodes.iter().find_map(|node| match node {
        Node::Item(Entry {
            run: Run::Ask(MenuEvent::RenameAs { now, .. }),
            ..
        }) => Some(*now),
        Node::Menu { items, .. } => named_at(items),
        _ => None,
    })
}

#[gpui_kit::test]
fn a_zips_menu_leads_with_extract_here_and_leaves_its_own_rows_as_they_were(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.opened_on(PACK);
    let nodes = rig.ui.nodes();
    assert!(matches!(&nodes[1], Node::Strip(_)));
    assert!(matches!(&nodes[2], Node::Swatches(_)), "{:?}", labels(&nodes));
    assert!(
        matches!(&nodes[3], Node::Item(e) if e.label == "Open"),
        "{:?}",
        labels(&nodes)
    );
    assert!(
        matches!(&nodes[4], Node::Item(e) if e.label == "Extract here"),
        "{:?}",
        labels(&nodes)
    );
    // What follows the head is the menu as `item_menu` makes it, its quick renames named at the same moment.
    let now = named_at(&nodes).expect("the default quick renames");
    let plain = {
        let menus = rig.ui.menus.clone();
        let entry = file("C:\\x", "pack.zip", 5000, 0);
        rig.ui.visual.update(|_, cx| {
            let mut ctx = menus.read(cx).item_ctx(0, cx);
            ctx.data.now = now;
            item_menu(&[entry], &ctx)
        })
    };
    // (The host's menu has the dots; the context made here has read no labels.)
    let mut led: Vec<Node> = nodes[1..].to_vec();
    led.retain(|node| !matches!(node, Node::Swatches(_)));
    assert_eq!(led, plain);
}

#[gpui_kit::test]
fn an_answer_while_the_menu_is_open_goes_into_the_head_and_moves_no_row(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.opened_on(ALPHA);
    let before = rig.ui.nodes();
    assert!(!rig.head().badges.iter().any(|badge| badge.label == "In use by Word"));
    let call = rig.fake.call_of(ALPHA);
    rig.fake.send(call, ALPHA, Part::LockedBy(vec!["Word".into()]));
    rig.ui.frame();
    let after = rig.ui.nodes();
    assert!(
        rig.head().badges.iter().any(|badge| badge.label == "In use by Word"),
        "{:?}",
        rig.head()
    );
    assert_eq!(labels(&before)[1..], labels(&after)[1..], "no row moved");
    assert_eq!(before[1..], after[1..], "no row changed");
}

#[gpui_kit::test]
fn opening_a_menu_for_one_file_asks_at_once_and_closing_it_stops_asking(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.opened_on(ALPHA);
    let call = rig.fake.call_of(ALPHA);
    assert_eq!(rig.fake.calls.borrow()[call].lane, Lane::Now);
    assert!(!rig.fake.calls.borrow()[call].stop.load(Ordering::SeqCst));
    rig.ui.press("escape");
    assert!(!rig.ui.is_open());
    assert!(
        rig.fake.calls.borrow()[call].stop.load(Ordering::SeqCst),
        "the run was ended"
    );
}

#[gpui_kit::test]
fn a_file_the_internet_marked_has_unblock_and_one_with_no_answer_hasnt(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.opened_on(ALPHA);
    assert!(find(&rig.ui.nodes(), "Unblock").is_none(), "nothing is known yet");
    rig.ui.press("escape");
    let origin = Origin {
        host: "github.com".into(),
        blocked: true,
    };
    // Looking ahead (the pointer rests on it) asks again, since the menu's own run was ended; its answer is
    // there when the menu opens.
    let entry = file("C:\\x", "alpha.txt", 100, 0);
    rig.ui.visual.update(|_, cx| {
        aware::shared(cx).update(cx, |aware, cx| aware.look_ahead(std::slice::from_ref(&entry), cx));
    });
    let call = rig.fake.calls.borrow().len() - 1;
    rig.fake.send(call, ALPHA, Part::Origin(origin));
    rig.ui.frame();
    rig.opened_on(ALPHA);
    let nodes = rig.ui.nodes();
    let unblock = find(&nodes, "Unblock").unwrap_or_else(|| panic!("{:?}", labels(&nodes)));
    assert_eq!(
        unblock.run,
        Run::Ask(MenuEvent::Unblock {
            paths: [PathBuf::from(ALPHA)].into()
        })
    );
}

/// The menu's facts with `names` (in the test folder) known to be marked as downloaded from the internet.
fn blocked_ctx(names: &[&str]) -> ItemCtx {
    ItemCtx {
        blocked: names.iter().map(|name| text(name).path).collect(),
        ..ctx()
    }
}

#[test]
fn unblock_comes_right_after_run_as_administrator_and_only_for_a_blocked_file_that_can_change() {
    let _guard = english();
    let menu = item_menu(&[text("setup.exe")], &blocked_ctx(&["setup.exe"]));
    let all = labels(&menu);
    let admin = all
        .iter()
        .position(|l| l == "Run as administrator")
        .expect("the administrator row");
    assert_eq!(all[admin + 1], "Unblock");
    assert!(find(&item_menu(&[text("setup.exe")], &ctx()), "Unblock").is_none());
    let mut c = blocked_ctx(&["setup.exe"]);
    c.archive = Some(an_archive());
    let inside = with_attrs(text("setup.exe"), attr::IN_ARCHIVE);
    assert!(
        find(&item_menu(&[inside], &c), "Unblock").is_none(),
        "nothing changes inside an archive"
    );
}

#[test]
fn unblock_takes_every_chosen_file_known_to_be_marked_and_nothing_else() {
    let _guard = english();
    let chosen = [text("a.exe"), text("notes.txt"), text("b.pdf")];
    // The label and command of each Unblock row, whatever its count.
    let unblock = |nodes: &[Node]| {
        let rows: Vec<(String, Run)> = nodes
            .iter()
            .filter_map(|node| match node {
                Node::Item(e) if e.label.starts_with("Unblock") => Some((e.label.to_string(), e.run.clone())),
                _ => None,
            })
            .collect();
        assert!(rows.len() <= 1, "one Unblock row: {:?}", labels(nodes));
        rows.into_iter().next()
    };
    let paths = |names: &[&str]| -> Arc<[PathBuf]> { names.iter().map(|name| text(name).path).collect() };
    // Two of the three are marked, so one row takes off both marks and only theirs.
    let two = item_menu(&chosen, &blocked_ctx(&["a.exe", "b.pdf"]));
    assert_eq!(
        unblock(&two),
        Some((
            "Unblock 2 files".into(),
            Run::Ask(MenuEvent::Unblock {
                paths: paths(&["a.exe", "b.pdf"])
            })
        ))
    );
    // One of them is.
    let one = item_menu(&chosen, &blocked_ctx(&["notes.txt"]));
    assert_eq!(
        unblock(&one),
        Some((
            "Unblock".into(),
            Run::Ask(MenuEvent::Unblock {
                paths: paths(&["notes.txt"])
            })
        ))
    );
    // None is known to be, or the only one known is a folder, which Windows doesn't mark.
    assert_eq!(unblock(&item_menu(&chosen, &ctx())), None);
    let with_folder = [folder("C:\\x", "docs"), text("notes.txt")];
    assert_eq!(unblock(&item_menu(&with_folder, &blocked_ctx(&["docs"]))), None);
}

#[gpui_kit::test]
fn a_selections_menu_unblocks_the_files_known_to_be_marked(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    let marked = |blocked| {
        Part::Origin(Origin {
            host: "github.com".into(),
            blocked,
        })
    };
    let entries = [
        file("C:\\x", "alpha.txt", 100, 0),
        file("C:\\x", "beta.md", 3000, 0),
        file("C:\\x", "pack.zip", 5000, 0),
    ];
    rig.ui.visual.update(|_, cx| {
        aware::shared(cx).update(cx, |aware, cx| aware.look_ahead(&entries, cx));
    });
    let call = rig.fake.calls.borrow().len() - 1;
    rig.fake.send(call, ALPHA, marked(true));
    rig.fake.send(call, PACK, marked(true));
    rig.fake.send(call, BETA, marked(false));
    rig.ui.frame();
    rig.ui.select(&[ALPHA, BETA, PACK]);
    rig.ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    let nodes = rig.ui.nodes();
    let unblock = find(&nodes, "Unblock 2 files").unwrap_or_else(|| panic!("{:?}", labels(&nodes)));
    assert_eq!(
        unblock.run,
        Run::Ask(MenuEvent::Unblock {
            paths: [PathBuf::from(ALPHA), PathBuf::from(PACK)].into()
        })
    );
}

#[gpui_kit::test]
fn a_selections_menu_asks_about_its_files_at_once_and_waits_for_their_marks(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    let marked = Part::Origin(Origin {
        host: "github.com".into(),
        blocked: true,
    });
    rig.ui.select(&[ALPHA, BETA, PACK]);
    // No answer comes before the wait is over, so the menu opens with no mark known.
    rig.ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    let unblocks = |nodes: &[Node]| labels(nodes).iter().any(|label| label.starts_with("Unblock"));
    assert!(!unblocks(&rig.ui.nodes()), "{:?}", labels(&rig.ui.nodes()));
    rig.ui.press("escape");
    // The next menu asks again, since closing the last one ended its run, and opens once the run has answered.
    let call = rig.fake.calls.borrow().len();
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_list_menu(0, Some(Path::new(ALPHA)), Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
    assert!(!rig.ui.is_open(), "the menu waits for the marks");
    {
        let calls = rig.fake.calls.borrow();
        assert_eq!(calls.len(), call + 1, "one run asks about the three");
        assert_eq!(calls[call].lane, Lane::Now);
        let mut asked = calls[call].paths.clone();
        asked.sort();
        assert_eq!(asked, [ALPHA, BETA, PACK]);
        // Only their marks: a menu for several items says nothing else found out about them.
        assert!(calls[call].wants.iter().all(|&want| want == Want::of(Kind::Origin)));
    }
    rig.fake.send(call, ALPHA, marked.clone());
    rig.fake.send(call, PACK, marked);
    rig.fake.end(call);
    rig.ui.frame();
    assert!(rig.ui.is_open(), "the run ended before the wait did");
    let nodes = rig.ui.nodes();
    let unblock = find(&nodes, "Unblock 2 files").unwrap_or_else(|| panic!("{:?}", labels(&nodes)));
    assert_eq!(
        unblock.run,
        Run::Ask(MenuEvent::Unblock {
            paths: [PathBuf::from(ALPHA), PathBuf::from(PACK)].into()
        })
    );
}

#[gpui_kit::test]
fn a_selections_menu_opens_once_its_marks_are_in_while_a_quiet_look_goes_on(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    let entries = [
        file("C:\\x", "alpha.txt", 100, 0),
        file("C:\\x", "beta.md", 3000, 0),
        file("C:\\x", "pack.zip", 5000, 0),
    ];
    // The selection is still being found out quietly when the menu is asked for.
    rig.ui.visual.update(|_, cx| {
        aware::shared(cx).update(cx, |aware, cx| aware.look_ahead(&entries, cx));
    });
    let quiet = rig.fake.calls.borrow().len() - 1;
    rig.ui.select(&[ALPHA, BETA, PACK]);
    let call = rig.fake.calls.borrow().len();
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_list_menu(0, Some(Path::new(ALPHA)), Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
    assert!(!rig.ui.is_open(), "the menu waits for the marks");
    // None of them is marked: the run for now says so by ending, and the menu opens without waiting out the
    // quiet look.
    rig.fake.end(call);
    rig.ui.frame();
    assert!(rig.ui.is_open());
    assert!(
        !rig.fake.calls.borrow()[quiet].stop.load(Ordering::SeqCst),
        "the quiet look goes on"
    );
}

#[gpui_kit::test]
fn a_selection_too_big_to_be_probed_offers_no_unblock(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\many");
    let first = file("C:\\many", "f0.txt", 1, 0);
    rig.ui.visual.update(|_, cx| {
        aware::shared(cx).update(cx, |aware, cx| aware.look_ahead(std::slice::from_ref(&first), cx));
    });
    let call = rig.fake.calls.borrow().len() - 1;
    let origin = Origin {
        host: "github.com".into(),
        blocked: true,
    };
    rig.fake.send(call, first.path.to_str().unwrap(), Part::Origin(origin));
    rig.ui.frame();
    let paths: Vec<String> = (0..201).map(|i| format!("C:\\many\\f{i}.txt")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    // With as many items as are probed, the file whose mark is known can be unblocked.
    rig.ui.select(&paths[..aware::MOST_TO_LOOK_AT]);
    rig.ui.open_menu(Some(paths[0]), Some(at(100., 10.)), false);
    let nodes = rig.ui.nodes();
    assert!(find(&nodes, "Unblock").is_some(), "{:?}", labels(&nodes));
    rig.ui.press("escape");
    // With one more, the selection isn't probed and no mark counts as known.
    rig.ui.select(&paths);
    rig.ui.open_menu(Some(paths[0]), Some(at(100., 10.)), false);
    let nodes = rig.ui.nodes();
    assert!(
        !labels(&nodes).iter().any(|label| label.starts_with("Unblock")),
        "{:?}",
        labels(&nodes)
    );
}

#[gpui_kit::test]
fn a_files_open_row_names_its_app_and_a_long_name_stays_on_one_line(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.select(&[ALPHA]);
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_list_menu(0, Some(Path::new(ALPHA)), Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
    // The menu waits for its run, which returns the app and then ends.
    let long = "A Very Long Application Name That Goes On Well Past The Menu's Edge";
    let call = rig.fake.call_of(ALPHA);
    rig.fake.send(call, ALPHA, Part::OpensWith(long.into()));
    rig.fake.end(call);
    rig.ui.frame();
    let label = format!("Open in {long}");
    let nodes = rig.ui.nodes();
    assert!(find(&nodes, &label).is_some(), "{:?}", labels(&nodes));
    let (open, short) = (rig.ui.menu_bounds(&label), rig.ui.menu_bounds("Quick Look"));
    assert_eq!(
        open.size.height, short.size.height,
        "the long label is cut, not wrapped: {open:?} beside {short:?}"
    );
}

#[gpui_kit::test]
fn after_the_app_picker_closes_a_files_open_row_names_the_app_asked_for_again(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    let entry = file("C:\\x", "alpha.txt", 100, 0);
    rig.ui.visual.update(|_, cx| {
        aware::shared(cx).update(cx, |aware, cx| aware.look_ahead(std::slice::from_ref(&entry), cx));
    });
    let call = rig.fake.call_of(ALPHA);
    rig.fake.send(call, ALPHA, Part::OpensWith("Notepad".into()));
    rig.fake.end(call);
    rig.ui.frame();
    rig.opened_on(ALPHA);
    let nodes = rig.ui.nodes();
    assert!(find(&nodes, "Open in Notepad").is_some(), "{:?}", labels(&nodes));
    rig.ui.press("escape");
    // The picker made another app the default for text files, and closed.
    rig.ui.visual.update(|_, cx| aware::apps_changed(cx));
    let call = rig.fake.calls.borrow().len();
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_list_menu(0, Some(Path::new(ALPHA)), Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
    assert!(!rig.ui.is_open(), "the menu waits for the app, asked for again");
    assert_eq!(rig.fake.calls.borrow().len(), call + 1);
    rig.fake.send(call, ALPHA, Part::OpensWith("Visual Studio Code".into()));
    rig.fake.end(call);
    rig.ui.frame();
    let nodes = rig.ui.nodes();
    assert!(
        find(&nodes, "Open in Visual Studio Code").is_some(),
        "{:?}",
        labels(&nodes)
    );
}

#[test]
fn a_picture_on_disk_can_have_its_text_copied_and_other_things_cannot() {
    let _guard = english();
    let picture = item_menu(&[text("shot.png")], &ctx());
    assert_eq!(
        find(&picture, "Copy picture").map(|e| e.run.clone()),
        Some(Run::Ask(MenuEvent::CopyPicture {
            path: "C:\\x\\shot.png".into()
        }))
    );
    assert!(find(&item_menu(&[text("notes.txt")], &ctx()), "Copy picture").is_none());
    assert_eq!(
        find(&picture, "Copy the text in it").map(|e| e.run.clone()),
        Some(Run::Ask(MenuEvent::CopyTextIn {
            path: "C:\\x\\shot.png".into()
        }))
    );
    for name in ["a.jpg", "a.JPEG", "a.webp", "a.tif", "a.bmp", "a.gif", "a.avif"] {
        assert!(
            find(&item_menu(&[text(name)], &ctx()), "Copy the text in it").is_some(),
            "{name}"
        );
    }
    assert!(find(&item_menu(&[text("notes.txt")], &ctx()), "Copy the text in it").is_none());
    assert!(
        find(
            &item_menu(&[text("a.png"), text("b.png")], &ctx()),
            "Copy the text in it"
        )
        .is_none()
    );
    let mut c = ctx();
    c.archive = Some(an_archive());
    let inside = with_attrs(text("a.png"), attr::IN_ARCHIVE);
    assert!(find(&item_menu(&[inside], &c), "Copy the text in it").is_none());
    let online = with_attrs(text("a.png"), attr::CLOUD | attr::OFFLINE);
    assert!(
        find(&item_menu(&[online], &ctx()), "Copy the text in it").is_none(),
        "it isn't on the disk"
    );
}

#[test]
fn a_greyed_row_says_why() {
    let _guard = english();
    let mut c = ctx();
    c.archive = Some(an_archive());
    let inside = item_menu(&[with_attrs(text("a.txt"), attr::IN_ARCHIVE)], &c);
    for label in ["Cut", "Rename", "Delete"] {
        let row = find(&inside, label).unwrap_or_else(|| panic!("{label}"));
        assert_eq!(
            row.why_not.as_deref(),
            Some("Nothing changes inside an archive"),
            "{label}"
        );
    }
    assert_eq!(
        find(&inside, "Copy").map(|e| e.why_not.clone()),
        Some(None),
        "what works says nothing"
    );
    let shut = item_menu(&[with_attrs(text("a.txt"), attr::CLOSED)], &ctx());
    assert_eq!(
        find(&shut, "Cut").and_then(|e| e.why_not.as_deref()),
        Some("Windows keeps this folder closed")
    );
    // Nothing became enabled or disabled by saying why.
    assert_eq!(
        find(&item_menu(&[text("a.txt")], &ctx()), "Cut").map(|e| (e.disabled, e.why_not.clone())),
        Some((false, None))
    );
}

/// The explorer says of which folder everything can be taken out. Not of a link: that would empty the folder it leads to.
#[gpui_kit::test]
fn a_folders_menu_takes_everything_out_of_it_and_a_links_does_not(cx: &mut TestAppContext) {
    let _guard = english();
    let docs = folder("C:\\x", "docs");
    let link = FileEntry {
        attrs: attr::REPARSE_POINT,
        ..folder("C:\\x", "link")
    };
    let disk = host_disk();
    disk.folder("C:\\x", vec![docs.clone(), link]);
    let mut rig = rig_on(cx, &disk, "C:\\x");
    rig.opened_on("C:\\x\\link");
    assert!(find(&rig.ui.nodes(), "Take everything out of “link”").is_none());
    rig.ui.press("escape");
    rig.opened_on(DOCS);
    rig.ui.click("Take everything out of “docs”");
    assert_eq!(rig.ui.events(), [MenuEvent::TakeOut { folder: docs }]);
}

#[gpui_kit::test]
fn the_menu_of_a_usb_drive_ejects_it_and_no_other_place_offers_that(cx: &mut TestAppContext) {
    let _guard = english();
    let disk = host_disk();
    let of_kind = |path, label: &str, kind| Drive {
        label: label.into(),
        kind,
        ..drive(path)
    };
    let stick = of_kind("E:\\", "Photos", DriveKind::Removable);
    let films = of_kind("F:\\", "Films", DriveKind::External(2));
    let music = of_kind("G:\\", "Music", DriveKind::External(2));
    disk.set_drives(vec![drive("C:\\"), stick, films, music]);
    let mut rig = rig_on(cx, &disk, "C:\\x");
    let mut menu_of = |place: &str| {
        let (menus, place) = (rig.ui.menus.clone(), Location::parse(place));
        rig.ui.visual.update(|window, cx| {
            menus.update(cx, |m, cx| m.open_folder_menu(&place, at(100., 10.), window, cx));
        });
        rig.ui.frame();
        let ejects = |name: &&str| find(&rig.ui.nodes(), &format!("Safely eject {name}")).is_some();
        ["Photos (E:)", "Films (F:) and Music (G:)"].into_iter().find(ejects)
    };
    assert_eq!(menu_of("C:\\"), None);
    assert_eq!(menu_of("E:\\2026"), None);
    assert_eq!(menu_of("F:\\"), Some("Films (F:) and Music (G:)"));
    assert_eq!(menu_of("E:\\"), Some("Photos (E:)"));
    rig.ui.click("Safely eject Photos (E:)");
    rig.ui.frame();
    assert_eq!(disk.ejected(), ["E:\\"]);
}

/// Bug: it went by the panes' numbers, which stay with them when they are swapped.
#[gpui_kit::test]
fn of_two_compared_files_the_one_in_the_pane_that_reads_first_is_on_the_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = host_disk();
    disk.folder("C:\\y", vec![file("C:\\y", "alpha.txt", 1, 0)]);
    let mut rig = rig_on(cx, &disk, "C:\\x");
    let explorer = rig.ui.explorer.clone();
    let beside = explorer.update(&mut rig.ui.visual, |e, cx| {
        e.open_in_other_pane(Location::from_path("C:\\y"), None, cx)
    });
    rig.ui.visual.foreground_executor().block_test(beside);
    rig.ui.visual.run_until_parked();
    let mut left = || {
        rig.opened_on(ALPHA);
        let menu = rig.ui.nodes();
        let compare = find(&menu, "Compare with “alpha.txt” in the other pane").expect("the row");
        let Run::Ask(MenuEvent::Compare { left, .. }) = &compare.run else {
            panic!("{:?}", compare.run);
        };
        let left = left.clone();
        explorer.update(&mut rig.ui.visual, Explorer::swap_panes);
        left
    };
    assert_eq!([left(), left(), left()], [ALPHA, "C:\\y\\alpha.txt", ALPHA]);
}

/// Issue #148.
#[gpui_kit::test]
fn a_new_archive_is_offered_a_place_in_the_other_pane_where_it_can_be_made(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = host_disk();
    disk.folder("C:\\y", vec![]);
    disk.archive_folder("C:\\x\\pack.zip", "C:\\x\\pack.zip", vec![]);
    disk.archive_folder("C:\\x\\old.rar", "C:\\x\\old.rar", vec![]);
    let mut rig = rig_on(cx, &disk, "C:\\x");
    let explorer = rig.ui.explorer.clone();
    let mut is_offered_beside = |other: &str| {
        let beside = explorer.update(&mut rig.ui.visual, |e, cx| {
            e.open_in_other_pane(Location::from_path(other), None, cx)
        });
        rig.ui.visual.foreground_executor().block_test(beside);
        rig.ui.visual.run_until_parked();
        rig.opened_on(ALPHA);
        let menu = rig.ui.nodes();
        let row = find(submenu(&menu, "Compress to"), "Save it in the other pane");
        !row.expect("the row").disabled
    };
    let others = ["C:\\y", "C:\\x\\pack.zip", "C:\\x\\old.rar", "C:\\x"];
    assert_eq!(others.map(&mut is_offered_beside), [true, false, false, true]);
}

#[test]
fn a_dual_panes_rows_say_what_the_other_pane_cannot_do() {
    let _guard = english();
    let mut c = ctx();
    c.split = true;
    let menu = item_menu(&[text("a.txt")], &c);
    let copy = find(&menu, "Copy to the other pane").expect("the row");
    assert_eq!(
        copy.why_not.as_deref(),
        Some("The other pane shows nothing that can take items")
    );
    let mv = find(&menu, "Move to the other pane").expect("the row");
    assert_eq!(
        mv.why_not.as_deref(),
        Some("The other pane shows nothing that can take items")
    );
}

#[test]
fn a_folder_that_cannot_undo_says_so() {
    let _guard = english();
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &FolderCtx::default());
    assert_eq!(
        find(&menu, "Undo").and_then(|e| e.why_not.as_deref()),
        Some("Nothing to undo")
    );
    let mut c = FolderCtx::default();
    c.data.undo = Some(crate::explorer::UndoWhat::Copy(2));
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &c);
    assert_eq!(
        find(&menu, "Undo the copy of 2 items").map(|e| (e.disabled, e.why_not.clone())),
        Some((false, None))
    );
}

#[test]
fn a_folder_menu_in_a_search_or_an_archive_says_why_its_changes_are_off() {
    let _guard = english();
    let mut c = FolderCtx {
        view: Some(FolderView {
            find: true,
            ..FolderView::default()
        }),
        ..FolderCtx::default()
    };
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &c);
    assert_eq!(
        find(&menu, "New folder").and_then(|e| e.why_not.as_deref()),
        Some("Not while a search's results are shown")
    );
    c.view = Some(FolderView {
        archive: Some(an_archive()),
        ..FolderView::default()
    });
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &c);
    assert_eq!(
        find(&menu, "New folder").and_then(|e| e.why_not.as_deref()),
        Some("Nothing changes inside an archive")
    );
}

#[gpui_kit::test]
fn the_folders_own_menu_has_a_head_with_how_many_items_it_shows(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.open_background(at(100., 10.));
    let head = rig.head();
    assert_eq!(head.line(), "5 items");
    assert!(!head.title.is_empty());
    assert_eq!(head.badges, Vec::<spec::Badge>::new());
    assert!(matches!(&rig.ui.nodes()[1], Node::Strip(_)));
}

#[gpui_kit::test]
fn a_tiles_menu_has_a_head_with_no_count(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.open_folder(DOCS, at(100., 10.));
    let head = rig.head();
    assert_eq!(head.title, "docs");
    assert!(head.facts.is_empty(), "{head:?}");
}

const SETUP: &str = "C:\\apps\\setup.exe";

#[gpui_kit::test]
fn a_menu_waits_a_breath_for_what_is_being_found_out_and_opens_with_it(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\apps");
    rig.ui.select(&[SETUP]);
    // Nothing is known about the program yet: the menu asks at once, and isn't there in the same instant.
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_list_menu(0, Some(Path::new(SETUP)), Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
    assert!(!rig.ui.is_open(), "it waits a breath for what is being found out");
    // What is under it opens no tooltip from now until the menu closes: the pointer rests where the press was.
    let plain = |window: &mut Window, cx: &mut App| {
        let under = tooltip_under("setup.exe".into(), window, cx).entity_type();
        under == tooltip("setup.exe".into(), window, cx).entity_type()
    };
    assert!(rig.ui.visual.update(|_, cx| showing(cx)), "as good as open");
    assert!(!rig.ui.visual.update(plain), "no tooltip while a menu waits");
    let call = rig.fake.call_of(SETUP);
    assert_eq!(rig.fake.calls.borrow()[call].lane, Lane::Now);

    // The answers arrive within the breath, and the menu opens with what they say.
    rig.fake.send(
        call,
        SETUP,
        Part::Origin(Origin {
            host: "github.com".into(),
            blocked: true,
        }),
    );
    rig.fake
        .send(call, SETUP, Part::Signer(glint_model::aware::Signer::Unsigned));
    rig.ui.frame();
    rig.ui.visual.executor().advance_clock(Duration::from_millis(60));
    rig.ui.frame();
    assert!(rig.ui.is_open());
    let nodes = rig.ui.nodes();
    in_order(&labels(&nodes), &["Open", "# Program"]);
    assert!(
        find(&nodes, "Unblock").is_some(),
        "a file marked as downloaded can be unblocked"
    );
    assert!(
        !rig.fake.calls.borrow()[call].stop.load(Ordering::SeqCst),
        "and its run goes on while the menu is open"
    );
    assert!(!rig.ui.visual.update(plain), "nor while it is open");
    rig.ui.visual.update(|_, cx| menus.update(cx, MenuHost::close));
    rig.ui.frame();
    assert!(!rig.ui.visual.update(|_, cx| showing(cx)));
    assert!(rig.ui.visual.update(plain), "closed, a row says its name again");
}

#[gpui_kit::test]
fn a_right_click_on_what_the_pointer_was_resting_on_asks_what_is_left_for_now_and_waits(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\apps");
    rig.ui.select(&[SETUP]);
    // The pointer rested on the program: its questions went out on the quiet lane and aren't answered yet.
    let entry = file("C:\\apps", "setup.exe", 4_000_000, 0);
    rig.ui.visual.update(|_, cx| {
        aware::shared(cx).update(cx, |aware, cx| aware.look_ahead(std::slice::from_ref(&entry), cx));
    });
    assert_eq!(rig.fake.calls.borrow().len(), 1);
    assert_eq!(rig.fake.calls.borrow()[0].lane, Lane::Quiet);
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_list_menu(0, Some(Path::new(SETUP)), Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
    // The questions are asked again where they go first, and the menu waits for them.
    assert_eq!(rig.fake.calls.borrow().len(), 2);
    assert_eq!(rig.fake.calls.borrow()[1].lane, Lane::Now);
    assert!(!rig.ui.is_open());
    assert!(rig.ui.visual.update(|_, cx| showing(cx)));
}

/// Asks for the menu of the program, which waits its breath for what is being found out about it.
fn right_click_setup(rig: &mut Rig) {
    rig.ui.select(&[SETUP]);
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_list_menu(0, Some(Path::new(SETUP)), Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
    assert!(!rig.ui.is_open(), "it waits for what is being found out");
}

#[gpui_kit::test]
fn a_menu_opens_the_moment_everything_it_waits_for_is_known_not_when_the_breath_is_over(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\apps");
    right_click_setup(&mut rig);
    let call = rig.fake.call_of(SETUP);
    let origin = Part::Origin(Origin {
        host: "github.com".into(),
        blocked: true,
    });
    let known = [
        origin,
        Part::LockedBy(Vec::new()),
        Part::OpensWith("Notepad".into()),
        Part::Signer(glint_model::aware::Signer::Unsigned),
    ];
    for part in known {
        rig.fake.send(call, SETUP, part);
        rig.ui.frame();
        assert!(!rig.ui.is_open(), "one part is still to come");
    }
    // The last one, and not a millisecond of the breath has passed.
    rig.fake.send(call, SETUP, Part::Twins(Vec::new()));
    rig.ui.frame();
    assert!(rig.ui.is_open(), "all five were answered");
    let nodes = rig.ui.nodes();
    assert!(find(&nodes, "Unblock").is_some(), "{:?}", labels(&nodes));
}

#[gpui_kit::test]
fn a_menu_opens_when_the_run_ends_with_parts_that_cannot_be_known(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\apps");
    right_click_setup(&mut rig);
    let call = rig.fake.call_of(SETUP);
    // Part of it comes in, and the engine is done: what didn't come can't be known.
    rig.fake.send(call, SETUP, Part::OpensWith("Notepad".into()));
    rig.ui.frame();
    assert!(!rig.ui.is_open());
    rig.fake.senders.borrow_mut().clear();
    rig.ui.frame();
    assert!(
        rig.ui.is_open(),
        "nothing more will come, so the menu doesn't wait out the breath"
    );
}

#[gpui_kit::test]
fn a_menu_whose_answers_never_come_opens_when_the_breath_is_over_and_not_before(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\apps");
    right_click_setup(&mut rig);
    rig.ui
        .visual
        .executor()
        .advance_clock(LOOK_FIRST.saturating_sub(Duration::from_millis(1)));
    rig.ui.frame();
    assert!(!rig.ui.is_open());
    rig.ui.visual.executor().advance_clock(Duration::from_millis(2));
    rig.ui.frame();
    assert!(rig.ui.is_open());
}

#[gpui_kit::test]
fn the_open_folders_menu_waits_for_its_size_and_says_it_in_its_head(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_background_menu(0, Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
    assert!(
        !rig.ui.is_open(),
        "the folder is being asked about, and the menu waits for it"
    );
    let call = rig.fake.call_of("C:\\x");
    assert_eq!(rig.fake.calls.borrow()[call].lane, Lane::Now);
    // The index answers at once: 3 GB, 2 GB of it what a build left.
    let gb = 1024 * 1024 * 1024;
    let inside = glint_model::aware::Inside {
        files: 900,
        folders: 40,
        bytes: 3 * gb,
        junk: 2 * gb,
        done: true,
        from_index: true,
    };
    rig.fake.send(call, "C:\\x", Part::Inside(inside));
    rig.ui.frame();
    assert!(
        rig.ui.is_open(),
        "everything it waited for is known, with the breath not over"
    );
    let head = rig.head();
    assert!(
        head.line().contains("3.0 GB"),
        "the folder's size is in its head: {:?}",
        head.line()
    );
}

#[gpui_kit::test]
fn what_comes_in_after_the_folders_menu_is_open_goes_into_its_head(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_background_menu(0, Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui
        .visual
        .executor()
        .advance_clock(LOOK_FIRST + Duration::from_millis(5));
    rig.ui.frame();
    assert!(rig.ui.is_open(), "the breath is over");
    assert!(!rig.head().line().contains("MB"));
    let call = rig.fake.call_of("C:\\x");
    let inside = glint_model::aware::Inside {
        files: 4,
        folders: 1,
        bytes: 5 * 1024 * 1024,
        junk: 0,
        done: true,
        from_index: false,
    };
    rig.fake.send(call, "C:\\x", Part::Inside(inside));
    rig.ui.frame();
    assert!(rig.head().line().contains("5.0 MB"), "{:?}", rig.head().line());
}

#[gpui_kit::test]
fn a_menu_asked_for_while_another_waits_is_the_one_that_opens(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    let menus = rig.ui.menus.clone();
    // A right-click on a file (which waits a breath), then at once one on the empty part of the list.
    rig.ui.select(&[ALPHA]);
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_list_menu(0, Some(Path::new(ALPHA)), Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.select(&[]);
    rig.ui.open_background(at(300., 10.));
    rig.ui.visual.executor().advance_clock(Duration::from_millis(60));
    rig.ui.frame();
    assert!(rig.ui.is_open());
    assert!(
        find(&rig.ui.nodes(), "New folder").is_some(),
        "the folder's menu, not the file's"
    );
}

#[gpui_kit::test]
fn a_menu_asked_for_near_the_bottom_opens_upward_from_the_pointer(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.select(&[ALPHA]);
    rig.ui.open_menu(Some(ALPHA), Some(at(100., 650.)), false);
    let menu = rig.ui.menu_bounds("Item menu");
    assert!(menu.bottom() <= px(651.), "above the pointer: {menu:?}");
    assert!(menu.top() >= px(0.), "{menu:?}");
    assert!(menu.size.height <= px(526.), "{menu:?}");
    assert_eq!(menu.origin.x, px(100.), "the start edge is still at the pointer");
}

#[gpui_kit::test]
fn a_menu_asked_for_near_the_top_hangs_from_the_pointer(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.select(&[ALPHA]);
    rig.ui.open_menu(Some(ALPHA), Some(at(100., 30.)), false);
    let menu = rig.ui.menu_bounds("Item menu");
    assert_eq!((menu.origin.x, menu.origin.y), (px(100.), px(30.)));
}

#[gpui_kit::test]
fn a_menu_asked_for_at_the_right_edge_opens_toward_the_start_inside_the_window(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.select(&[ALPHA]);
    rig.ui.open_menu(Some(ALPHA), Some(at(980., 20.)), false);
    let menu = rig.ui.menu_bounds("Item menu");
    assert!(menu.right() <= px(981.), "{menu:?}");
    assert!(menu.left() >= px(0.), "{menu:?}");
}

#[gpui_kit::test]
fn no_right_click_menu_is_taller_than_the_cap(cx: &mut TestAppContext) {
    let _guard = english();
    let mut rig = rig(cx, "C:\\x");
    rig.ui.select(&[ALPHA]);
    rig.ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    assert!(rig.ui.menu_bounds("Item menu").size.height <= px(526.));
    rig.ui.press("escape");
    rig.ui.open_background(at(100., 10.));
    let height = rig
        .ui
        .visual
        .update(|window, _| window.find_all_by_role(Role::Menu)[0].bounds().size.height);
    assert!(height <= px(526.), "{height:?}");
}

/// A folder whose row in `C:\` and own menu share what Aware finds out.
const WORK: &str = "C:\\work";
/// `C:\work`'s date as its row in `C:\` says it.
const WORK_DATE: i64 = 1_764_000_000_000;

/// The host's disk with `C:\work` listed in `C:\`, its row there dated `date`.
fn work_disk(date: i64) -> FakeDisk {
    let disk = host_disk();
    disk.set_drives(vec![drive("C:\\")]);
    disk.folder(
        "C:\\",
        vec![FileEntry {
            modified: date,
            ..folder("C:\\", "work")
        }],
    );
    disk.folder(WORK, vec![file(WORK, "notes.txt", 10, 0)]);
    disk
}

/// What Aware found inside a folder: `mb` megabytes, counted to the end.
fn counted(mb: u64) -> Part {
    Part::Inside(glint_model::aware::Inside {
        files: 1,
        folders: 0,
        bytes: mb * 1024 * 1024,
        junk: 0,
        done: true,
        from_index: false,
    })
}

/// Right-clicks `C:\work`'s row in `C:\`, where the tab is: its count comes in, `mb` megabytes, the menu says it,
/// and the menu is closed.
fn count_works_row(rig: &mut Rig, mb: u64) {
    rig.ui.select(&[WORK]);
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_list_menu(0, Some(Path::new(WORK)), Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
    let call = rig.fake.call_of(WORK);
    rig.fake.send(call, WORK, counted(mb));
    rig.ui.frame();
    assert!(
        rig.head().line().contains(&format!("{mb}.0 MB")),
        "the row's menu says the count: {:?}",
        rig.head().line()
    );
    rig.ui.visual.update(|_, cx| menus.update(cx, MenuHost::close));
    rig.ui.frame();
}

/// Opens `path` in the tab, as a double-click on its row does.
fn go_to(rig: &mut Rig, path: &str) {
    let explorer = rig.ui.explorer.clone();
    rig.ui.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| e.navigate(Location::parse(path), NavOptions::default(), cx));
    });
    rig.ui.frame();
}

/// Asks for the folder's own menu as a right-click on the empty part of the list does, and runs what is ready,
/// without the breath going by.
fn right_click_background(rig: &mut Rig) {
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|window, cx| {
        menus.update(cx, |m, cx| {
            m.open_background_menu(0, Some(at(100., 10.)), false, window, cx);
        });
    });
    rig.ui.frame();
}

#[gpui_kit::test]
fn a_folders_row_and_its_own_menu_share_one_count(cx: &mut TestAppContext) {
    let _guard = english();
    let disk = work_disk(WORK_DATE);
    let mut rig = rig_on(cx, &disk, "C:\\");
    count_works_row(&mut rig, 5);
    go_to(&mut rig, WORK);
    let asked = rig.fake.calls.borrow().len();
    right_click_background(&mut rig);
    assert!(
        rig.ui.is_open(),
        "nothing is left to find out, so the menu doesn't wait out the breath"
    );
    assert_eq!(rig.fake.calls.borrow().len(), asked, "the folder isn't counted again");
    assert!(
        rig.head().line().contains("5.0 MB"),
        "the row's count is in the folder's own head: {:?}",
        rig.head().line()
    );
}

#[gpui_kit::test]
fn a_folder_that_changed_since_its_row_was_counted_is_counted_again_for_its_own_menu(cx: &mut TestAppContext) {
    let _guard = english();
    let disk = work_disk(WORK_DATE);
    let mut rig = rig_on(cx, &disk, "C:\\");
    count_works_row(&mut rig, 5);
    go_to(&mut rig, WORK);
    // A file pasted into the folder moves its date.
    disk.folder(
        "C:\\",
        vec![FileEntry {
            modified: WORK_DATE + 60_000,
            ..folder("C:\\", "work")
        }],
    );
    let asked = rig.fake.calls.borrow().len();
    right_click_background(&mut rig);
    assert!(!rig.ui.is_open(), "it waits for the new count");
    assert_eq!(rig.fake.calls.borrow().len(), asked + 1, "the folder is counted again");
    let call = asked;
    assert_eq!(rig.fake.calls.borrow()[call].paths, [WORK]);
    assert_eq!(rig.fake.calls.borrow()[call].lane, Lane::Now);
    // The breath ends before the new count does: the count from before the change isn't said.
    rig.ui
        .visual
        .executor()
        .advance_clock(LOOK_FIRST + Duration::from_millis(5));
    rig.ui.frame();
    assert!(rig.ui.is_open());
    assert!(!rig.head().line().contains("MB"), "{:?}", rig.head().line());
    rig.fake.send(call, WORK, counted(7));
    rig.ui.frame();
    assert!(rig.head().line().contains("7.0 MB"), "{:?}", rig.head().line());
}

#[gpui_kit::test]
fn a_folders_date_read_after_the_breath_still_brings_its_rows_count_into_the_head(cx: &mut TestAppContext) {
    let _guard = english();
    let disk = work_disk(WORK_DATE);
    let mut rig = rig_on(cx, &disk, "C:\\");
    count_works_row(&mut rig, 5);
    go_to(&mut rig, WORK);
    // The folder's date is slow to read, as on a disk that is waking up.
    let read = disk.hold_row(WORK);
    let asked = rig.fake.calls.borrow().len();
    right_click_background(&mut rig);
    assert!(!rig.ui.is_open(), "it waits a breath for the date");
    rig.ui
        .visual
        .executor()
        .advance_clock(LOOK_FIRST + Duration::from_millis(5));
    rig.ui.frame();
    assert!(rig.ui.is_open(), "the breath is over");
    assert!(
        !rig.head().line().contains("MB"),
        "nothing is known before the date: {:?}",
        rig.head().line()
    );
    drop(read);
    rig.ui.frame();
    assert!(
        rig.head().line().contains("5.0 MB"),
        "the row's count comes in with the date: {:?}",
        rig.head().line()
    );
    assert_eq!(rig.fake.calls.borrow().len(), asked, "and nothing is asked again");
}
