//! The pane: what it shows for nothing, one item and several, how long the old preview stays, and its width.

use super::*;
use crate::components::file_grid::labeled_in;
use crate::components::preview::{has_room, pane_width, quick_look, should_show, toggle_pane};
use crate::components::row_facts::fake;
use crate::explorer::{FileOp, tags};
use crate::{t, theme};
use glint_model::marks::Marks;
use glint_model::paths::base_name;
use gpui_kit::{ScrollDelta, size};

#[gpui_kit::test]
fn nothing_selected_shows_the_folders_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    assert_eq!(env.shown(), Shown::Nothing);
    assert!(env.has("Select a file to preview it"));
    assert!(env.has("25 items"), "the folder's item count is said");
    assert!(env.entry_view().is_none());
    // The pane is a named region.
    assert!(env.has("Preview pane"));
}

#[gpui_kit::test]
fn the_folder_on_the_card_is_in_the_color_of_its_label_and_follows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let backend = fake::MarksBackend::with(&[]);
    let hub: Arc<dyn tags::Backend> = backend.clone();
    cx.update(|cx| {
        tags::init_with(cx, hub);
        row_facts::init_with(cx, fake::Media::with(vec![]));
    });
    let mut env = setup(cx);
    let is_red = |env: &mut Env| testing::has_id(&mut env.visual, labeled_in(theme::label_tone(0x00ef_4444)));
    assert!(!is_red(&mut env));
    let red = testing::marks(Some("Red"), &[], None);
    let folder = env.folder.clone();
    env.visual.update(|_, cx| backend.change(&folder, red, cx));
    env.until("a red folder", is_red);
    env.visual.update(|_, cx| backend.change(&folder, Marks::default(), cx));
    env.until("an ordinary folder", |env| !is_red(env));
}

/// Issue #140.
#[gpui_kit::test]
fn the_folder_on_the_card_has_the_icon_it_was_given_in_windows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    assert!(!testing::has_given_icon(&mut env.visual));
    testing::give_icon(&env.disk, &env.folder);
    env.explorer.update(&mut env.visual, Explorer::look_again);
    env.until("its icon", |env| testing::has_given_icon(&mut env.visual));
}

/// The card counts the items of a folder that has been read. Of one whose first listing is on its way it says the
/// name alone: "0 items" would be said of a folder that has some.
#[gpui_kit::test]
fn the_folders_card_counts_no_items_before_the_folder_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    assert!(env.has("25 items"));
    // A tab opens on the folder in it, which is empty, and the read of that one is held back.
    let inside = env.path("sub");
    let held = env.disk.hold(&inside);
    env.explorer.update(&mut env.visual, |e, cx| {
        e.new_tab(Some(Location::from_path(&inside)), cx);
    });
    env.visual.run_until_parked();
    assert!(env.has("Select a file to preview it"), "the card of the tab in front");
    assert!(!env.has("25 items"), "the tab before is not what the card is about");
    assert!(!env.has("0 items"), "nothing is counted yet");
    drop(held);
    env.until("the folder is read", |env| env.has("0 items"));
}

/// Nor does the card count what a search has found while it has found nothing and is still looking.
#[gpui_kit::test]
fn the_folders_card_counts_no_items_while_a_search_has_found_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    assert!(env.has("25 items"));
    let live = env.disk.live_find("rep");
    env.explorer.update(&mut env.visual, |e, cx| {
        e.run_find("rep", &explorer::Wider::default(), cx).detach();
    });
    env.visual.run_until_parked();
    assert!(!env.has("25 items"), "the card is about what was found");
    assert!(!env.has("0 items"), "nothing is counted while it looks");
    let ended = explorer::Found::Finished {
        count: 0,
        elapsed: 1.,
        limited: false,
        fuzzy: false,
    };
    live.try_send(ended).expect("the search listens");
    env.until("the search has ended", |env| env.has("0 items"));
}

/// Bug: the card said of the folder that it has as many items as the search had found below it.
#[gpui_kit::test]
fn the_card_of_a_search_is_named_by_its_words_and_that_of_the_flat_view_by_its_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let name = base_name(&env.folder).to_owned();
    assert!(env.has(&name) && env.has("25 items"));
    env.explorer.update(&mut env.visual, |e, cx| {
        e.run_find("notes", &explorer::Wider::default(), cx).detach();
    });
    env.until("the search has ended", |env| env.has("“notes”"));
    assert!(env.has("Search results") && env.has("1 item"));
    assert!(!env.has(&name));
    env.explorer
        .update(&mut env.visual, |e, cx| e.toggle_flat_view(cx).detach());
    env.until("all files are listed", |env| env.has(&name));
    assert!(!env.has("Search results"));
}

#[gpui_kit::test]
fn an_archive_that_is_open_has_its_own_picture_on_the_card_and_the_folders_in_it_have_a_folders(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let pack = r"C:\x\pack.zip";
    let inside = format!(r"{pack}\docs");
    env.disk.archive_folder(pack, pack, vec![folder(pack, "docs")]);
    env.disk.archive_folder(&inside, pack, Vec::new());
    for (path, is_archive) in [(pack, true), (inside.as_str(), false)] {
        env.explorer.update(&mut env.visual, |e, cx| {
            e.navigate(Location::parse(path), NavOptions::default(), cx);
        });
        env.until("the card is about it", |env| env.has(base_name(path)));
        let summary = env.pane.read_with(&env.visual, |pane, _| pane.summary().clone());
        assert_eq!((summary.is_archive, summary.path.as_str()), (is_archive, path));
    }
}

/// Bug: a file's preview started 70 ms after every click, the wait that keeps a run of selections from loading each
/// file it passes.
#[gpui_kit::test]
fn one_file_is_shown_at_once_after_a_rest_and_one_of_a_run_once_it_has_rested(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let select = |env: &mut Env, name: &str| {
        let path = env.path(name);
        env.explorer
            .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        env.visual.run_until_parked();
    };
    let shows = |env: &mut Env, name: &str| matches!(env.shown(), Shown::One(ref entry) if entry.name == name);
    select(&mut env, "readme.md");
    assert!(shows(&mut env, "readme.md"), "a click after a rest waits for nothing");
    select(&mut env, "data.json");
    select(&mut env, "notes.txt");
    assert!(shows(&mut env, "readme.md"), "arrowing past a file doesn't load it");
    env.settle();
    assert!(matches!(env.shown(), Shown::One(ref entry) if entry.name == "notes.txt"));
    assert_eq!(env.body(), Some(Body::Text));
    assert_eq!(env.header().as_deref(), Some("notes.txt"));
    // The details under it, on a line: type, size, date, place.
    assert!(env.has(&format!("Location: {}", env.folder)));
    let line = testing::by_id(&mut env.visual, "preview-details-brief");
    assert!(
        line.label().is_some_and(|said| said.contains("200 B")),
        "{:?}",
        line.label()
    );
    // The start of the file is text, so the text previewer is up behind the probe.
    let probe = env.body_as::<TextProbe>().expect("text goes through the probe");
    probe.read_with(&env.visual, |probe, _| {
        assert!(matches!(probe.state(), Probed::Text(_)));
    });
    assert_eq!(env.fake.count("text "), 2, "the two files shown are read once each");
}

/// A pane made over a selected file shows it from its first frame: the selection rested before there was a pane,
/// and the folder's card would be there for a moment otherwise.
#[gpui_kit::test]
fn a_pane_made_over_a_selected_file_shows_it_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    let made = env
        .visual
        .update(|window, cx| cx.new(|cx| PreviewPane::new(window, cx)));
    let shown = made.read_with(&env.visual, |pane, _| pane.shown().clone());
    assert!(
        matches!(shown, Shown::One(ref entry) if entry.name == "notes.txt"),
        "{shown:?}"
    );
}

#[gpui_kit::test]
fn clearing_the_selection_brings_the_folders_card_back_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    assert!(env.entry_view().is_some());
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.visual.run_until_parked();
    assert_eq!(env.shown(), Shown::Nothing);
    assert!(env.entry_view().is_none());
    assert!(env.has("Select a file to preview it"));
}

#[gpui_kit::test]
fn several_items_show_a_deck_and_their_totals(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let paths = [env.path("sub"), env.path("notes.txt"), env.path("readme.md")];
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection(paths.iter().map(String::as_str), None, None, cx);
    });
    env.settle();
    let Shown::Many(many) = env.shown() else {
        panic!("several items are selected");
    };
    assert_eq!((many.count, many.folders, many.files, many.bytes), (3, 1, 2, 500));
    assert!(many.writable);
    assert_eq!(many.deck.len(), 3);
    assert!(env.has("3 selected items"));
    assert!(env.has("1 folder and 2 files · 500 B"));
    // The count takes the language's forms, so the pseudo-language words the whole of it.
    pseudo_has(&mut env, || glint_model::format::plural(3, "selected item"));
    let labels: [fn() -> SharedString; 4] = [
        || t!("Selected items"),
        || t!("Rename"),
        || t!("Zip"),
        || t!("More actions"),
    ];
    for label in labels {
        pseudo_has(&mut env, || label().to_string());
    }
    // Rename is offered for items on disk.
    assert!(env.has_id("preview-rename"));
}

#[gpui_kit::test]
fn two_files_selected_can_be_compared_from_the_pane_and_from_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (a, b) = (env.path("notes.txt"), env.path("readme.md"));
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection([a.as_str(), b.as_str()], Some(Path::new(&a)), Some(Path::new(&a)), cx);
    });
    env.settle();
    assert!(matches!(env.shown(), Shown::Many(_)));
    assert!(env.has_id("preview-compare") && env.has_id("preview-zip") && env.has_id("preview-rename"));
    // Quick Look shows the focused one, with the pair to compare in its header.
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    let frame = ql.read_with(&env.visual, QuickLook::view);
    let pair = frame
        .read_with(&env.visual, |v, _| v.compare_pair().cloned())
        .expect("a pair");
    assert_eq!((pair.left.as_str(), pair.right.as_str()), (a.as_str(), b.as_str()));
    assert!(env.has("Compare “notes.txt” and “readme.md”"));
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    // The pane's Compare opens the two files side by side.
    env.click("preview-compare");
    assert!(env.dialog_open(), "the comparison opened");
}

/// Another selection is seen as one even where it is as long as the last and starts with the same item.
#[gpui_kit::test]
fn a_selection_of_as_many_other_items_is_shown_in_place_of_the_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    for (other, total) in [("readme.md", 500), ("data.json", 600)] {
        let paths = [env.path("notes.txt"), env.path(other)];
        env.explorer.update(&mut env.visual, |e, cx| {
            e.set_selection(paths.iter().map(String::as_str), None, None, cx);
        });
        env.settle();
        assert!(
            matches!(env.shown(), Shown::Many(ref many) if many.bytes == total),
            "{other}"
        );
    }
}

#[gpui_kit::test]
fn a_folder_in_the_selection_leaves_compare_out_and_zip_packs_the_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let paths = [env.path("sub"), env.path("notes.txt")];
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection(paths.iter().map(String::as_str), None, None, cx);
    });
    env.settle();
    assert!(env.has_id("preview-zip"));
    assert!(!env.has_id("preview-compare"), "a folder can't be compared");
    env.click("preview-zip");
    env.until("the zip was asked for", |env| !env.disk.compressions().is_empty());
    let (request, _) = env.disk.compressions().remove(0);
    assert_eq!(request.format, CompressFormat::Zip);
    assert_eq!(request.paths.len(), 2);
}

#[gpui_kit::test]
fn what_cannot_be_done_with_several_items_is_off_and_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let names = ["Compare", "Rename", "Zip"];
    let states = |env: &mut Env| {
        names.map(|name| {
            let button = env.element(name);
            (button.disabled() == Some(true), button.description().map(str::to_owned))
        })
    };
    let each = |off: bool, why: Option<&str>| names.map(|_| (off, why.map(str::to_owned)));
    env.select_all_of(&["notes.txt", "readme.md"]);
    assert_eq!(states(&mut env), each(false, None));
    let why = "Not for items in an archive, the Recycle Bin or a closed folder";
    for other in ["inside.txt", "gone.txt"] {
        env.select_all_of(&[other, "notes.txt"]);
        assert_eq!(states(&mut env), each(true, Some(why)), "{other}");
    }
}

/// A server's shares have no marks to show, there is no measuring them all, and the server itself renames them.
#[gpui_kit::test]
fn a_servers_shares_have_no_marks_or_sizes_and_say_who_changes_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let nas = r"\\nas";
    env.folder = nas.to_owned();
    env.disk.folder(nas, vec![folder(nas, "films"), folder(nas, "photos")]);
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::from_path(nas), NavOptions::default(), cx);
    });
    env.settle();
    env.select("films");
    let share = env.entry_view().expect("a share has a preview");
    assert!(share.read_with(&env.visual, |v, _| v.marks().is_none()));
    assert!(!env.has("Calculate folder sizes"));
    env.select_all_of(&["films", "photos"]);
    assert!(matches!(env.shown(), Shown::Many(ref many) if !many.takes_marks));
    let why = "Shared folders are added, renamed and removed on nas itself";
    for name in ["Rename", "Zip"] {
        let button = env.element(name);
        assert_eq!(
            (button.disabled(), button.description()),
            (Some(true), Some(why)),
            "{name}"
        );
    }
}

/// The deck fans out from where its line starts: in Arabic the first item's card is at the right.
#[gpui_kit::test]
fn the_deck_is_mirrored_for_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    for names in [
        &["notes.txt", "readme.md"][..],
        &["notes.txt", "readme.md", "data.json"],
        &["notes.txt", "readme.md", "data.json", "photo.bmp", "pack.zip"],
    ] {
        env.select_all_of(names);
        let mut lefts = |rtl: bool| -> Vec<Pixels> {
            testing::set_rtl(rtl);
            env.visual.update(|window, cx| {
                window.refresh();
                window.render_frame(cx);
                let middle = window.viewport_size().width / 2.;
                let cards = (0..names.len().min(3)).map(|i| window.find(("preview-deck-card", i)).bounds());
                // How far each card's middle is from the pane's.
                cards.map(|card| card.center().x - middle).collect()
            })
        };
        let (english, arabic) = (lefts(false), lefts(true));
        testing::set_rtl(false);
        assert!(english.is_sorted(), "{english:?}");
        let mirrored: Vec<Pixels> = english.iter().map(|x| -*x).collect();
        assert_eq!(arabic, mirrored);
        // Those that have no card are counted.
        assert_eq!(env.has_id("preview-deck-more"), names.len() > 3);
    }
}

#[gpui_kit::test]
fn two_files_are_told_apart_by_their_dates_and_sizes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    for (names, told) in [
        (&["notes.txt", "readme.md"][..], true),
        (&["notes.txt", "readme.md", "photo.bmp"][..], false),
    ] {
        env.select_all_of(names);
        assert_eq!(
            env.has("“readme.md” is 1 min 40 s newer and 100 B bigger"),
            told,
            "{names:?}"
        );
        assert_eq!(env.has_id("preview-many-differ"), told, "{names:?}");
    }
}

#[gpui_kit::test]
fn the_menu_of_several_items_opens_copies_and_shows_all_of_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let names = ["notes.txt", "readme.md"];
    let paths = names.map(|name| env.path(name));
    env.select_all_of(&names);
    let rows = ["Open 2 items", "Show in File Explorer", "Copy paths"];
    env.click("preview-many-more");
    assert!(rows.iter().all(|row| env.has(row)));
    let button = testing::by_id(&mut env.visual, "preview-many-more");
    assert_eq!(button.expanded(), Some(true));
    env.press("escape");
    assert!(!env.has(rows[0]), "Escape puts it away");
    // With the right button anywhere on the card, and by key.
    env.right_click("preview-many-title");
    env.choose("Copy paths");
    assert_eq!(testing::clipboard_text(&mut env.visual), Some(paths.join("\r\n")));
    env.focus_first();
    env.press("shift-f10");
    env.choose("Show in File Explorer");
    assert_eq!(env.disk.revealed(), [paths.map(PathBuf::from).to_vec()]);
    // Each file opens with its app: these have none here, and say so.
    let refused = Rc::new(RefCell::new(Vec::new()));
    let seen = refused.clone();
    env.visual.update(|_, cx| {
        cx.subscribe(&env.explorer, move |_, event: &explorer::ExplorerEvent, _| {
            if let explorer::ExplorerEvent::Notice(explorer::Notice::CouldNotOpenFile { path, .. }) = event {
                seen.borrow_mut().push(path.clone());
            }
        })
        .detach();
    });
    env.click("preview-many-more");
    env.choose("Open 2 items");
    let mut refused = refused.take();
    refused.sort();
    assert_eq!(refused, names.map(|name| env.path(name)));
}

#[gpui_kit::test]
fn several_items_in_the_recycle_bin_go_back_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_folder("bin", |dir| {
        ["a.txt", "b.txt"]
            .map(|name| FileEntry {
                attrs: attr::RECYCLED,
                origin: Some(r"C:\Users\a\Documents".into()),
                ..file(dir, name, 10, 1)
            })
            .to_vec()
    });
    env.select_all_of(&["a.txt", "b.txt"]);
    env.click("preview-many-more");
    assert!(env.has("Restore") && !env.has("Show in File Explorer"));
    env.choose("Copy original paths");
    let original = [r"C:\Users\a\Documents\a.txt", r"C:\Users\a\Documents\b.txt"];
    assert_eq!(testing::clipboard_text(&mut env.visual), Some(original.join("\r\n")));
    let paths: Vec<PathBuf> = ["a.txt", "b.txt"].map(|name| env.path(name).into()).to_vec();
    env.click("preview-many-more");
    env.choose("Restore");
    let ops = env.disk.ops();
    let [FileOp::Restore { items, .. }] = &ops[..] else {
        panic!("one restore of both: {ops:?}");
    };
    assert_eq!(items.iter().map(|item| item.path.clone()).collect::<Vec<_>>(), paths);
}

/// In a low window the card scrolls: nothing of it is out of reach.
#[gpui_kit::test]
fn the_card_of_several_items_scrolls_where_there_is_no_room_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select_all_of(&["notes.txt", "readme.md"]);
    let top = |env: &mut Env| {
        testing::by_id(&mut env.visual, ("preview-deck-card", 0usize))
            .bounds()
            .top()
    };
    let roomy = top(&mut env);
    env.visual.simulate_resize(size(px(300.), px(160.)));
    env.visual.run_until_parked();
    let low = top(&mut env);
    assert!(low > px(0.) && low < roomy, "from the top on: {low:?}");
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.scroll("preview-many", ScrollDelta::Pixels(point(px(0.), px(-80.))), cx);
    });
    env.visual.run_until_parked();
    assert!(top(&mut env) < low, "and the rest of it is a scroll away");
}

/// In a narrow pane a word too long for the marks' card ends in an ellipsis: Russian's for a comment stuck out of it.
#[gpui_kit::test]
fn the_marks_of_several_items_keep_to_their_card_in_a_narrow_pane(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select_all_of(&["notes.txt", "readme.md"]);
    env.visual.simulate_resize(size(px(140.), px(700.)));
    env.visual.run_until_parked();
    for language in [Language::En, Language::De, Language::Ru] {
        speaking(language, || {
            env.visual.update(|window, _| window.refresh());
            let block = testing::bounds_of(&mut env.visual, "preview-many-marks-block");
            let comment = testing::bounds_of(&mut env.visual, "preview-many-marks-add-comment");
            assert!(
                comment.left() >= block.left() && comment.right() <= block.right(),
                "{language:?}: {comment:?} in {block:?}"
            );
            if language == Language::Ru {
                assert_eq!(comment.size.width, block.size.width, "it takes all the width there is");
            }
        });
    }
}

#[gpui_kit::test]
fn the_pane_shows_for_folders_and_searches_but_not_a_bare_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    assert!(env.visual.update(|_, cx| should_show(cx)));
    // The setting off.
    env.visual.update(|_, cx| toggle_pane(cx));
    assert!(!env.visual.update(|_, cx| should_show(cx)));
    env.visual.update(|_, cx| toggle_pane(cx));
    assert!(env.visual.update(|_, cx| should_show(cx)));
    // This PC has nothing to preview.
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::Place(Place::ThisPc), NavOptions::default(), cx);
    });
    env.visual.run_until_parked();
    assert!(!env.visual.update(|_, cx| should_show(cx)));
}

#[test]
fn the_panes_width_follows_the_saved_width_inside_its_limits() {
    let rem = 16.;
    let near = |got: f32, want: f32| assert!((got - want).abs() < 0.01, "{got} is not {want}");
    // Unsaved: 28% of the container, at most 28 rem.
    near(pane_width(None, 1000., rem, false), 280.);
    near(pane_width(None, 3000., rem, false), 448.);
    // Saved: kept, unless it leaves the list less than its share (14 rem here) or goes past 60%.
    near(pane_width(Some(400.), 1200., rem, false), 400.);
    near(pane_width(Some(2000.), 1200., rem, false), 720.);
    near(pane_width(Some(2000.), 800., rem, false), 480.);
    near(pane_width(Some(2000.), 500., rem, false), 276.);
    // A narrow container: the minimum, 16 rem, or what is left, wins.
    near(pane_width(Some(100.), 1200., rem, false), 256.);
    near(pane_width(Some(100.), 400., rem, false), 176.);
    // From md the list keeps 30 rem.
    near(pane_width(Some(2000.), 1000., rem, true), 520.);
    // Under 10 rem beside the list's 14 it would show nothing.
    assert!(has_room(384., rem) && !has_room(383., rem));
}

#[test]
fn resolve_tells_one_item_from_several_and_ignores_what_is_gone() {
    use crate::explorer::{Rows, Selection};
    use std::sync::Arc;
    let rows = Rows::identity(Arc::from(vec![
        folder(r"C:\x", "a"),
        file(r"C:\x", "b.txt", 100, 20),
        file(r"C:\x", "c.txt", 50, 10),
        file(r"C:\x", "d.txt", 1, 0),
    ]));
    assert_eq!(resolve(&rows, &Selection::default()), Shown::Nothing);
    let one = resolve(&rows, &Selection::of([r"C:\x\b.txt"].map(Path::new)));
    assert!(matches!(one, Shown::One(ref e) if e.name == "b.txt"));
    // A path the rows don't have (a filter hides it) is nothing.
    assert_eq!(
        resolve(&rows, &Selection::of([r"C:\x\gone.txt"].map(Path::new))),
        Shown::Nothing
    );
    let Shown::Many(many) = resolve(
        &rows,
        &Selection::of([r"C:\x\a", r"C:\x\b.txt", r"C:\x\c.txt", r"C:\x\d.txt"].map(Path::new)),
    ) else {
        panic!("four items");
    };
    assert_eq!((many.count, many.folders, many.files, many.bytes), (4, 1, 3, 151));
    // Dates: those with one only.
    assert_eq!((many.oldest, many.newest), (10, 20));
    assert_eq!(many.deck.len(), 3);
    assert_eq!(many.paths.len(), 4);
    // Two selected but one of them hidden: the one left.
    let left = resolve(&rows, &Selection::of([r"C:\x\b.txt", r"C:\x\gone.txt"].map(Path::new)));
    assert!(matches!(left, Shown::One(ref e) if e.name == "b.txt"));
}

/// While a selection is dragged over a list the pane says what it comes to: each is worked out after the one before it,
/// and of those that come meanwhile only the newest.
#[gpui_kit::test]
fn a_growing_selection_shows_its_totals_as_it_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let names: Vec<String> = (0..20).map(|n| format!("{n:02}.txt")).collect();
    env.open_folder("many", |dir| names.iter().map(|name| file(dir, name, 10, 1)).collect());
    let counts = Rc::new(RefCell::new(Vec::new()));
    let seen = counts.clone();
    env.visual.update(|_, cx| {
        cx.observe(&env.pane, move |pane, cx| {
            if let Shown::Many(many) = pane.read(cx).shown() {
                seen.borrow_mut().push(many.count);
            }
        })
        .detach();
    });
    let paths: Vec<String> = names.iter().map(|name| env.path(name)).collect();
    for count in 2..=20 {
        env.explorer.update(&mut env.visual, |e, cx| {
            e.set_selection(paths[..count].iter().map(String::as_str), None, None, cx);
        });
        // One task's turn between two steps of the drag: working a selection out takes longer than that.
        env.executor.tick();
    }
    env.visual.run_until_parked();
    let counts = counts.take();
    assert_eq!(counts.last(), Some(&20), "{counts:?}");
    assert!(counts.len() >= 3, "the totals followed the drag: {counts:?}");
    assert!(counts.len() < 19, "not each step was worked out: {counts:?}");
    assert!(
        counts.is_sorted(),
        "an older selection never came after a newer one: {counts:?}"
    );
}

#[gpui_kit::test]
fn one_item_selected_after_several_still_rests_before_it_is_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let paths = [env.path("notes.txt"), env.path("readme.md")];
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection(paths.iter().map(String::as_str), None, None, cx);
    });
    // The two are being worked out when one of them is left.
    env.executor.tick();
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&paths[0])), cx));
    env.visual.run_until_parked();
    assert_eq!(env.shown(), Shown::Nothing, "neither the two nor the one yet");
    env.settle();
    assert_eq!(env.shown_name().as_deref(), Some("notes.txt"));
}

/// The items' Marks block goes on from one selection to the next, with the keyboard where it is.
#[gpui_kit::test]
fn a_growing_selection_keeps_its_marks_block(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let paths = ["notes.txt", "readme.md", "data.json"].map(|name| env.path(name));
    let block = |env: &mut Env, count: usize| {
        env.explorer.update(&mut env.visual, |e, cx| {
            e.set_selection(paths[..count].iter().map(String::as_str), None, None, cx);
        });
        env.settle();
        env.pane
            .read_with(&env.visual, |pane, _| pane.marks().map(Entity::entity_id))
    };
    let two = block(&mut env, 2);
    assert!(two.is_some());
    assert_eq!(block(&mut env, 3), two);
    // None for what isn't on disk, and a new one after it.
    let binned = env.path("gone.txt");
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection([paths[0].as_str(), binned.as_str()], None, None, cx);
    });
    env.settle();
    assert!(env.pane.read_with(&env.visual, |pane, _| pane.marks().is_none()));
    assert!(block(&mut env, 2).is_some());
}

/// A picture on its way is laid out unseen under the preview on screen: what is pressed is the one on screen's.
#[gpui_kit::test]
fn a_press_while_the_next_picture_gets_ready_is_the_preview_on_screens_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files(
        "pictures",
        &[("a.bmp", &bmp(4, 2, [1, 2, 3])), ("b.bmp", &bmp(4, 2, [4, 5, 6]))],
    );
    env.select("a.bmp");
    let (_release, gate) = async_channel::bounded::<()>(1);
    *env.fake.media_gate.borrow_mut() = Some(gate);
    env.select_without_settling("b.bmp");
    let coming = env
        .pane
        .read_with(&env.visual, |pane, cx| pane.incoming(cx).cloned())
        .expect("the next picture is on its way");
    let buttons = env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find_all("preview-more")
    });
    assert_eq!(buttons.len(), 2, "both are laid out, in one place");
    env.visual
        .simulate_click(buttons[0].bounds().center(), Modifiers::default());
    let open =
        |env: &mut Env, view: &Entity<EntryView>| !view.read_with(&env.visual, EntryView::menu_labels).is_empty();
    let shown = env.entry_view().expect("a preview is on screen");
    assert!(open(&mut env, &shown), "the menu of the one on screen opened");
    assert!(!open(&mut env, &coming), "and not that of the one behind it");
}

impl Env {
    /// Selects all the items with these names, and lets the pane settle on them.
    fn select_all_of(&mut self, names: &[&str]) {
        let paths: Vec<String> = names.iter().map(|name| self.path(name)).collect();
        self.explorer.update(&mut self.visual, |e, cx| {
            e.set_selection(paths.iter().map(String::as_str), None, None, cx);
        });
        self.settle();
    }

    /// Selects one item and lets only the pane's rest pass: the new preview is made and may still be waiting.
    pub(in crate::components::preview) fn select_without_settling(&mut self, name: &str) {
        let path = self.path(name);
        self.explorer
            .update(&mut self.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        self.executor.advance_clock(Duration::from_millis(80));
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }

    pub(in crate::components::preview) fn shown_name(&mut self) -> Option<String> {
        let view = self.entry_view()?;
        Some(view.read_with(&self.visual, |v, _| v.entry().name.clone()))
    }

    fn incoming_name(&mut self) -> Option<String> {
        let view = self
            .pane
            .read_with(&self.visual, |pane, cx| pane.incoming(cx).cloned())?;
        Some(view.read_with(&self.visual, |v, _| v.entry().name.clone()))
    }
}

#[gpui_kit::test]
fn the_old_preview_stays_until_the_next_one_has_its_details(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_details();
    env.select("notes.txt");
    assert_eq!(env.shown_name().as_deref(), Some("notes.txt"));
    *env.fake.media.borrow_mut() = Some(Media {
        rows: vec![("Camera", "Canon EOS".into())],
        ..Media::default()
    });
    let (release, gate) = async_channel::bounded(1);
    *env.fake.media_gate.borrow_mut() = Some(gate);
    env.select_without_settling("photo.bmp");
    // The picture is decoded, but its details are not in: the text is still what the pane shows, whole.
    assert_eq!(
        env.shown_name().as_deref(),
        Some("notes.txt"),
        "no empty frame between two files"
    );
    assert_eq!(env.incoming_name().as_deref(), Some("photo.bmp"));
    assert!(env.has("Preview of notes.txt"));
    // The details arrive: the picture takes its place at once, with them.
    release.try_send(()).expect("the gate opens");
    env.visual.run_until_parked();
    assert_eq!(env.shown_name().as_deref(), Some("photo.bmp"));
    assert_eq!(env.incoming_name(), None, "nothing is held any more");
    env.visual.update(TestWindowExt::render_frame);
    assert!(env.has("Camera: Canon EOS"), "the rows are there on the first frame");
}

#[gpui_kit::test]
fn the_old_preview_is_held_for_a_moment_only(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    let (_release, gate) = async_channel::bounded::<()>(1);
    *env.fake.media_gate.borrow_mut() = Some(gate);
    env.select_without_settling("photo.bmp");
    assert_eq!(env.shown_name().as_deref(), Some("notes.txt"));
    // Never ready: after the hold the new preview shows as it is.
    env.executor.advance_clock(Duration::from_millis(160));
    env.visual.run_until_parked();
    assert_eq!(env.shown_name().as_deref(), Some("photo.bmp"));
    assert_eq!(env.incoming_name(), None);
}

#[gpui_kit::test]
fn going_back_to_the_item_on_screen_drops_the_one_that_was_coming(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    let (_release, gate) = async_channel::bounded::<()>(1);
    *env.fake.media_gate.borrow_mut() = Some(gate);
    env.select_without_settling("photo.bmp");
    assert_eq!(env.incoming_name().as_deref(), Some("photo.bmp"));
    env.select_without_settling("notes.txt");
    assert_eq!(env.incoming_name(), None);
    assert_eq!(env.shown_name().as_deref(), Some("notes.txt"));
    // Clearing the selection brings the folder's card at once, nothing held.
    env.select_without_settling("photo.bmp");
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.visual.run_until_parked();
    assert_eq!(env.incoming_name(), None);
    assert!(env.entry_view().is_none());
}

/// The line under several items joins how many there are and their size as the language joins facts on one line:
/// the pseudo-language marks the joint, which a hard-coded " · " left out. A size isn't translated, so the line
/// ends with it unless the joint is the language's.
#[test]
fn several_items_join_their_count_and_size_as_the_language_does() {
    use glint_model::i18n::{Language, speaking};
    let many = Many {
        count: 3,
        folders: 1,
        files: 2,
        bytes: 2048,
        oldest: 0,
        newest: 0,
        deck: Vec::new(),
        paths: Vec::new(),
        writable: true,
        why_kept: None,
        takes_marks: true,
    };
    let (english, span) = speaking(Language::En, || many_totals(&many));
    assert!(english.starts_with("1 folder and 2 files · "), "{english}");
    assert_eq!(span, None);
    let (pseudo, _) = speaking(Language::Pseudo, || many_totals(&many));
    assert!(pseudo.ends_with(']'), "{pseudo}");
}

/// The span of several items' dates is worded by the language: the pseudo-language marks it, which a hard-coded
/// "{oldest} – {newest}" left out.
#[test]
fn several_items_span_their_dates_as_the_language_words_it() {
    use glint_model::format::format_date;
    use glint_model::i18n::{Language, speaking};
    let many = Many {
        count: 2,
        folders: 0,
        files: 2,
        bytes: 2048,
        // September 2020 and November 2023: far enough back to be dates, not "Today".
        oldest: 1_600_000_000_000,
        newest: 1_700_000_000_000,
        deck: Vec::new(),
        paths: Vec::new(),
        writable: true,
        why_kept: None,
        takes_marks: true,
    };
    let dates = |language| {
        let (_, span) = speaking(language, || many_totals(&many));
        let ends = [many.oldest, many.newest].map(|ms| format_date(ms, None, language));
        (span.expect("two dates"), ends)
    };
    let (english, [oldest, newest]) = dates(Language::En);
    assert_eq!(english, format!("{oldest} – {newest}"));
    let (pseudo, ends) = dates(Language::Pseudo);
    let brackets = |text: &str| text.matches('[').count();
    assert_eq!(
        brackets(&pseudo),
        ends.iter().map(|end| brackets(end)).sum::<usize>() + 1,
        "{pseudo}"
    );
}
