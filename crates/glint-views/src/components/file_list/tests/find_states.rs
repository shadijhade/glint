//! The list's search buttons and empty states: Try again, the three buttons that search wider, Search
//! subfolders too, the Gallery's Add a folder, and Recent when Windows keeps nothing.

use super::*;
use crate::components::file_list::asks::{Picked, failing, picking, set_services};
use crate::dialogs::history::where_it_went;
use crate::explorer::Wider;
use crate::explorer::fake::FindCall;
use crate::state;
use glint_model::paths::{GALLERY, RECENT, RECYCLE_BIN, THIS_PC};
use glint_win::window::Hwnd;
use std::sync::Arc;

impl Ui {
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

fn with_settings(ui: &mut Ui, change: impl FnOnce(&mut glint_model::store::Settings)) {
    ui.visual.update(|_, cx| state::update(cx, change));
}

fn nothing_found(cx: &mut TestAppContext) -> (Ui, FakeDisk) {
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.search("zzz");
    (ui, disk)
}

#[gpui_kit::test]
fn a_failed_search_offers_try_again_which_searches_the_same_place_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    disk.refuse_next_find("bad filter");
    ui.search("zzz");
    assert_eq!(ui.role_of("The search failed"), Some(Role::Alert));
    assert_eq!(ui.role_of("Try again"), Some(Role::Button));
    ui.click_id("file-list-search-try-again");
    assert_eq!(disk.finds().len(), 2);
    let again = last(&disk);
    assert_eq!(again.query, "zzz");
    assert_eq!(again.roots, ["C:\\x"]);
    // It ran fine this time: nothing is named like it.
    assert!(!ui.has("file-list-search-try-again"));
    assert_eq!(ui.role_of("Nothing named like “zzz”"), Some(Role::Status));
}

#[gpui_kit::test]
fn nothing_found_offers_hidden_files_and_the_other_drives(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, disk) = nothing_found(cx);
    assert_eq!(ui.role_of("Nothing named like “zzz”"), Some(Role::Status));
    assert!(ui.has("file-list-search-hidden"));
    assert!(ui.has("file-list-search-every-drive"));
    // Settings skip some folders by default, so the skipped folders have their button too.
    assert!(ui.has("file-list-search-skipped"));
    assert_eq!(ui.role_of("Show hidden items"), Some(Role::Button));
    assert_eq!(ui.role_of("Search every drive"), Some(Role::Button));
    assert!(!last(&disk).options.hidden);
    assert!(!disk.inside_searches().iter().any(|request| request.hidden));
    ui.click_id("file-list-search-hidden");
    let call = last(&disk);
    assert_eq!((disk.finds().len(), call.query.as_str()), (2, "zzz"));
    assert!(call.options.hidden, "Settings' Show hidden items is on now");
    let inside = disk.inside_searches().pop().expect("the files are searched");
    assert!(inside.hidden, "what the hidden files hold too");
    assert_eq!(call.roots, ["C:\\x"]);
    assert!(ui.visual.update(|_, cx| state::settings(cx).show_hidden));
    // Hidden files are searched: that button is gone.
    assert!(!ui.has("file-list-search-hidden"));
    // Shown by their key on this page, they are still not searched.
    let show_hidden = |ui: &mut Ui, show| {
        ui.visual
            .update(|_, cx| state::update(cx, |settings| settings.show_hidden = show));
        ui.settle();
    };
    show_hidden(&mut ui, false);
    ui.search("zzz");
    show_hidden(&mut ui, true);
    assert!(ui.has("file-list-search-hidden"));
}

/// It says where a file of that name went, and shows it there. The words of the page stay where they were.
#[gpui_kit::test]
fn nothing_found_tells_where_the_file_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, disk) = nothing_found(cx);
    disk.folder(
        "C:\\y",
        vec![file("C:\\y", "other.txt", 1, 0), file("C:\\y", "zzz.txt", 1, 0)],
    );
    assert!(!ui.has("where-it-went"), "nothing is known of it");
    let before = testing::bounds_of(&mut ui.visual, "file-list-search-hidden");
    ui.visual
        .update(|_, cx| where_it_went::remember("C:\\x\\zzz.txt", "C:\\y\\zzz.txt", cx));
    ui.search("beta");
    ui.search("zzz");
    testing::settle(&mut ui.visual, "where it went", |cx| {
        testing::has_id(cx, "where-it-went")
    });
    assert_eq!(testing::bounds_of(&mut ui.visual, "file-list-search-hidden"), before);
    testing::click(&mut ui.visual, ("history-open", 0_usize));
    ui.settle();
    assert_eq!(
        (ui.path().as_str(), ui.selected()),
        ("C:\\y", vec!["zzz.txt".to_string()])
    );
}

/// A search that found no name, and couldn't search inside the files, says no name matched and nothing of lines,
/// as none was looked for. It said that neither a name nor a line matched.
#[gpui_kit::test]
fn nothing_found_when_the_files_contents_couldnt_be_searched_speaks_of_names_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    disk.refuse_next_inside("rg.exe is missing next to the app");
    ui.search("zzz");
    assert_eq!(ui.role_of("Nothing named like “zzz”"), Some(Role::Status));
    assert_eq!(ui.role_of("No name and no line matches “zzz”"), None);
}

/// Lines are spoken of once the files were looked through to the end.
#[gpui_kit::test]
fn nothing_found_in_the_files_either_says_that_no_line_matches(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.live_inside();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.search("zzz");
    assert_eq!(ui.role_of("No name and no line matches “zzz”"), None);
    let request = disk.inside_searches().pop().expect("the files are searched");
    let ended = inside_event(&request.id, glint_core::TextSaid::Finished);
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.inside_heard(&ended, cx)));
    ui.settle();
    assert_eq!(ui.role_of("No name and no line matches “zzz”"), Some(Role::Status));
}

/// What only the search inside files left out can be searched too, where the search by name leaves nothing out.
#[gpui_kit::test]
fn nothing_found_offers_to_search_what_the_files_contents_werent_searched_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.live_inside();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.find_exclusions = Vec::new()));
    // What was asked of the search inside files, which finds nothing.
    let finds_nothing = |ui: &mut Ui| {
        let request = disk.inside_searches().pop().expect("the files are searched");
        let ended = inside_event(&request.id, glint_core::TextSaid::Finished);
        let explorer = ui.explorer.clone();
        ui.visual
            .update(|_, cx| explorer.update(cx, |e, cx| e.inside_heard(&ended, cx)));
        ui.settle();
        request
    };
    ui.search("zzz");
    let asked = finds_nothing(&mut ui);
    assert!(!asked.everything && asked.exclusions.contains(&"packages".to_string()));
    ui.click_id("file-list-search-skipped");
    let asked = finds_nothing(&mut ui);
    assert!(asked.everything && asked.exclusions.is_empty());
    assert!(!ui.has("file-list-search-skipped"), "nothing is left out now");
}

#[gpui_kit::test]
fn search_skipped_folders_too_searches_without_exclusions_or_gitignore(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    with_settings(&mut ui, |s| {
        s.find_respect_ignore = true;
        s.find_exclusions = vec!["node_modules".into()];
    });
    ui.search("zzz");
    let first = last(&disk);
    assert!(first.options.respect_ignore);
    assert_eq!(first.options.exclude, ["node_modules"]);
    assert_eq!(ui.role_of("Search skipped folders too"), Some(Role::Button));
    ui.click_id("file-list-search-skipped");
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
    ui.click_id("file-list-search-every-drive");
    assert_eq!(ui.scope().as_deref(), Some(THIS_PC));
    let call = last(&disk);
    assert_eq!(disk.finds().len(), 2);
    assert_eq!(call.query, "zzz");
    assert!(!call.roots.contains(&"C:\\x".to_string()), "not just the folder");
    assert!(!ui.has("file-list-search-every-drive"));
}

#[gpui_kit::test]
fn a_filter_that_hides_everything_offers_to_search_subfolders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_filter("inner", None, cx)));
    ui.frame();
    assert_eq!(
        ui.role_of("Nothing in this folder matches “inner”."),
        Some(Role::Status)
    );
    assert_eq!(ui.role_of("Search subfolders too"), Some(Role::Button));
    assert_eq!(disk.finds(), Vec::<FindCall>::new());
    ui.click_id("file-list-search-subfolders");
    let call = last(&disk);
    assert_eq!(
        (call.query.as_str(), call.roots.as_slice()),
        ("inner", ["C:\\x".to_string()].as_slice())
    );
    assert_eq!(ui.labels(), ["inner.txt"]);
}

/// Other words over a search's results narrow them. When none has them, the page speaks of those words, not of the ones
/// that were found, and its button searches for them.
#[gpui_kit::test]
fn words_typed_over_results_that_match_none_of_them_can_be_searched_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.search("inner");
    assert_eq!(ui.labels(), ["inner.txt"]);
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_filter("beta", None, cx)));
    ui.frame();
    assert_eq!(ui.role_of("Nothing here matches “beta”."), Some(Role::Status));
    assert_eq!(ui.role_of("Nothing named like “inner”"), None);
    assert_eq!(ui.role_of("Search"), Some(Role::Button));
    ui.click_id("file-list-search-subfolders");
    let call = last(&disk);
    assert_eq!(
        (call.query.as_str(), call.roots.as_slice()),
        ("beta", ["C:\\x".to_string()].as_slice())
    );
}

#[gpui_kit::test]
fn the_recycle_bin_has_nothing_below_it_to_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, RECYCLE_BIN);
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_filter("zz", None, cx)));
    ui.frame();
    assert_eq!(
        ui.role_of("Nothing in the Recycle Bin matches “zz”."),
        Some(Role::Status)
    );
    assert!(!ui.has("file-list-search-subfolders"));
}

#[gpui_kit::test]
fn the_gallery_has_no_subfolders_to_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.folder(GALLERY, vec![file("C:\\x", "beach.jpg", 1, 0)]);
    let mut ui = open(cx, &disk, GALLERY);
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_filter("zz", None, cx)));
    ui.frame();
    assert_eq!(ui.role_of("Nothing here matches “zz”."), Some(Role::Status));
    assert!(!ui.has("file-list-search-subfolders"));
}

/// The Gallery with nothing in it, which asks `pick_folder` for a folder to add.
fn empty_gallery(
    cx: &mut TestAppContext,
    pick_folder: impl Fn(String, Option<Hwnd>) -> Picked + Send + Sync + 'static,
) -> Ui {
    let disk = FakeDisk::new();
    disk.folder(GALLERY, vec![]);
    cx.update(testing::init);
    cx.update(|cx| set_services(cx, pick_folder, || true));
    open(cx, &disk, GALLERY)
}

fn gallery_folders(ui: &mut Ui) -> Vec<PathBuf> {
    ui.visual.update(|_, cx| state::settings(cx).gallery_folders.clone())
}

#[gpui_kit::test]
fn the_empty_gallery_adds_the_folder_picked_to_the_gallery_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = empty_gallery(cx, picking(Some("D:\\صور العائلة")));
    assert_eq!(ui.role_of("No photos or videos here yet"), Some(Role::Status));
    assert_eq!(ui.role_of("Add a folder"), Some(Role::Button));
    ui.click_id("file-list-gallery-add-folder");
    assert_eq!(gallery_folders(&mut ui), [PathBuf::from("D:\\صور العائلة")]);
    // Picking it again adds nothing.
    ui.click_id("file-list-gallery-add-folder");
    assert_eq!(gallery_folders(&mut ui), [PathBuf::from("D:\\صور العائلة")]);
}

#[gpui_kit::test]
fn cancelling_the_picker_adds_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = empty_gallery(cx, picking(None));
    ui.click_id("file-list-gallery-add-folder");
    assert_eq!(gallery_folders(&mut ui), Vec::<PathBuf>::new());
    assert_eq!(testing::notices(&mut ui.visual), 0, "a cancel says nothing");
}

/// Bug: the error of a picker that failed was dropped, so Add a folder seemed to do nothing.
#[gpui_kit::test]
fn a_picker_that_fails_says_why_and_adds_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = empty_gallery(cx, failing);
    ui.click_id("file-list-gallery-add-folder");
    assert_eq!(testing::notices(&mut ui.visual), 1);
    assert_eq!(gallery_folders(&mut ui), Vec::<PathBuf>::new());
}

#[gpui_kit::test]
fn a_folder_picked_for_the_gallery_is_told_from_one_whose_name_is_not_valid_unicode(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let odd = path_with_unit("D:\\Photos", 0xD800, "");
    let mut ui = empty_gallery(cx, picking(Some("D:\\Photos\u{FFFD}")));
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.gallery_folders = vec![odd.clone()]));
    ui.click_id("file-list-gallery-add-folder");
    assert_eq!(gallery_folders(&mut ui), [odd, PathBuf::from("D:\\Photos\u{FFFD}")]);
}

#[gpui_kit::test]
fn an_empty_recent_is_off_only_when_neither_glint_nor_windows_keeps_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(RECENT, vec![]);
    cx.update(testing::init);
    let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = asked.clone();
    cx.update(|cx| {
        set_services(cx, picking(None), move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            false
        });
    });
    let mut ui = open(cx, &disk, RECENT);
    ui.settle();
    // Windows is set not to keep recently opened items. Glint keeps its own, so Recent isn't off.
    assert_eq!(ui.role_of("Nothing opened lately"), Some(Role::Status));
    assert_eq!(ui.role_of("Recent is turned off"), None);
    assert_eq!(
        asked.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "asked once, not every frame"
    );
    // Settings has Glint keep none either.
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.recent.keeps = false));
    ui.settle();
    assert_eq!(ui.role_of("Recent is turned off"), Some(Role::Status));
    assert_eq!(ui.role_of("Nothing opened lately"), None);
    // The button there is the switch in Settings.
    ui.click_id("file-list-recent-remember");
    ui.settle();
    assert!(ui.visual.update(|_, cx| state::settings(cx).recent.keeps));
    assert_eq!(ui.role_of("Nothing opened lately"), Some(Role::Status));
}

#[gpui_kit::test]
fn recent_is_just_empty_when_windows_keeps_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(RECENT, vec![]);
    cx.update(testing::init);
    cx.update(|cx| set_services(cx, picking(None), || true));
    let mut ui = open(cx, &disk, RECENT);
    ui.settle();
    assert_eq!(ui.role_of("Nothing opened lately"), Some(Role::Status));
    assert_eq!(ui.role_of("Recent is turned off"), None);
}

#[gpui_kit::test]
fn the_flat_view_has_a_folder_column_and_rows_from_every_level(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    assert!(!ui.has("file-list-where"), "a folder has no Folder column");
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.toggle_flat_view(cx).detach()));
    ui.settle();
    assert!(ui.has("file-list-where"), "the Folder column says where each file is");
    // A file two levels down is a row, with its own folder in the cell.
    let rows = ui.explorer.read_with(&ui.visual, |e, _| {
        e.active_tab()
            .map(|t| t.rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>())
            .unwrap_or_default()
    });
    assert!(rows.iter().any(|name| name == "inner.txt") && !rows.iter().any(|name| name == "docs"));
    assert_eq!(last(&disk).query, "files:");
}

#[gpui_kit::test]
fn a_flat_view_of_a_folder_with_no_files_says_so_and_try_again_stays_flat(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder("C:\\empty", vec![folder("C:\\empty", "also-empty")]);
    disk.folder("C:\\empty\\also-empty", vec![]);
    let mut ui = open(cx, &disk, "C:\\empty");
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.toggle_flat_view(cx).detach()));
    ui.settle();
    assert_eq!(
        ui.role_of("No files in this folder or its subfolders"),
        Some(Role::Status)
    );
    // Searching every drive and the filters hint are for words; a flat view offers only what makes sense.
    assert!(!ui.has("file-list-search-every-drive"));
    ui.click_id("file-list-search-hidden");
    assert_eq!(disk.finds().len(), 2);
    assert_eq!(last(&disk).query, "files:", "wider, but still every file");
    assert!(last(&disk).options.hidden);
}
