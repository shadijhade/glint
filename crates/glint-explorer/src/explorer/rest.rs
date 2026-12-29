//! Do the rest: once two names in a folder were changed by hand, one after the other, the items like them show the
//! names the same change would give them, and one key gives them those.
//!
//! The rename box tells of each rename it made ([`Explorer::renamed_by_hand`]). The renames are a series for as long
//! as they are the newest steps of Undo, made in one tab on one folder: anything else done to files ends it, and so does
//! taking a step back. What the series offers ([`Rest`]) is worked out on a background thread each time the tab's rows
//! change ([`glint_model::flashfill::rest`]), and is gone when the tab shows another place. The explorer renames
//! nothing by it: whoever takes the offer ([`Explorer::take_rest`]) does.

use super::model::Explorer;
use super::ops::in_folder;
use super::rows::Rows;
use super::types::{ExplorerEvent, TabId};
use super::undo_types::{UndoAction, UndoId};
use glint_model::entries::FileEntry;
use glint_model::flashfill::rest::{Done, Other, rest};
use glint_model::location::Location;
use glint_model::paths::device_name;
use gpui_kit::{AppContext as _, Context, Task};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What Do the rest would rename in a tab.
#[derive(Debug, PartialEq, Eq)]
pub struct Rest {
    /// The tab whose items they are.
    pub tab: TabId,
    /// The items, in the list's order, each with the name it would get.
    pub names: Vec<(PathBuf, Arc<str>)>,
    /// Where each item is in `names`.
    places: HashMap<PathBuf, usize>,
}

impl Rest {
    fn new(tab: TabId, names: Vec<(PathBuf, Arc<str>)>) -> Self {
        let places = names.iter().enumerate().map(|(at, (path, _))| (path.clone(), at));
        Rest {
            tab,
            places: places.collect(),
            names,
        }
    }

    /// The name the item at `path` would get, when it is one of them.
    #[must_use]
    pub fn name_of(&self, path: &Path) -> Option<&Arc<str>> {
        let at = *self.places.get(path)?;
        self.names.get(at).map(|(_, name)| name)
    }
}

/// A name that was changed by hand.
#[derive(Clone)]
struct ByHand {
    /// The item's path before.
    from: PathBuf,
    /// And after.
    to: PathBuf,
    /// How many rows the tab showed before it then, those renamed by hand before it left out.
    before: usize,
}

/// The series of renames by hand, and what it offers.
#[derive(Default)]
pub(super) struct Hand {
    /// The tab the names were changed in and the folder it showed, while there is a series.
    place: Option<(TabId, Location)>,
    /// Whether folders were renamed: a series is of files or of folders.
    folders: bool,
    renames: Vec<ByHand>,
    /// The steps of Undo that take the renames back, the oldest first. More than there are renames where an item was
    /// renamed twice.
    steps: Vec<UndoId>,
    /// What the series offers, once that is worked out.
    offer: Option<Arc<Rest>>,
    /// Counts the times it was worked out: what comes for an earlier time is dropped.
    turn: u64,
    /// Works it out. Dropped, and so stopped, when it is worked out anew.
    work: Option<Task<()>>,
}

impl Explorer {
    /// What Do the rest offers in `tab`, while the tab shows the folder it is for and the renames that led to it are
    /// still the last things done to files.
    #[must_use]
    pub fn rest_of(&self, tab: TabId) -> Option<&Arc<Rest>> {
        let offer = self.ops.hand.offer.as_ref().filter(|offer| offer.tab == tab)?;
        self.series_stands().then_some(offer)
    }

    /// The offer in `tab` for whoever renames by it now: it is no longer offered. `None` when there is none.
    pub fn take_rest(&mut self, tab: TabId, cx: &mut Context<Self>) -> Option<Arc<Rest>> {
        let offer = self.rest_of(tab)?.clone();
        self.end_series(cx);
        Some(offer)
    }

    /// Escape: the offer in `tab` is turned down, and the renames that led to it count for nothing more. Whether there
    /// was one.
    pub fn drop_rest(&mut self, tab: TabId, cx: &mut Context<Self>) -> bool {
        self.take_rest(tab, cx).is_some()
    }

    /// How many rows `tab` shows before the item at `path`, with those of the series left out: where a rename of it by
    /// hand would stand in the list as it was. `None` for an item whose rename starts no series and goes on with none:
    /// one in a search's results, one on a phone, one that was just made and is given its name.
    pub(super) fn place_by_hand(&self, tab: TabId, path: &Path) -> Option<usize> {
        let t = self.tabs.get(&tab).filter(|t| t.find.is_none())?;
        let on_device = path.to_str().and_then(device_name).is_some();
        if on_device || !in_folder(path, &t.location.to_path_buf()) || self.was_just_made(path) {
            return None;
        }
        let at = t.rows.position_of(path)?;
        // Those of a series that this rename would go on with: an ended one's are rows like any other again.
        let hand = &self.ops.hand;
        let goes_on = self.series_stands() && hand.place.as_ref().is_some_and(|(of, _)| *of == tab);
        let renamed_before = hand.renames.iter().filter(|_| goes_on).filter(|renamed| {
            // Under its new name, or still under its old one where the folder wasn't read again yet.
            let shown = t
                .rows
                .position_of(&renamed.to)
                .or_else(|| t.rows.position_of(&renamed.from));
            shown.is_some_and(|shown| shown < at)
        });
        Some(at - renamed_before.count())
    }

    /// Whether the item at `path` was made by the last thing done, as a new folder or file is right before it is named.
    fn was_just_made(&self, path: &Path) -> bool {
        let made = |action: &UndoAction| matches!(action, UndoAction::Recycle(made) if made.as_slice() == [path]);
        self.ops.undo.last().is_some_and(|step| made(&step.action))
    }

    /// The rename box gave the item at `from` in `tab` the name it has at `to`, and Undo has the step. `before` is
    /// where it stood ([`Explorer::place_by_hand`], asked before the rename). It goes on with the series when
    /// nothing else was done since the series' last rename, in the same tab and folder and to the same kind of item,
    /// and else begins one.
    pub(super) fn renamed_by_hand(
        &mut self,
        tab: TabId,
        (from, to): (&Path, &Path),
        folder: bool,
        before: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(location) = self.tabs.get(&tab).map(|t| t.location.clone()) else {
            return;
        };
        let undo = &self.ops.undo;
        let Some(step) = undo.last().filter(|step| step.action == UndoAction::renamed(from, to)) else {
            return;
        };
        let (step, hand) = (step.id, &self.ops.hand);
        let earlier = undo.iter().rev().skip(1).take(hand.steps.len()).rev();
        let goes_on = !hand.steps.is_empty()
            && earlier.map(|step| step.id).eq(hand.steps.iter().copied())
            && hand.folders == folder
            && hand
                .place
                .as_ref()
                .is_some_and(|(of, at)| *of == tab && at.same(&location));
        self.drop_offer(cx);
        let hand = &mut self.ops.hand;
        if !goes_on {
            hand.renames.clear();
            hand.steps.clear();
        }
        hand.place = Some((tab, location));
        hand.folders = folder;
        hand.steps.push(step);
        // One renamed a second time has the name it had first, and the one it has now.
        match hand.renames.iter_mut().find(|renamed| renamed.to == from) {
            Some(again) => {
                again.to = to.to_path_buf();
                hand.renames.retain(|renamed| renamed.from != renamed.to);
            }
            None => hand.renames.push(ByHand {
                from: from.to_path_buf(),
                to: to.to_path_buf(),
                before,
            }),
        }
    }

    /// What the explorer's own events mean for the series: once its renames are no longer the newest steps of Undo
    /// the offer is off the screen, the tab's new rows have it worked out for them, and its tab closing ends it.
    pub(super) fn rest_follows(&mut self, event: &ExplorerEvent, cx: &mut Context<Self>) {
        let of_series = |tab: &TabId| self.ops.hand.place.as_ref().is_some_and(|(of, _)| of == tab);
        match event {
            ExplorerEvent::UndoChanged if !self.series_stands() => self.drop_offer(cx),
            ExplorerEvent::RowsChanged(tab) if of_series(tab) => self.work_out_rest(cx),
            ExplorerEvent::TabClosed { tab, .. } if of_series(tab) => self.end_series(cx),
            _ => {}
        }
    }

    /// Whether the series is one still: its renames are the newest steps of Undo, and its tab shows its folder, and
    /// not on the way to another.
    fn series_stands(&self) -> bool {
        let hand = &self.ops.hand;
        let newest = self.ops.undo.iter().rev().take(hand.steps.len()).rev();
        let shows = |(tab, folder): &(TabId, Location)| {
            let tab = self.tabs.get(tab);
            tab.is_some_and(|t| !t.loading && t.find.is_none() && t.location.same(folder))
        };
        !hand.steps.is_empty()
            && newest.map(|step| step.id).eq(hand.steps.iter().copied())
            && hand.place.as_ref().is_some_and(shows)
    }

    /// Takes the offer off the screen. The series stays.
    fn drop_offer(&mut self, cx: &mut Context<Self>) {
        let hand = &mut self.ops.hand;
        hand.work = None;
        hand.turn += 1;
        if let Some(offer) = hand.offer.take() {
            cx.emit(ExplorerEvent::RestChanged(offer.tab));
            cx.notify();
        }
    }

    /// Ends the series, and takes its offer off the screen.
    fn end_series(&mut self, cx: &mut Context<Self>) {
        self.drop_offer(cx);
        let hand = &mut self.ops.hand;
        hand.place = None;
        hand.renames.clear();
        hand.steps.clear();
    }

    /// Works out what the series offers for the rows its tab shows now, off the window's thread: a folder can have
    /// a hundred thousand names. A series that is none any more ends here.
    fn work_out_rest(&mut self, cx: &mut Context<Self>) {
        if !self.series_stands() {
            self.end_series(cx);
            return;
        }
        let hand = &self.ops.hand;
        let Some(t) = hand.place.as_ref().and_then(|(tab, _)| self.tabs.get(tab)) else {
            return;
        };
        if hand.renames.len() < 2 {
            return;
        }
        let (tab, rows, listed) = (t.id, t.rows.clone(), t.shared_entries());
        let (renames, folders, turn) = (hand.renames.clone(), hand.folders, hand.turn + 1);
        let working = cx.background_spawn(async move { offered(tab, &rows, listed.as_deref(), &renames, folders) });
        let hand = &mut self.ops.hand;
        hand.turn = turn;
        hand.work = Some(cx.spawn(async move |this, cx| {
            let offer = working.await.map(Arc::new);
            this.update(cx, |this, cx| {
                let hand = &mut this.ops.hand;
                if hand.turn == turn && hand.offer != offer {
                    hand.offer = offer;
                    cx.emit(ExplorerEvent::RestChanged(tab));
                    cx.notify();
                }
            })
            .ok();
        }));
    }
}

/// What `renames` offer for the `rows` that `tab` shows, where `listed` is all its folder holds. `folders` says which
/// kind of item was renamed: the other kind is left alone.
fn offered(tab: TabId, rows: &Rows, listed: Option<&[FileEntry]>, renames: &[ByHand], folders: bool) -> Option<Rest> {
    let name = |path: &Path| Some(path.file_name()?.to_str()?.to_owned());
    let done = renames.iter().map(|renamed| {
        Some(Done {
            from: name(&renamed.from)?,
            to: name(&renamed.to)?,
            before: renamed.before,
        })
    });
    let done: Vec<Done> = done.collect::<Option<_>>()?;
    let by_hand: HashSet<&Path> = renames.iter().map(|renamed| renamed.to.as_path()).collect();
    let shown: Vec<&FileEntry> = rows
        .iter()
        .filter(|entry| !by_hand.contains(entry.path.as_path()))
        .collect();
    let others = shown.iter().map(|entry| Other {
        name: &entry.name,
        alike: entry.dir == folders,
    });
    let others: Vec<Other<'_>> = others.collect();
    // The names the folder has, the hidden and the filtered out among them, and those just given by hand even if the
    // folder wasn't read again since.
    let mut taken: HashSet<String> = listed
        .unwrap_or_default()
        .iter()
        .map(|entry| entry.lower.clone())
        .collect();
    taken.extend(done.iter().map(|renamed| renamed.to.to_lowercase()));
    let found = rest(&done, &others, &taken)?;
    let path = |at: usize| Some(shown.get(at)?.path.clone());
    let names = found
        .names
        .into_iter()
        .filter_map(|(at, new)| Some((path(at)?, Arc::from(new))));
    Some(Rest::new(tab, names.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::*;
    use crate::explorer::{Deleting, NewItem, UndoWhat};
    use crate::testing;
    use gpui_kit::{Entity, TestAppContext};
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Harness {
        explorer: Entity<Explorer>,
        disk: FakeDisk,
        events: Rc<RefCell<Vec<ExplorerEvent>>>,
    }

    impl ExplorerRig for Harness {
        fn explorer(&self) -> &Entity<Explorer> {
            &self.explorer
        }
    }

    impl GoSettles for Harness {}

    impl EventRig for Harness {
        fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
            &self.events
        }
    }

    const PHOTOS: &str = "C:\\photos";

    /// `C:\photos` with six photos of a camera, a note and a folder, and `C:\other` with a file.
    fn harness(cx: &mut TestAppContext) -> Harness {
        let (explorer, disk, events) = explorer_on_disk(cx);
        disk.folder("C:\\", vec![folder("C:\\", "photos"), folder("C:\\", "other")]);
        let mut items = vec![folder(PHOTOS, "album"), file(PHOTOS, "notes.txt", 1, 1)];
        items.extend((412..418).map(|n| file(PHOTOS, &format!("IMG_0{n}.jpg"), 100, 10)));
        disk.folder(PHOTOS, items);
        disk.folder("C:\\photos\\album", Vec::new());
        disk.folder("C:\\other", vec![file("C:\\other", "x.txt", 1, 1)]);
        let h = Harness { explorer, disk, events };
        assert!(h.go(cx, PHOTOS));
        h
    }

    impl Harness {
        /// Renames `from` to `to` in the rename box, as F2 and Enter do.
        fn rename(&self, cx: &mut TestAppContext, from: &str, to: &str) {
            let path = Path::new(PHOTOS).join(from);
            self.run(cx, |e, cx| e.begin_rename(Some(&path), cx));
            assert!(self.task(cx, |e, cx| e.commit_rename(to, cx)), "{from} to {to}");
        }

        /// The names offered in the active tab, each after the name the item has.
        fn offered(&self, cx: &TestAppContext) -> Vec<String> {
            self.read(cx, |e| {
                let Some(offer) = e.rest_of(e.active_tab_id()) else {
                    return Vec::new();
                };
                let named = offer.names.iter().map(|(path, new)| {
                    let old = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
                    format!("{old} > {new}")
                });
                named.collect()
            })
        }

        /// How often the views were told that the offer changed.
        fn told(&self) -> usize {
            let told = |event: &ExplorerEvent| matches!(event, ExplorerEvent::RestChanged(_));
            self.events().iter().filter(|event| told(event)).count()
        }

        fn two_by_hand(&self, cx: &mut TestAppContext) {
            self.rename(cx, "IMG_0412.jpg", "Paris 0412.jpg");
            self.rename(cx, "IMG_0413.jpg", "Paris 0413.jpg");
        }
    }

    const REST: [&str; 4] = [
        "IMG_0414.jpg > Paris 0414.jpg",
        "IMG_0415.jpg > Paris 0415.jpg",
        "IMG_0416.jpg > Paris 0416.jpg",
        "IMG_0417.jpg > Paris 0417.jpg",
    ];

    #[gpui_kit::test]
    fn two_renames_by_hand_offer_the_same_for_the_names_like_them(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        h.rename(cx, "IMG_0412.jpg", "Paris 0412.jpg");
        assert_eq!(h.offered(cx), Vec::<String>::new(), "one rename is no rule");
        assert_eq!(h.told(), 0);
        h.rename(cx, "IMG_0413.jpg", "Paris 0413.jpg");
        assert_eq!(h.offered(cx), REST);
        assert_eq!(h.told(), 1);
        // Nothing was renamed for it.
        assert!(h.disk.exists("C:\\photos\\IMG_0414.jpg"));
        // Another tab has none, and this one keeps its own.
        let tab = h.read(cx, Explorer::active_tab_id);
        h.run(cx, |e, cx| e.new_tab(None, cx));
        assert_eq!(h.offered(cx), Vec::<String>::new());
        assert!(h.read(cx, |e| e.rest_of(tab).is_some()));
    }

    #[gpui_kit::test]
    fn taking_the_offer_ends_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        h.two_by_hand(cx);
        let tab = h.read(cx, Explorer::active_tab_id);
        let taken = h.run(cx, |e, cx| e.take_rest(tab, cx)).expect("an offer");
        assert_eq!(taken.names.len(), 4);
        assert_eq!(
            taken.name_of(Path::new("C:\\photos\\IMG_0416.jpg")).map(|name| &**name),
            Some("Paris 0416.jpg")
        );
        assert_eq!(taken.name_of(Path::new("C:\\photos\\notes.txt")), None);
        assert_eq!(h.offered(cx), Vec::<String>::new());
        assert!(h.run(cx, |e, cx| e.take_rest(tab, cx)).is_none());
        // Reading the folder again brings nothing back, and one more rename is the first of a series.
        h.task(cx, |e, cx| e.reload(None, cx));
        assert_eq!(h.offered(cx), Vec::<String>::new());
        h.rename(cx, "IMG_0414.jpg", "Paris 0414.jpg");
        assert_eq!(h.offered(cx), Vec::<String>::new());
    }

    #[gpui_kit::test]
    fn escape_turns_the_offer_down(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        h.two_by_hand(cx);
        let tab = h.read(cx, Explorer::active_tab_id);
        assert!(h.run(cx, |e, cx| e.drop_rest(tab, cx)));
        assert_eq!((h.offered(cx), h.told()), (Vec::new(), 2));
        assert!(!h.run(cx, |e, cx| e.drop_rest(tab, cx)), "there is none to turn down");
    }

    #[gpui_kit::test]
    fn a_third_rename_by_hand_goes_on_with_the_series(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        h.two_by_hand(cx);
        h.rename(cx, "IMG_0414.jpg", "Paris 0414.jpg");
        assert_eq!(h.offered(cx), REST[1..]);
        // One that is renamed again counts with the name it has now: the rule is another.
        h.rename(cx, "Paris 0414.jpg", "Rome 0414.jpg");
        assert_eq!(
            h.offered(cx),
            Vec::<String>::new(),
            "Paris for two and Rome for one is no rule"
        );
    }

    #[gpui_kit::test]
    fn anything_else_done_to_files_ends_the_series(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        h.two_by_hand(cx);
        h.task(cx, |e, cx| {
            let paths = vec!["C:\\photos\\notes.txt".into()];
            e.delete_paths(paths, Deleting::ToRecycleBin, None, cx)
        });
        assert!(!h.disk.exists("C:\\photos\\notes.txt"));
        assert_eq!(h.offered(cx), Vec::<String>::new());
        // The next rename is the first of a new series.
        h.rename(cx, "IMG_0414.jpg", "Paris 0414.jpg");
        assert_eq!(h.offered(cx), Vec::<String>::new());
        h.rename(cx, "IMG_0415.jpg", "Paris 0415.jpg");
        assert_eq!(h.offered(cx), REST[2..]);
    }

    #[gpui_kit::test]
    fn undo_ends_the_series(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        h.two_by_hand(cx);
        h.task(cx, |e, cx| e.undo(None, cx));
        assert!(h.disk.exists("C:\\photos\\IMG_0413.jpg"));
        assert_eq!(h.offered(cx), Vec::<String>::new());
        assert_eq!(
            h.next_undo(cx).map(|(_, what)| what),
            Some(UndoWhat::Rename("Paris 0412.jpg".into()))
        );
    }

    #[gpui_kit::test]
    fn another_folder_ends_the_series_and_coming_back_does_not_bring_it_back(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        h.two_by_hand(cx);
        assert!(h.go(cx, "C:\\other"));
        assert_eq!(h.offered(cx), Vec::<String>::new());
        assert!(h.go(cx, PHOTOS));
        assert_eq!(h.offered(cx), Vec::<String>::new());
    }

    #[gpui_kit::test]
    fn the_offer_follows_what_the_folder_holds(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        h.two_by_hand(cx);
        // Another program saves a photo, and one with a name the rule would give.
        let mut names = h.disk.names(PHOTOS);
        names.retain(|name| name != "album");
        names.extend(["IMG_0418.jpg", "Paris 0415.jpg"].map(str::to_owned));
        let mut items = vec![folder(PHOTOS, "album")];
        items.extend(names.iter().map(|name| file(PHOTOS, name, 100, 10)));
        h.disk.folder(PHOTOS, items);
        h.task(cx, |e, cx| e.reload(None, cx));
        assert_eq!(
            h.offered(cx),
            [REST[0], REST[2], REST[3], "IMG_0418.jpg > Paris 0418.jpg"],
            "the taken name is left out"
        );
    }

    #[gpui_kit::test]
    fn a_counter_goes_by_where_the_items_stood_in_the_list(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        let names = ["beach.jpg", "castle.jpg", "dunes.jpg", "forest.jpg"];
        h.disk
            .folder(PHOTOS, names.map(|name| file(PHOTOS, name, 100, 10)).into());
        h.task(cx, |e, cx| e.reload(None, cx));
        // The second and the third are numbered by hand: they sort after the others once renamed.
        h.rename(cx, "castle.jpg", "Trip 2.jpg");
        h.rename(cx, "dunes.jpg", "Trip 3.jpg");
        assert_eq!(h.offered(cx), ["beach.jpg > Trip 1.jpg", "forest.jpg > Trip 4.jpg"]);
    }

    #[gpui_kit::test]
    fn a_name_given_to_a_new_folder_is_no_rename_by_hand(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        h.rename(cx, "IMG_0412.jpg", "Paris 0412.jpg");
        h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
        assert!(h.task(cx, |e, cx| e.commit_rename("Paris 0413", cx)));
        assert!(h.disk.exists("C:\\photos\\Paris 0413"), "the new folder has its name");
        assert_eq!(h.offered(cx), Vec::<String>::new());
        h.rename(cx, "IMG_0413.jpg", "Paris 0413.jpg");
        assert_eq!(
            h.offered(cx),
            Vec::<String>::new(),
            "the new folder came between the two"
        );
    }

    #[gpui_kit::test]
    fn folders_and_files_are_series_of_their_own(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let h = harness(cx);
        let mut items: Vec<FileEntry> = ["album", "trip 1", "trip 2", "trip 3"]
            .map(|name| folder(PHOTOS, name))
            .into();
        items.extend((412..415).map(|n| file(PHOTOS, &format!("IMG_0{n}.jpg"), 100, 10)));
        h.disk.folder(PHOTOS, items);
        for name in ["trip 1", "trip 2", "trip 3"] {
            h.disk.folder(&format!("{PHOTOS}\\{name}"), Vec::new());
        }
        h.task(cx, |e, cx| e.reload(None, cx));
        h.rename(cx, "IMG_0412.jpg", "Paris 0412.jpg");
        h.rename(cx, "trip 1", "Trip one 1");
        assert_eq!(h.offered(cx), Vec::<String>::new(), "a file and a folder");
        h.rename(cx, "trip 2", "Trip one 2");
        assert_eq!(h.offered(cx), ["trip 3 > Trip one 3"]);
    }
}
