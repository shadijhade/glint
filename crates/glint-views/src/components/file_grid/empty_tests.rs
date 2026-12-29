//! The grid's search, Gallery and Recent empty states: Try again, the buttons that search wider, Add a folder, and
//! Recent when Windows keeps nothing. They mirror the list's (`file_list/tests/find_states.rs`).

use super::super::*;
use crate::components::file_grid::thumbnail::tests::Fake;
use crate::components::file_grid::thumbnail::{self, ThumbSource};
use crate::components::file_list::asks::{picking, set_services};
use crate::components::row_facts;
use crate::components::shown::{Shown, shown_in};
use crate::dialogs::history::where_it_went;
use crate::explorer::fake::{FakeDisk, FindCall, file, folder, inside_event};
use crate::explorer::{NavOptions, ViewMode, Wider};
use crate::testing;
use glint_core::TextSaid;
use glint_model::location::Location;
use glint_model::paths::{GALLERY, RECENT, RECYCLE_BIN, THIS_PC};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Ui {
    visual: VisualTestContext,
    explorer: Entity<Explorer>,
}

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![folder("C:\\x", "docs"), file("C:\\x", "a.jpg", 2_000, 1)]);
    disk.folder("C:\\x\\docs", vec![file("C:\\x\\docs", "inner.txt", 1, 1)]);
    disk
}

/// A grid on `path`, in the active tab.
fn open(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> Ui {
    cx.update(testing::init);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let source: Rc<dyn ThumbSource> = Rc::new(Rc::new(Fake::default()));
    cx.update(|cx| thumbnail::init_with(cx, source));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(path), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    explorer.update(cx, |e, cx| e.set_view(ViewMode::Grid, None, cx));
    let (visual, _grid) = testing::open_window(cx, |window, cx| cx.new(|cx| FileGrid::new(0, window, cx)));
    let mut ui = Ui { visual, explorer };
    ui.settle();
    ui
}

impl Ui {
    /// Lets the explorer's work and a frame finish, and what the tiles asked core's threads for (their marks)
    /// come back.
    fn settle(&mut self) {
        let reading = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| row_facts::try_shared(cx).is_some_and(|facts| facts.read(cx).reading()))
        };
        loop {
            self.visual.run_until_parked();
            self.visual.update(TestWindowExt::render_frame);
            self.visual.run_until_parked();
            if !reading(&mut self.visual) {
                return;
            }
            testing::settle(&mut self.visual, "the tiles' facts read", |cx| !reading(cx));
        }
    }

    fn search(&mut self, query: &str) {
        let explorer = self.explorer.clone();
        let query = query.to_string();
        self.visual
            .update(|_, cx| explorer.update(cx, |e, cx| e.run_find(&query, &Wider::default(), cx).detach()));
        self.settle();
    }

    fn click_id(&mut self, id: &'static str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.settle();
    }

    fn has(&mut self, id: &'static str) -> bool {
        testing::has_id(&mut self.visual, id)
    }

    fn role_of(&mut self, label: &str) -> Option<Role> {
        testing::role_of(&mut self.visual, label)
    }

    fn says(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    /// What a screen reader says after the name of what is labelled `label`.
    fn described(&mut self, label: &str) -> Option<String> {
        testing::element(&mut self.visual, label).and_then(|element| element.description().map(str::to_owned))
    }

    fn scope(&mut self) -> Option<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            e.active_tab()
                .and_then(|t| t.find.as_ref().map(|f| f.scope.text().into_owned()))
        })
    }
}

fn last(disk: &FakeDisk) -> FindCall {
    disk.finds().last().cloned().expect("a search was started")
}

fn nothing_found(cx: &mut TestAppContext) -> (Ui, FakeDisk) {
    let disk = disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.search("zzz");
    (ui, disk)
}

#[gpui_kit::test]
fn a_search_under_way_with_nothing_yet_says_searching(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, "C:\\x");
    // The search stays open: it has found nothing yet.
    let _live = disk.live_find("slow");
    ui.search("slow");
    assert!(ui.says("Searching…"));
    assert!(!ui.says("Nothing named like “slow”"));
}

/// Names are found long before what is in the files: nothing is said to match until that was looked at too.
#[gpui_kit::test]
fn while_the_files_contents_are_searched_the_grid_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.live_inside();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.search("zzz");
    assert!(ui.says("Searching…"));
    assert!(!ui.says("Nothing named like “zzz”"));
    let request = disk.inside_searches().pop().expect("the files are searched");
    let ended = inside_event(&request.id, TextSaid::Finished);
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.inside_heard(&ended, cx)));
    ui.settle();
    assert_eq!(ui.role_of("No name and no line matches “zzz”"), Some(Role::Status));
}

/// A folder that can't be opened has no tiles: the list's page is there instead, with the reason and what can be done.
#[gpui_kit::test]
fn a_folder_that_cant_be_opened_is_not_an_empty_grid(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.folder("C:\\secret", vec![file("C:\\secret", "plans.txt", 5, 5)]);
    disk.deny("C:\\secret");
    let mut ui = open(cx, &disk, "C:\\x");
    let explorer = ui.explorer.clone();
    let mut shown_at = |path: &str| {
        let place = Location::parse(path);
        ui.visual.update(|_, cx| {
            explorer.update(cx, |e, cx| e.navigate(place, NavOptions::default(), cx));
        });
        ui.settle();
        ui.visual.update(|_, cx| {
            explorer.update(cx, |e, cx| e.set_view(ViewMode::Grid, None, cx));
            (
                explorer.read(cx).current_location().text().into_owned(),
                shown_in(0, cx),
            )
        })
    };
    let at = |path: &str, shown| (path.to_string(), Some(shown));
    assert_eq!(shown_at("C:\\secret"), at("C:\\secret", Shown::List));
    assert_eq!(shown_at("C:\\x\\docs"), at("C:\\x\\docs", Shown::Grid));
}

#[gpui_kit::test]
fn a_failed_search_offers_try_again_which_searches_the_same_place_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, "C:\\x");
    disk.refuse_next_find("bad filter");
    ui.search("zzz");
    assert_eq!(ui.role_of("The search failed"), Some(Role::Alert));
    assert_eq!(ui.role_of("Try again"), Some(Role::Button));
    ui.click_id("file-grid-search-try-again");
    assert_eq!(disk.finds().len(), 2);
    let again = last(&disk);
    assert_eq!(again.query, "zzz");
    assert_eq!(again.roots, ["C:\\x"]);
    // It ran fine this time: nothing is named like it.
    assert!(!ui.has("file-grid-search-try-again"));
    assert_eq!(ui.role_of("Nothing named like “zzz”"), Some(Role::Status));
}

#[gpui_kit::test]
fn nothing_found_tells_where_the_file_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.folder("C:\\y", vec![file("C:\\y", "zzz.txt", 1, 0)]);
    let mut ui = open(cx, &disk, "C:\\x");
    ui.visual
        .update(|_, cx| where_it_went::remember("C:\\x\\zzz.txt", "C:\\y\\zzz.txt", cx));
    ui.search("zzz");
    testing::settle(&mut ui.visual, "where it went", |cx| {
        testing::has_id(cx, "where-it-went")
    });
    testing::click(&mut ui.visual, ("history-open", 0_usize));
    ui.settle();
    let place = ui.explorer.read_with(&ui.visual, |e, _| {
        let tab = e.active_tab()?;
        let selected = tab.selection.iter().map(testing::name_of).collect::<Vec<_>>();
        Some((tab.location.text().into_owned(), selected))
    });
    assert_eq!(place, Some(("C:\\y".into(), vec!["zzz.txt".into()])));
}

#[gpui_kit::test]
fn nothing_found_offers_hidden_files_and_the_other_drives(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, disk) = nothing_found(cx);
    assert_eq!(ui.role_of("Nothing named like “zzz”"), Some(Role::Status));
    assert_eq!(ui.role_of("Show hidden items"), Some(Role::Button));
    assert_eq!(ui.role_of("Search every drive"), Some(Role::Button));
    assert!(!last(&disk).options.hidden);
    assert!(!disk.inside_searches().iter().any(|request| request.hidden));
    ui.click_id("file-grid-search-hidden");
    let call = last(&disk);
    assert_eq!((disk.finds().len(), call.query.as_str()), (2, "zzz"));
    assert!(call.options.hidden, "Settings' Show hidden items is on now");
    let inside = disk.inside_searches().pop().expect("the files are searched");
    assert!(inside.hidden, "what the hidden files hold too");
    assert_eq!(call.roots, ["C:\\x"]);
    // Hidden files are searched: that button is gone.
    assert!(!ui.has("file-grid-search-hidden"));
    // Shown by their key on this page, they are still not searched.
    let show_hidden = |ui: &mut Ui, show| {
        ui.visual
            .update(|_, cx| state::update(cx, |settings| settings.show_hidden = show));
        ui.settle();
    };
    show_hidden(&mut ui, false);
    ui.search("zzz");
    show_hidden(&mut ui, true);
    assert!(ui.has("file-grid-search-hidden"));
}

/// What only the search inside files left out can be searched too, where the search by name leaves nothing out.
#[gpui_kit::test]
fn nothing_found_offers_to_search_what_the_files_contents_werent_searched_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.live_inside();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.find_exclusions = Vec::new()));
    // What was asked of the search inside files, which finds nothing.
    let finds_nothing = |ui: &mut Ui| {
        let request = disk.inside_searches().pop().expect("the files are searched");
        let ended = inside_event(&request.id, TextSaid::Finished);
        let explorer = ui.explorer.clone();
        ui.visual
            .update(|_, cx| explorer.update(cx, |e, cx| e.inside_heard(&ended, cx)));
        ui.settle();
        request
    };
    ui.search("zzz");
    let asked = finds_nothing(&mut ui);
    assert!(!asked.everything && asked.exclusions.contains(&"packages".to_string()));
    ui.click_id("file-grid-search-skipped");
    let asked = finds_nothing(&mut ui);
    assert!(asked.everything && asked.exclusions.is_empty());
    assert!(!ui.has("file-grid-search-skipped"), "nothing is left out now");
}

#[gpui_kit::test]
fn search_skipped_folders_too_searches_without_exclusions_or_gitignore(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.visual.update(|_, cx| {
        state::update(cx, |s| {
            s.find_respect_ignore = true;
            s.find_exclusions = vec!["node_modules".into()];
        });
    });
    ui.search("zzz");
    assert!(last(&disk).options.respect_ignore);
    assert_eq!(ui.role_of("Search skipped folders too"), Some(Role::Button));
    ui.click_id("file-grid-search-skipped");
    let call = last(&disk);
    assert_eq!(disk.finds().len(), 2);
    assert!(!call.options.respect_ignore);
    assert_eq!(call.options.exclude, Vec::<String>::new());
    assert_eq!(call.roots, ["C:\\x"], "the same place");
}

#[gpui_kit::test]
fn search_every_drive_searches_from_this_pc_and_then_offers_no_more_drives(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, disk) = nothing_found(cx);
    assert_eq!(ui.scope().as_deref(), Some("C:\\x"));
    ui.click_id("file-grid-search-every-drive");
    assert_eq!(ui.scope().as_deref(), Some(THIS_PC));
    assert_eq!(disk.finds().len(), 2);
    assert!(!last(&disk).roots.contains(&"C:\\x".to_string()), "not just the folder");
    assert!(!ui.has("file-grid-search-every-drive"));
}

#[gpui_kit::test]
fn a_search_with_results_shows_its_tiles_and_no_message(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.search("inner");
    assert!(!ui.says("Nothing named like “inner”"));
    assert!(!ui.says("The search failed"));
}

#[gpui_kit::test]
fn words_typed_over_results_that_match_none_of_them_can_be_searched_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.search("inner");
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_filter("zz", None, cx)));
    ui.settle();
    assert_eq!(ui.role_of("Nothing here matches “zz”."), Some(Role::Status));
    assert!(!ui.says("Nothing named like “inner”"));
    ui.click_id("file-grid-search-subfolders");
    assert_eq!(last(&disk).query, "zz");
    assert_eq!(ui.role_of("Nothing named like “zz”"), Some(Role::Status));
}

#[gpui_kit::test]
fn the_recycle_bin_with_a_filter_still_has_no_subfolder_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, RECYCLE_BIN);
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_filter("zz", None, cx)));
    ui.settle();
    assert_eq!(
        ui.role_of("Nothing in the Recycle Bin matches “zz”."),
        Some(Role::Status)
    );
    assert!(!ui.has("file-grid-search-subfolders"));
}

#[gpui_kit::test]
fn the_gallery_and_recent_have_no_subfolders_to_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    for place in [GALLERY, RECENT] {
        disk.folder(place, vec![file("C:\\x", "a.jpg", 2_000, 1)]);
    }
    let mut ui = open(cx, &disk, GALLERY);
    for place in [GALLERY, RECENT] {
        let explorer = ui.explorer.clone();
        ui.visual.update(|_, cx| {
            explorer.update(cx, |e, cx| {
                e.navigate(Location::parse(place), NavOptions::default(), cx);
            });
        });
        ui.settle();
        ui.visual.update(|_, cx| {
            explorer.update(cx, |e, cx| {
                e.set_view(ViewMode::Grid, None, cx);
                e.set_filter("zz", None, cx);
            });
        });
        ui.settle();
        assert_eq!(ui.role_of("Nothing here matches “zz”."), Some(Role::Status), "{place}");
        assert!(!ui.has("file-grid-search-subfolders"), "{place}");
    }
}

fn empty_gallery(cx: &mut TestAppContext, pick: Option<&'static str>) -> Ui {
    let disk = FakeDisk::new();
    disk.folder(GALLERY, vec![]);
    cx.update(testing::init);
    cx.update(|cx| set_services(cx, picking(pick), || true));
    open(cx, &disk, GALLERY)
}

fn gallery_folders(ui: &mut Ui) -> Vec<PathBuf> {
    ui.visual.update(|_, cx| state::settings(cx).gallery_folders.clone())
}

#[gpui_kit::test]
fn the_empty_gallery_adds_the_folder_picked_to_the_gallery_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = empty_gallery(cx, Some("D:\\صور العائلة"));
    assert_eq!(ui.role_of("No photos or videos here yet"), Some(Role::Status));
    assert_eq!(ui.role_of("Add a folder"), Some(Role::Button));
    ui.click_id("file-grid-gallery-add-folder");
    assert_eq!(gallery_folders(&mut ui), [PathBuf::from("D:\\صور العائلة")]);
    // Picking it again adds nothing.
    ui.click_id("file-grid-gallery-add-folder");
    assert_eq!(gallery_folders(&mut ui), [PathBuf::from("D:\\صور العائلة")]);
}

#[gpui_kit::test]
fn cancelling_the_picker_adds_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = empty_gallery(cx, None);
    ui.click_id("file-grid-gallery-add-folder");
    assert_eq!(gallery_folders(&mut ui), Vec::<PathBuf>::new());
}

#[gpui_kit::test]
fn an_empty_recent_says_what_comes_there_when_only_glint_keeps_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(RECENT, vec![]);
    cx.update(testing::init);
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = asked.clone();
    cx.update(|cx| {
        set_services(cx, picking(None), move || {
            counter.fetch_add(1, Ordering::SeqCst);
            false
        });
    });
    let mut ui = open(cx, &disk, RECENT);
    // Windows is set not to keep recently opened items. Glint keeps its own, so Recent isn't off.
    assert_eq!(ui.role_of("Nothing opened lately"), Some(Role::Status));
    assert_eq!(
        ui.described("Nothing opened lately").as_deref(),
        Some(
            "The files you open in Glint come here, newest first, and so do the ones that other programs open or save while Settings → Windows → Use Glint in Open and Save dialogs is on. What is on a network drive isn't listed."
        )
    );
    assert!(!ui.says("Recent is turned off") && !ui.has("file-grid-recent-remember"));
    assert_eq!(asked.load(Ordering::SeqCst), 1, "asked once, not every frame");
    // Settings has Glint keep none either.
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.recent.keeps = false));
    ui.settle();
    assert_eq!(ui.role_of("Recent is turned off"), Some(Role::Status));
    assert_eq!(
        ui.described("Recent is turned off").as_deref(),
        Some("Glint is set not to remember recent files, and Windows is set not to keep recently opened items.")
    );
    assert!(!ui.says("Nothing opened lately"));
    // The button there is the switch in Settings.
    ui.click_id("file-grid-recent-remember");
    ui.settle();
    assert!(ui.visual.update(|_, cx| state::settings(cx).recent.keeps));
    assert!(ui.says("Nothing opened lately") && !ui.has("file-grid-recent-remember"));
}

#[gpui_kit::test]
fn recent_is_just_empty_when_windows_keeps_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(RECENT, vec![]);
    cx.update(testing::init);
    cx.update(|cx| set_services(cx, picking(None), || true));
    let mut ui = open(cx, &disk, RECENT);
    assert_eq!(ui.role_of("Nothing opened lately"), Some(Role::Status));
    assert_eq!(
        ui.described("Nothing opened lately").as_deref(),
        Some(
            "The files and folders you open, here or in any app, come here, newest first. What is on a network drive isn't listed."
        )
    );
    // Whether Glint keeps a list of its own or not: Windows has what Glint opens.
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.recent.keeps = false));
    ui.settle();
    assert_eq!(ui.role_of("Nothing opened lately"), Some(Role::Status));
    assert!(!ui.says("Recent is turned off"));
}
