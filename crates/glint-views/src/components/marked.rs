//! What the rows read beyond the listing reaches them: every entry's marks while a tab's filter holds a marks key, or
//! its sort or its group is by a mark (`RowFacts::ask_all`), what every photo, video and song says of itself while
//! its sort is by that (`RowFacts::ask_all_media`), and what a plugin's column has for every item while its sort is by
//! that (`Columns::ask_all`). Once all of it is in, it is handed to the tab's rows, which are built once. At any other
//! time nothing is read and the rows cost what they cost.
//!
//! Only a tab a pane shows is asked about. Nothing here waits or loops: it runs when the explorer says a tab, its
//! listing or its view changed, when the rows' facts or the plugins' columns say something landed (a read, a mark
//! changed, a folder listed again) and when the settings change (the labels), and every run only reads what is in memory.

use crate::components::row_facts::{self, RowFacts};
use crate::explorer::{Explorer, ExplorerEvent, RowCells, RowFileMarks, RowFileMedia, Tab, TabId, try_explorer};
use crate::plugins::{self, Columns};
use crate::state::{self, UiState};
use glint_model::entries::FileEntry;
use glint_model::marks::Label;
use glint_model::plugins::OfPlugin;
use gpui_kit::{App, Entity, Global, Subscription};
use std::collections::HashMap;
use std::sync::Arc;

/// What the rows read beyond the listing, each read whole for a tab that needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    /// Every entry's marks, with this PC's labels: for a filter, a sort or a group by a mark.
    Marks,
    /// What every photo, video and song says of itself: for a sort by date taken, dimensions, duration, artist or
    /// album.
    Media,
    /// What the plugin's column that it is sorted by has for each.
    Cells,
}

/// Who has it.
struct Sources {
    facts: Entity<RowFacts>,
    columns: Entity<Columns>,
}

impl Kind {
    const ALL: [Kind; 3] = [Kind::Marks, Kind::Media, Kind::Cells];

    /// Whether `tab` holds some now.
    fn held(self, tab: &Tab) -> bool {
        match self {
            Kind::Marks => tab.row_marks().is_some(),
            Kind::Media => tab.row_media().is_some(),
            Kind::Cells => tab.row_cells().is_some(),
        }
    }

    /// Whether the tab's filter, sort or grouping reads it now.
    fn wanted(self, explorer: &Explorer, tab: TabId) -> bool {
        match self {
            Kind::Marks => explorer.wants_row_marks(tab),
            Kind::Media => explorer.wants_row_media(tab),
            Kind::Cells => explorer.wants_row_cells(tab).is_some(),
        }
    }

    /// Reads it for every one of the job's entries, but what is read already or on its way. Whether all of it is there,
    /// and still counts.
    fn ask_all(self, job: &Job, sources: &Sources, cx: &mut App) -> bool {
        let Sources { facts, columns } = sources;
        match self {
            Kind::Marks => facts.update(cx, |facts, cx| {
                facts.ask_all(&job.key, &job.entries, cx);
                facts.has_all(&job.key)
            }),
            Kind::Media => facts.update(cx, |facts, cx| {
                facts.ask_all_media(&job.key, &job.entries, cx);
                facts.has_all_media(&job.key)
            }),
            Kind::Cells => job.column.is_some_and(|column| {
                columns.update(cx, |columns, cx| {
                    columns.ask_all(&job.key, column, &job.entries, cx);
                    columns.all(&job.key, column, &job.entries).is_some()
                })
            }),
        }
    }

    /// Hands the job's tab what is read for its entries.
    fn hand(self, job: &Job, labels: &Arc<[Label]>, explorer: &Entity<Explorer>, sources: &Sources, cx: &mut App) {
        let Sources { facts, columns } = sources;
        match self {
            Kind::Marks => {
                let map: HashMap<_, _> = {
                    let facts = facts.read(cx);
                    // An item that isn't in the map has no marks, to all that read it: in a folder of 100,000 files
                    // that is nearly every one.
                    let marked = |e: &FileEntry| {
                        let marks = facts.marks_of(&job.key, &e.path).filter(|marks| !marks.is_empty())?;
                        Some((e.path.clone(), marks.clone()))
                    };
                    job.entries.iter().filter_map(marked).collect()
                };
                let marks = RowFileMarks {
                    marks: Arc::new(map),
                    labels: labels.clone(),
                };
                explorer.update(cx, |e, cx| e.set_row_marks(job.id, Some(marks), cx));
            }
            Kind::Media => {
                let media = RowFileMedia(Arc::new(facts.read(cx).media_among(&job.key, &job.entries)));
                explorer.update(cx, |e, cx| e.set_row_media(job.id, Some(media), cx));
            }
            Kind::Cells => {
                let all = |column| {
                    let values = columns.update(cx, |columns, _| columns.all(&job.key, column, &job.entries))?;
                    Some(RowCells { column, values })
                };
                let cells = job.column.and_then(all);
                explorer.update(cx, |e, cx| e.set_row_cells(job.id, cells, cx));
            }
        }
    }

    /// Lets the tab's go.
    fn let_go(self, tab: TabId, explorer: &Entity<Explorer>, cx: &mut App) {
        explorer.update(cx, |e, cx| match self {
            Kind::Marks => e.set_row_marks(tab, None, cx),
            Kind::Media => e.set_row_media(tab, None, cx),
            Kind::Cells => e.set_row_cells(tab, None, cx),
        });
    }
}

/// What a tab's map was made from, to tell whether a new one is needed.
struct Built {
    key: String,
    /// The plugin's column that it is of.
    column: Option<OfPlugin>,
    entries: Arc<[FileEntry]>,
    /// This PC's labels when it was made (marks go by them, media facts don't).
    labels: Arc<[Label]>,
    /// Every row's was read when it was made, and nothing has been said to change it since.
    ready: bool,
}

#[derive(Default)]
struct Follow {
    built: HashMap<(TabId, Kind), Built>,
    labels: Arc<[Label]>,
    _subscriptions: Vec<Subscription>,
}

impl Global for Follow {}

/// Follows the explorer, the rows' facts and the plugins' columns from now on. Called once, at start-up, after the first two
/// are there.
pub fn init(cx: &mut App) {
    if cx.try_global::<Follow>().is_some() {
        return;
    }
    let Some(explorer) = try_explorer(cx) else {
        return;
    };
    let facts = row_facts::shared(cx);
    let columns = plugins::columns(cx);
    let mut subscriptions = vec![
        cx.subscribe(&explorer, |_, event: &ExplorerEvent, cx| match event {
            ExplorerEvent::TabClosed { tab, .. } => {
                cx.global_mut::<Follow>().built.retain(|(id, _), _| id != tab);
                sync(cx);
            }
            ExplorerEvent::TabsChanged
            | ExplorerEvent::TabChanged(_)
            | ExplorerEvent::ListingChanged { .. }
            | ExplorerEvent::ViewChanged(_) => sync(cx),
            _ => {}
        }),
        cx.observe(&facts, |_, cx| sync(cx)),
        cx.observe(&columns, |_, cx| sync(cx)),
    ];
    if cx.try_global::<UiState>().is_some() {
        subscriptions.push(cx.observe_global::<UiState>(sync));
    }
    cx.set_global(Follow {
        _subscriptions: subscriptions,
        ..Follow::default()
    });
    sync(cx);
}

/// What one tab needs of this run, for one kind.
struct Job {
    id: TabId,
    kind: Kind,
    key: String,
    /// The plugin's column that it is sorted by.
    column: Option<OfPlugin>,
    entries: Arc<[FileEntry]>,
    wants: bool,
    shown: bool,
    holds: bool,
}

fn entries_of(tab: &Tab) -> Arc<[FileEntry]> {
    match &tab.find {
        Some(find) => find.entries.clone(),
        None => tab.shared_entries().unwrap_or_else(|| Arc::from(Vec::new())),
    }
}

fn sync(cx: &mut App) {
    let (Some(explorer), Some(facts)) = (try_explorer(cx), row_facts::try_shared(cx)) else {
        return;
    };
    let columns = plugins::columns(cx);
    let sources = Sources { facts, columns };
    let from_settings = state::try_settings(cx).map(|s| s.labels.clone()).unwrap_or_default();
    let labels = {
        let follow = cx.global_mut::<Follow>();
        if follow.labels[..] != from_settings[..] {
            follow.labels = from_settings.into();
        }
        follow.labels.clone()
    };
    let jobs: Vec<Job> = {
        let explorer = explorer.read(cx);
        let shown = explorer.visible_tabs();
        explorer
            .tabs()
            .flat_map(|tab| Kind::ALL.map(|kind| (tab, kind)))
            .filter(|(tab, kind)| kind.held(tab) || shown.contains(&tab.id))
            .map(|(tab, kind)| Job {
                id: tab.id,
                kind,
                key: tab.view_key(),
                column: (kind == Kind::Cells)
                    .then(|| explorer.wants_row_cells(tab.id))
                    .flatten(),
                entries: entries_of(tab),
                wants: kind.wanted(explorer, tab.id),
                shown: shown.contains(&tab.id),
                holds: kind.held(tab),
            })
            .collect()
    };
    for job in jobs {
        let slot = (job.id, job.kind);
        if !job.wants {
            cx.global_mut::<Follow>().built.remove(&slot);
            if job.holds {
                job.kind.let_go(job.id, &explorer, cx);
            }
            continue;
        }
        if !job.shown {
            continue;
        }
        if !job.kind.ask_all(&job, &sources, cx) {
            // The tab keeps what it had, unless that is another folder's or another column's.
            let follow = cx.global_mut::<Follow>();
            let is_other = |built: &Built| built.key != job.key || built.column != job.column;
            let other = follow.built.get(&slot).is_some_and(is_other);
            match follow.built.get_mut(&slot) {
                Some(built) if !other => built.ready = false,
                _ => {
                    follow.built.remove(&slot);
                    if job.holds {
                        job.kind.let_go(job.id, &explorer, cx);
                    }
                }
            }
            continue;
        }
        let current = cx.global::<Follow>().built.get(&slot).is_some_and(|built| {
            built.ready
                && built.key == job.key
                && built.column == job.column
                && Arc::ptr_eq(&built.entries, &job.entries)
                && (job.kind != Kind::Marks || Arc::ptr_eq(&built.labels, &labels))
        });
        if current {
            continue;
        }
        cx.global_mut::<Follow>().built.insert(
            slot,
            Built {
                key: job.key.clone(),
                column: job.column,
                entries: job.entries.clone(),
                labels: labels.clone(),
                ready: true,
            },
        );
        job.kind.hand(&job, &labels, &explorer, &sources, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::row_facts::{fake, init_with};
    use crate::explorer::fake::{FakeDisk, file, folder, tab_names};
    use crate::explorer::tags::{self, TagsChanged};
    use crate::explorer::{ExplorerHandle, NavOptions, ViewMode};
    use crate::testing;
    use glint_model::entries::{MediaFacts, Sort, SortKey};
    use glint_model::location::Location;
    use glint_model::marks::Marks;
    use gpui_kit::{AppContext as _, TestAppContext};

    struct World {
        explorer: Entity<Explorer>,
        backend: Arc<fake::MarksBackend>,
        /// What the files say of themselves, and every read of it.
        media: Arc<fake::Media>,
        disk: FakeDisk,
        rows_changed: std::rc::Rc<std::cell::Cell<usize>>,
    }

    fn marks(label: Option<&str>, tags: &[&str]) -> Marks {
        Marks {
            label: label.map(String::from),
            tags: tags.iter().map(ToString::to_string).collect(),
            comment: None,
        }
    }

    /// An explorer on a fake disk with `C:\a` (four files) and `C:\b`, the shared facts on a marks backend, and
    /// this file's follower.
    fn world(cx: &mut TestAppContext, items: &[(&str, Marks)]) -> World {
        world_saying(cx, items, Vec::new())
    }

    /// [`world`], with [`photos`] in `C:\p` too, and a media source that knows what `said` files say.
    fn world_saying(cx: &mut TestAppContext, items: &[(&str, Marks)], said: Vec<(&str, MediaFacts)>) -> World {
        cx.update(testing::init);
        let backend = fake::MarksBackend::with(items);
        let media = fake::Media::with(said);
        let disk = FakeDisk::new();
        disk.folder(
            "C:\\",
            vec![folder("C:\\", "a"), folder("C:\\", "b"), folder("C:\\", "p")],
        );
        disk.folder("C:\\p", photos());
        disk.folder(
            "C:\\a",
            vec![
                file("C:\\a", "a1.txt", 1, 1),
                file("C:\\a", "a2.txt", 1, 1),
                file("C:\\a", "a3.txt", 1, 1),
                file("C:\\a", "a4.txt", 1, 1),
            ],
        );
        disk.folder("C:\\b", vec![file("C:\\b", "b1.txt", 1, 1)]);
        let rows_changed = std::rc::Rc::new(std::cell::Cell::new(0));
        let explorer = cx.update(|cx| {
            let dyn_backend: Arc<dyn tags::Backend> = backend.clone();
            tags::init_with(cx, dyn_backend);
            init_with(cx, media.clone());
            let explorer = cx.new(|cx| Explorer::new(disk.source(), cx));
            cx.set_global(ExplorerHandle(explorer.clone()));
            let count = rows_changed.clone();
            cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
                if matches!(event, ExplorerEvent::RowsChanged(_)) {
                    count.set(count.get() + 1);
                }
            })
            .detach();
            row_facts::shared(cx);
            init(cx);
            explorer
        });
        let task = explorer.update(cx, |e, cx| {
            e.navigate_task(Location::from_path("C:\\a"), NavOptions::default(), cx)
        });
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        World {
            explorer,
            backend,
            media,
            disk,
            rows_changed,
        }
    }

    /// `C:\p`: a folder, a text file, and three photos whose dates taken, pixels, lengths, artists and albums each
    /// put them in another order than their names and dates modified do ([`photos_say`]).
    fn photos() -> Vec<FileEntry> {
        vec![
            folder("C:\\p", "sub"),
            file("C:\\p", "a.jpg", 1, 30),
            file("C:\\p", "b.jpg", 1, 20),
            file("C:\\p", "c.jpg", 1, 10),
            file("C:\\p", "notes.txt", 1, 400),
        ]
    }

    fn said(taken: i64, side: u32, seconds: f64, artist: &str, album: &str) -> MediaFacts {
        MediaFacts {
            taken: Some(taken),
            width: Some(side),
            height: Some(side),
            duration: Some(seconds),
            artist: Some(artist.into()),
            album: Some(album.into()),
            ..MediaFacts::default()
        }
    }

    /// What the photos of `C:\p` say.
    fn photos_say() -> Vec<(&'static str, MediaFacts)> {
        vec![
            ("C:\\p\\a.jpg", said(300, 100, 30., "Zed", "Zulu")),
            ("C:\\p\\b.jpg", said(100, 400, 10., "Muse", "alpha")),
            ("C:\\p\\c.jpg", said(200, 200, 20., "abba", "Mid")),
        ]
    }

    impl World {
        fn names(&self, cx: &TestAppContext) -> Vec<String> {
            tab_names(&self.explorer, cx)
        }

        fn go(&self, cx: &mut TestAppContext, path: &str) {
            let task = self.explorer.update(cx, |e, cx| {
                e.navigate_task(Location::parse(path), NavOptions::default(), cx)
            });
            cx.foreground_executor().block_test(task);
            cx.run_until_parked();
        }

        fn holds_media(&self, cx: &TestAppContext) -> bool {
            self.explorer
                .read_with(cx, |e, _| e.active_tab().is_some_and(|t| t.row_media().is_some()))
        }

        fn spec_has_media(&self, cx: &TestAppContext) -> bool {
            self.explorer.read_with(cx, |e, _| {
                e.active_tab()
                    .and_then(|t| t.rows_spec())
                    .is_some_and(|s| s.media.is_some())
            })
        }

        fn held(&self, cx: &TestAppContext) -> bool {
            self.explorer
                .read_with(cx, |e, _| e.active_tab().is_some_and(|t| t.row_marks().is_some()))
        }

        fn spec_has_marks(&self, cx: &TestAppContext) -> bool {
            self.explorer.read_with(cx, |e, _| {
                e.active_tab()
                    .and_then(|t| t.rows_spec())
                    .is_some_and(|s| s.marked.is_some())
            })
        }

        fn sort_by(&self, cx: &mut TestAppContext, key: SortKey) {
            self.explorer
                .update(cx, |e, cx| e.set_sort(Sort { key, desc: false }, cx));
            cx.run_until_parked();
        }

        fn wait_for(&self, cx: &mut TestAppContext, mut done: impl FnMut(&World, &mut TestAppContext) -> bool) {
            fake::settle(cx, |cx| done(self, cx));
        }
    }

    fn some_marks() -> Vec<(&'static str, Marks)> {
        vec![
            ("C:\\a\\a1.txt", marks(Some("Blue"), &[])),
            ("C:\\a\\a2.txt", marks(Some("Red"), &["work"])),
            ("C:\\a\\a3.txt", marks(None, &["home"])),
        ]
    }

    #[gpui_kit::test]
    fn a_tab_sorted_by_label_asks_for_every_rows_marks_once_and_a_tab_sorted_by_name_asks_for_nothing(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let w = world(cx, &some_marks());
        assert_eq!(w.backend.paths_read(), 0, "a name sort reads no marks");
        assert!(!w.held(cx) && !w.spec_has_marks(cx));
        w.sort_by(cx, SortKey::Label);
        w.wait_for(cx, |w, cx| w.held(cx));
        assert_eq!(w.backend.calls().len(), 1, "one call");
        assert_eq!(w.backend.paths_read(), 4);
        // The default labels' order: Red before Blue; the rest by name, then none.
        w.wait_for(cx, |w, cx| w.names(cx).first().map(String::as_str) == Some("a2.txt"));
        assert_eq!(w.names(cx), ["a2.txt", "a1.txt", "a3.txt", "a4.txt"]);
        // The map that is handed for it has the items that are marked, and no other.
        let mut handed = w.explorer.read_with(cx, |e, _| {
            let held = e.active_tab().and_then(|tab| tab.row_marks()).expect("it is held");
            let name = |path: &std::path::PathBuf| path.file_name().map(std::ffi::OsStr::to_owned);
            held.marks.keys().filter_map(name).collect::<Vec<_>>()
        });
        handed.sort();
        assert_eq!(handed, ["a1.txt", "a2.txt", "a3.txt"]);
        // Back to a name sort: the map is let go and nothing more is read.
        w.sort_by(cx, SortKey::Name);
        assert!(!w.held(cx) && !w.spec_has_marks(cx));
        assert_eq!(w.names(cx), ["a1.txt", "a2.txt", "a3.txt", "a4.txt"]);
        assert_eq!(w.backend.calls().len(), 1);
    }

    #[gpui_kit::test]
    fn a_marks_filter_shows_every_row_until_the_marks_are_in_then_only_the_tagged_and_clearing_it_lets_the_map_go(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let w = world(cx, &some_marks());
        w.explorer.update(cx, |e, cx| e.set_filter("tag:work", None, cx));
        // Not read yet (the read is on its way): every row shows.
        assert_eq!(w.names(cx).len(), 4);
        w.wait_for(cx, |w, cx| w.names(cx).len() == 1);
        assert_eq!(w.names(cx), ["a2.txt"]);
        w.explorer.update(cx, |e, cx| e.set_filter("", None, cx));
        cx.run_until_parked();
        assert_eq!(w.names(cx).len(), 4);
        assert!(!w.held(cx), "the map is let go");
    }

    #[gpui_kit::test]
    fn a_mark_changed_and_said_brings_the_rows_up_to_date_once_read_again_and_a_folder_listed_again_too(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let w = world(cx, &some_marks());
        w.explorer.update(cx, |e, cx| e.set_filter("tag:work", None, cx));
        w.wait_for(cx, |w, cx| w.names(cx).len() == 1);
        // a4 is tagged now, and the hub says so.
        w.backend.put("C:\\a\\a4.txt", marks(None, &["work"]));
        let hub = cx.update(tags::hub);
        hub.update(cx, |_, cx| {
            cx.emit(TagsChanged {
                paths: vec!["C:\\a\\a4.txt".into()],
            });
        });
        w.wait_for(cx, |w, cx| w.names(cx) == ["a2.txt", "a4.txt"]);
        // The folder is listed again: read again, and what is new in it shows.
        w.backend.put("C:\\a\\a1.txt", marks(None, &["work"]));
        let before = w.backend.calls().len();
        w.explorer.update(cx, |e, cx| e.reload(None, cx).detach());
        w.wait_for(cx, |w, cx| w.names(cx) == ["a1.txt", "a2.txt", "a4.txt"]);
        assert!(w.backend.calls().len() > before);
    }

    #[gpui_kit::test]
    fn the_same_marks_handed_over_twice_rebuild_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let w = world(cx, &some_marks());
        w.sort_by(cx, SortKey::Label);
        w.wait_for(cx, |w, cx| w.held(cx));
        w.wait_for(cx, |w, cx| w.names(cx).first().map(String::as_str) == Some("a2.txt"));
        let (tab, same) = w.explorer.read_with(cx, |e, _| {
            let tab = e.active_tab().expect("a tab");
            (tab.id, tab.row_marks().cloned())
        });
        let before = w.rows_changed.get();
        for _ in 0..2 {
            w.explorer.update(cx, |e, cx| e.set_row_marks(tab, same.clone(), cx));
        }
        cx.run_until_parked();
        assert_eq!(w.rows_changed.get(), before);
        // Nor does the follower, asked again by an unrelated change of the view, make another map.
        w.explorer.update(cx, |_, cx| cx.emit(ExplorerEvent::ViewChanged(tab)));
        cx.run_until_parked();
        assert_eq!(w.rows_changed.get(), before);
    }

    #[gpui_kit::test]
    fn a_tab_no_pane_shows_is_never_asked_about(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let w = world(cx, &some_marks());
        let first = w.explorer.read_with(cx, |e, _| e.active_tab_id());
        w.explorer
            .update(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
        cx.run_until_parked();
        let shown = w.explorer.read_with(cx, |e, _| e.active_tab_id());
        assert_ne!(first, shown);
        w.explorer.update(cx, |e, cx| e.set_filter("tag:work", Some(first), cx));
        // Whatever was asked is read before the count.
        fake::settle(cx, |cx| cx.update(|cx| !row_facts::shared(cx).read(cx).reading()));
        assert_eq!(w.backend.paths_read(), 0, "nothing asked for the tab out of sight");
        // Brought on screen, it is.
        w.explorer.update(cx, |e, cx| e.activate_tab(first, cx));
        w.wait_for(cx, |w, cx| w.names(cx) == ["a2.txt"]);
        // (Coming on screen lists the folder again, which reads again: the first call is what counts here.)
        assert_eq!(w.backend.calls().first().map(Vec::len), Some(4));
    }

    #[gpui_kit::test]
    fn a_list_sorted_by_date_taken_reads_each_photo_once_and_every_sort_by_what_files_say_goes_by_it(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let w = world_saying(cx, &[], photos_say());
        w.go(cx, "C:\\p");
        assert_eq!(w.media.paths_read(), 0, "a name sort reads nothing");
        w.sort_by(cx, SortKey::Taken);
        w.wait_for(cx, |w, cx| {
            w.names(cx) == ["sub", "b.jpg", "c.jpg", "a.jpg", "notes.txt"]
        });
        assert_eq!(w.media.paths_read(), 3, "each photo once, and nothing else");
        // What was read for the date taken orders the other sorts at once. A file that says nothing goes first.
        for (key, order) in [
            (SortKey::Dimensions, ["sub", "notes.txt", "a.jpg", "c.jpg", "b.jpg"]),
            (SortKey::Duration, ["sub", "notes.txt", "b.jpg", "c.jpg", "a.jpg"]),
            (SortKey::Artist, ["sub", "notes.txt", "c.jpg", "b.jpg", "a.jpg"]),
            (SortKey::Album, ["sub", "notes.txt", "b.jpg", "c.jpg", "a.jpg"]),
        ] {
            w.sort_by(cx, key);
            assert_eq!(w.names(cx), order, "{key:?}");
        }
        assert_eq!(w.media.paths_read(), 3);
        // Back to a name sort: the map is let go.
        w.sort_by(cx, SortKey::Name);
        assert!(!w.holds_media(cx) && !w.spec_has_media(cx));
        assert_eq!(w.names(cx), ["sub", "a.jpg", "b.jpg", "c.jpg", "notes.txt"]);
    }

    #[gpui_kit::test]
    fn a_grid_sorts_by_what_the_photos_say_too(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let w = world_saying(cx, &[], photos_say());
        w.go(cx, "C:\\p");
        w.explorer.update(cx, |e, cx| e.set_view(ViewMode::Grid, None, cx));
        w.sort_by(cx, SortKey::Dimensions);
        w.wait_for(cx, |w, cx| {
            w.names(cx) == ["sub", "notes.txt", "a.jpg", "c.jpg", "b.jpg"]
        });
        assert!(w.spec_has_media(cx));
    }

    #[gpui_kit::test]
    fn a_photo_saved_again_is_read_again_and_takes_its_new_place(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let w = world_saying(cx, &[], photos_say());
        w.go(cx, "C:\\p");
        w.sort_by(cx, SortKey::Taken);
        w.wait_for(cx, |w, cx| {
            w.names(cx) == ["sub", "b.jpg", "c.jpg", "a.jpg", "notes.txt"]
        });
        // a.jpg is saved again, and now says it was taken first of all.
        if let Ok(mut known) = w.media.facts.lock() {
            known.insert("C:\\p\\a.jpg".into(), said(50, 100, 30., "Zed", "Zulu"));
        }
        let mut saved = photos();
        if let Some(photo) = saved.iter_mut().find(|e| e.name == "a.jpg") {
            photo.modified += 1;
        }
        w.disk.folder("C:\\p", saved);
        w.explorer.update(cx, |e, cx| e.reload(None, cx).detach());
        w.wait_for(cx, |w, cx| {
            w.names(cx) == ["sub", "a.jpg", "b.jpg", "c.jpg", "notes.txt"]
        });
        assert_eq!(w.media.paths_read(), 4, "only the photo saved again is read again");
    }

    #[gpui_kit::test]
    fn more_than_five_thousand_photos_are_sorted_by_what_they_say_off_the_ui_thread(cx: &mut TestAppContext) {
        // Past `ROWS_IN_BACKGROUND`, rows that need sorting are built on a background thread.
        const MANY: u32 = 5_001;
        let _guard = testing::lock();
        let name = |i: u32| format!("p{i:05}.jpg");
        let paths: Vec<String> = (0..MANY).map(|i| format!("C:\\p\\{}", name(i))).collect();
        // The first by name is the widest, so by dimensions the order is the names' turned round.
        let said: Vec<(&str, MediaFacts)> = paths
            .iter()
            .zip(0..MANY)
            .map(|(path, i)| (path.as_str(), said(0, MANY - i, 0., "", "")))
            .collect();
        let w = world_saying(cx, &[], said);
        w.disk
            .folder("C:\\p", (0..MANY).map(|i| file("C:\\p", &name(i), 1, 1)).collect());
        w.go(cx, "C:\\p");
        w.sort_by(cx, SortKey::Dimensions);
        w.wait_for(cx, |w, cx| w.names(cx).first() == Some(&name(MANY - 1)));
        let names = w.names(cx);
        assert_eq!(names.len(), paths.len());
        assert!(names.windows(2).all(|pair| pair[0] > pair[1]), "the narrowest first");
        assert_eq!(w.media.paths_read(), paths.len(), "each photo once");
    }

    #[gpui_kit::test]
    fn the_gallery_sorted_by_date_taken_reads_nothing_as_its_listing_dates_each_photo_so(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let w = world_saying(cx, &[], photos_say());
        // The Gallery lists each photo with when it was taken as its date (`glint_core::gallery`).
        w.disk.folder(
            "shell:Gallery",
            vec![
                file("C:\\p", "a.jpg", 1, 300),
                file("C:\\p", "b.jpg", 1, 100),
                file("C:\\p", "c.jpg", 1, 200),
            ],
        );
        w.go(cx, "shell:Gallery");
        w.sort_by(cx, SortKey::Taken);
        assert_eq!(w.names(cx), ["b.jpg", "c.jpg", "a.jpg"]);
        assert!(!w.holds_media(cx));
        assert_eq!(w.media.paths_read(), 0);
        // A sort by what else they say reads them.
        w.sort_by(cx, SortKey::Dimensions);
        w.wait_for(cx, |w, cx| w.names(cx) == ["a.jpg", "c.jpg", "b.jpg"]);
        assert_eq!(w.media.paths_read(), 3);
    }
}
