//! Time Machine's tests: the model (streaming, selection, the scrubbing cache, the source filter) and the view
//! (the rail, its keys and its playhead, the chips, Quick Look on a row), headless on GPUI's test platform.
#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

use super::*;
use crate::explorer;
use crate::explorer::NavOptions;
use crate::explorer::fake::{FakeDisk, file};
use crate::testing::{self, Scratch};
use glint_core::time_machine::Staged;
use glint_model::location::Location;
use glint_model::store::FontSize;
use glint_model::time_machine::{EntryDelta, MomentKind};
use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext, point};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn moment(id: &str, ts: i64, source: MomentSource) -> Moment {
    let kind = match source {
        MomentSource::VssShadow => MomentKind::RestorePoint,
        MomentSource::UsnActivity => MomentKind::JournalDay,
    };
    Moment {
        id: id.into(),
        timestamp_ms: ts,
        kind,
        detail: id.chars().take(7).collect(),
        shadow_path: matches!(source, MomentSource::VssShadow).then(|| format!("\\\\?\\shadow\\{id}")),
    }
}

fn entry_of(m: &Moment, name: &str, delta: EntryDelta) -> TimeEntry {
    TimeEntry {
        name: name.into(),
        dir: false,
        size: 10,
        modified: m.timestamp_ms,
        delta,
        restore: RestoreSource::ShadowPath(format!("shadow\\{}\\{name}", m.id).into()),
    }
}

/// A source whose moments come in two batches (the second after `gate` fires, so a test can look at the first
/// alone), counting every read, and staging into `staged`. It keeps the sink it was given last in `given`, so a test
/// can hand over a batch as a source still at work would.
struct Fake {
    first: Vec<Moment>,
    later: Vec<Moment>,
    gate: Option<async_channel::Receiver<()>>,
    given: Arc<Mutex<Option<MomentsSink>>>,
    reads: Arc<AtomicUsize>,
    staged: Arc<Mutex<Vec<String>>>,
    stage_to: Option<String>,
    restored: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn new(first: Vec<Moment>) -> Self {
        Fake {
            first,
            later: Vec::new(),
            gate: None,
            given: Arc::default(),
            reads: Arc::default(),
            staged: Arc::default(),
            stage_to: None,
            restored: Arc::default(),
        }
    }

    fn source(self) -> Source {
        let Fake {
            first,
            later,
            gate,
            given,
            reads,
            staged,
            stage_to,
            restored,
        } = self;
        Source {
            moments: Arc::new(move |_folder, sink| {
                let (first, later, gate) = (first.clone(), later.clone(), gate.clone());
                *given.lock().unwrap() = Some(sink.clone());
                Box::pin(async move {
                    let _ = sink(first);
                    if let Some(gate) = gate {
                        let _ = gate.recv().await;
                    }
                    if !later.is_empty() {
                        let _ = sink(later);
                    }
                    Ok(())
                })
            }),
            inspect: Arc::new(move |_folder, m| {
                reads.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move {
                    Ok(vec![
                        entry_of(&m, "lost.txt", EntryDelta::Deleted),
                        entry_of(&m, "notes.txt", EntryDelta::Unchanged),
                    ])
                })
            }),
            restore: Arc::new(move |folder, item| {
                let path = join_path(&folder, &item.name);
                restored.lock().unwrap().push(path.clone());
                Box::pin(async move { Ok(path) })
            }),
            stage: Arc::new(move |item| {
                let staged_path = stage_to
                    .clone()
                    .unwrap_or_else(|| format!("C:\\Temp\\staged-{}", item.name));
                staged.lock().unwrap().push(staged_path.clone());
                let staged = Staged {
                    path: staged_path.into(),
                    size: 16,
                };
                Box::pin(async move { Ok(staged) })
            }),
        }
    }
}

/// A window with the view in pane 0, the tab on `C:\Work`, Time Machine on, and the view focused.
fn open(
    cx: &mut TestAppContext,
    source: Source,
) -> (
    Entity<TimeMachineView>,
    VisualTestContext,
    TabId,
    Arc<Mutex<Vec<TimeMachineEvent>>>,
) {
    let disk = FakeDisk::new();
    disk.folder("C:\\Work", vec![file("C:\\Work", "notes.txt", 25, 0)]);
    cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, disk.source());
        init_with(cx, source);
    });
    let (mut visual, view) = testing::open_window(cx, |window, cx| cx.new(|cx| TimeMachineView::new(0, window, cx)));
    let events: Arc<Mutex<Vec<TimeMachineEvent>>> = Arc::default();
    let sink = events.clone();
    visual.update(|_, cx| {
        cx.subscribe(&view, move |_, ev: &TimeMachineEvent, _| {
            sink.lock().unwrap().push(ev.clone());
        })
        .detach();
        explorer(cx).update(cx, |e, cx| {
            e.navigate(Location::from_path("C:\\Work"), NavOptions::default(), cx);
        });
    });
    visual.run_until_parked();
    let tab = visual.update(|_, cx| explorer(cx).read(cx).active_tab_id());
    visual.update(|_, cx| toggle(cx, tab));
    visual.run_until_parked();
    let focus = view.read_with(&visual, |v, _| v.focus_handle.clone());
    visual.update(|window, cx| window.focus(&focus, cx));
    visual.update(TestWindowExt::render_frame);
    (view, visual, tab, events)
}

fn tab_state(visual: &mut VisualTestContext, tab: TabId) -> TabState {
    visual.update(|_, cx| shared(cx).read(cx).tabs.get(&tab).cloned().unwrap())
}

fn model(visual: &mut VisualTestContext) -> Entity<TimeMachineModel> {
    visual.update(|_, cx| shared(cx))
}

fn selected_id(visual: &mut VisualTestContext, tab: TabId) -> String {
    tab_state(visual, tab)
        .selected_moment()
        .map(|m| m.id.clone())
        .unwrap_or_default()
}

#[gpui_kit::test]
fn scrubber_loads_moments_switches_filters_and_emits_restore_and_compare(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut fake = Fake::new(vec![
        moment("m-new", 2_000_000_000_000, MomentSource::UsnActivity),
        moment("m-old", 1_000_000_000_000, MomentSource::VssShadow),
    ]);
    let restored = fake.restored.clone();
    let staged = fake.staged.clone();
    fake.stage_to = None;
    let (_view, mut visual, tab, events) = open(cx, fake.source());

    assert!(visual.update(|_, cx| visible(cx, tab)));

    // Chronological order: index 0 is m-old, index 1 is m-new (selected by default).
    let state = tab_state(&mut visual, tab);
    assert_eq!(state.moments.len(), 2);
    assert_eq!(state.moments[0].id, "m-old");
    assert_eq!(state.selected, 1);
    assert_eq!(state.entries.len(), 2);

    // Compare an entry of m-new against today.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("tm-compare", 1usize), cx);
    });
    visual.run_until_parked();
    assert!(staged.lock().unwrap().iter().any(|p| p.contains("notes.txt")));

    // Click the older stop and filter to Deleted.
    visual.update(|window, cx| window.click(("tm-moment", 0usize), cx));
    visual.run_until_parked();
    assert_eq!(selected_id(&mut visual, tab), "m-old");
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("tm-filter-deleted", cx);
    });
    visual.run_until_parked();
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("tm-restore", 0usize), cx);
    });
    visual.run_until_parked();

    assert_eq!(restored.lock().unwrap().as_slice(), &["C:\\Work\\lost.txt"]);
    let collected = events.lock().unwrap();
    assert!(collected.iter().any(|e| matches!(e, TimeMachineEvent::Compare { .. })));
    assert!(collected.iter().any(|e| matches!(e, TimeMachineEvent::Restored { .. })));
    drop(collected);

    // Esc / close button hides and clears cached tab state.
    visual.update(|window, cx| window.click("tm-close", cx));
    visual.run_until_parked();
    assert!(!visual.update(|_, cx| shows(cx, tab)));
    assert!(visual.update(|_, cx| !shared(cx).read(cx).tabs.contains_key(&tab)));
    assert!(visual.update(|_, cx| !shared(cx).read(cx).caches.contains_key(&tab)));
}

#[gpui_kit::test]
fn the_list_follows_the_marked_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = Fake::new(vec![moment("vss", 2_000_000_000_000, MomentSource::VssShadow)]).source();
    source.inspect = Arc::new(|_, m| {
        let entries = (0..60).map(|n| entry_of(&m, &format!("{n:02}.txt"), EntryDelta::Deleted));
        let entries = Ok(entries.collect());
        Box::pin(async { entries })
    });
    let (_view, mut visual, tab, _) = open(cx, source);
    assert!(!testing::has_id(&mut visual, ("tm-row", 50usize)), "not all fit");
    for _ in 0..51 {
        testing::press(&mut visual, "down");
    }
    assert_eq!(tab_state(&mut visual, tab).row, Some(50));
    assert!(testing::by_id(&mut visual, ("tm-row", 50usize)).visible());
}

#[gpui_kit::test]
fn the_first_stops_show_while_slower_sources_are_still_asked_and_the_selection_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (open_gate, gate) = async_channel::bounded::<()>(1);
    let mut fake = Fake::new(vec![
        moment("vss-b", 2_000_000_000_000, MomentSource::VssShadow),
        moment("vss-a", 1_800_000_000_000, MomentSource::VssShadow),
    ]);
    // The slower source brings a stop newer than anything the first had, and one older.
    fake.later = vec![
        moment("usn-new", 2_100_000_000_000, MomentSource::UsnActivity),
        moment("usn-old", 1_000_000_000_000, MomentSource::UsnActivity),
    ];
    fake.gate = Some(gate);
    let (_view, mut visual, tab, _) = open(cx, fake.source());

    // The fast source's stops are on the rail and the newest is read, with the other still pending.
    let state = tab_state(&mut visual, tab);
    assert!(state.loading.moments, "a source has not answered yet");
    assert_eq!(state.moments.len(), 2);
    assert_eq!(state.selected_moment().map(|m| m.id.as_str()), Some("vss-b"));
    assert_eq!(
        state.entries.len(),
        2,
        "the first stop was read while the others are asked"
    );
    visual.update(TestWindowExt::render_frame);
    assert!(visual.update(|window, _| {
        window
            .try_find_by_label("Windows restore point of vss-b, just now")
            .is_some()
    }));

    open_gate.send_blocking(()).unwrap();
    visual.run_until_parked();
    let state = tab_state(&mut visual, tab);
    assert!(!state.loading.moments);
    let ids: Vec<_> = state.moments.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["usn-old", "vss-a", "vss-b", "usn-new"], "merged, oldest first");
    assert_eq!(
        selected_id(&mut visual, tab),
        "vss-b",
        "the stop on screen stays selected"
    );
}

#[gpui_kit::test]
fn a_source_still_at_work_is_told_nobody_listens_once_time_machine_is_off_or_elsewhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The second batch waits, so the read is still at work when Time Machine goes.
    let (_open_gate, gate) = async_channel::bounded::<()>(1);
    let mut fake = Fake::new(vec![moment("vss-b", 2_000_000_000_000, MomentSource::VssShadow)]);
    fake.gate = Some(gate);
    let given = fake.given.clone();
    let (_view, mut visual, tab, _) = open(cx, fake.source());
    let late = || vec![moment("usn-late", 2_100_000_000_000, MomentSource::UsnActivity)];
    let sink = given.lock().unwrap().clone().expect("the read was given a sink");
    assert_eq!(
        sink(late()),
        ControlFlow::Continue(()),
        "taken while Time Machine is on"
    );
    // Taken in: nothing is left on its way that could wake the read.
    visual.run_until_parked();

    visual.update(|_, cx| toggle(cx, tab));
    visual.run_until_parked();
    assert_eq!(sink(late()), ControlFlow::Break(()), "nobody listens once it is off");

    // On again, then on another folder: the first folder's read is told nobody listens.
    visual.update(|_, cx| toggle(cx, tab));
    visual.run_until_parked();
    let sink = given.lock().unwrap().clone().expect("a read of its own");
    assert_eq!(sink(late()), ControlFlow::Continue(()));
    visual.run_until_parked();
    model(&mut visual).update(&mut visual, |model, cx| {
        model.show(tab, Some("C:\\Other".into()), cx);
    });
    visual.run_until_parked();
    assert_eq!(
        sink(late()),
        ControlFlow::Break(()),
        "nobody listens once the tab shows another folder"
    );
}

#[gpui_kit::test]
fn stepping_back_and_forth_shows_kept_stops_at_once_and_reads_each_stop_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let moments: Vec<Moment> = (0..6)
        .rev()
        .map(|i| {
            moment(
                &format!("vss-{i}"),
                1_000_000_000_000 + i * 1_000_000,
                MomentSource::VssShadow,
            )
        })
        .collect();
    let fake = Fake::new(moments);
    let reads = fake.reads.clone();
    let (_view, mut visual, tab, _) = open(cx, fake.source());
    let model = model(&mut visual);

    // On the newest stop (5): it was read, and so was its neighbour (4).
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    assert_eq!(tab_state(&mut visual, tab).selected, 5);

    // One step older: kept, on screen in the same update, no read; the next neighbour (3) is read ahead.
    let start = Instant::now();
    visual.update(|_, cx| model.update(cx, |m, cx| m.step_moment(tab, -1, None, cx)));
    let cached_step = start.elapsed();
    let state = tab_state(&mut visual, tab);
    assert_eq!(
        (state.selected, state.loading.entries, state.entries.len()),
        (4, false, 2)
    );
    assert_eq!(reads.load(Ordering::SeqCst), 2, "a kept stop is not read again");
    visual.run_until_parked();
    assert_eq!(reads.load(Ordering::SeqCst), 3, "the stop beyond it was read ahead");

    // Back and forth over kept stops reads nothing more.
    for delta in [-1, 1, 1, -1] {
        visual.update(|_, cx| model.update(cx, |m, cx| m.step_moment(tab, delta, None, cx)));
        assert!(!tab_state(&mut visual, tab).loading.entries);
        visual.run_until_parked();
    }
    assert!(
        reads.load(Ordering::SeqCst) <= 5,
        "only the stops beside the ones visited were read"
    );

    // A jump to a stop nobody read ahead has to be read: it shows "Reading…" until the read lands.
    let start = Instant::now();
    visual.update(|_, cx| model.update(cx, |m, cx| m.jump_moment(tab, true, cx)));
    assert!(tab_state(&mut visual, tab).loading.entries);
    visual.run_until_parked();
    let uncached_step = start.elapsed();
    assert!(!tab_state(&mut visual, tab).loading.entries);
    println!("time machine step: kept stop {cached_step:?} (shown in the same update), unread stop {uncached_step:?}");
}

#[gpui_kit::test]
fn the_rail_has_a_named_tick_per_stop_and_the_keys_move_the_playhead(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let now = i64::try_from(since_epoch.as_millis()).unwrap();
    let hour = 3_600_000;
    let (_view, mut visual, tab, _) = open(
        cx,
        Fake::new(vec![
            moment("vss-2", now - 2 * hour, MomentSource::VssShadow),
            moment("vss-1", now - 30 * hour, MomentSource::VssShadow),
            moment("usn-1", now - 100 * hour, MomentSource::UsnActivity),
        ])
        .source(),
    );
    visual.update(TestWindowExt::render_frame);
    let named = |visual: &mut VisualTestContext, label: &str| {
        visual.update(|window, _| window.try_find_by_label(label).is_some())
    };
    assert!(named(&mut visual, "Windows restore point of vss-2, 2 hours ago"));
    assert!(named(&mut visual, "Windows restore point of vss-1, 1 day ago"));
    assert!(named(&mut visual, "Journal activity, usn-1, 4 days ago"));
    assert!(named(&mut visual, "Time Machine position"));
    assert_eq!(
        visual.update(|window, _| window
            .find_all_by_role(Role::Button)
            .iter()
            .filter(|e| e
                .label()
                .is_some_and(|l| l.starts_with("Windows restore point") || l.starts_with("Journal activity")))
            .count()),
        3
    );

    assert_eq!(tab_state(&mut visual, tab).selected, 2);
    visual.update(|window, cx| window.press("left", cx));
    visual.run_until_parked();
    assert_eq!(tab_state(&mut visual, tab).selected, 1);
    visual.update(|window, cx| window.press("home", cx));
    visual.run_until_parked();
    assert_eq!(tab_state(&mut visual, tab).selected, 0);
    visual.update(|window, cx| window.press("left", cx));
    assert_eq!(tab_state(&mut visual, tab).selected, 0, "never past the oldest");
    visual.update(|window, cx| window.press("end", cx));
    visual.run_until_parked();
    assert_eq!(tab_state(&mut visual, tab).selected, 2);
    visual.update(|window, cx| window.press("right", cx));
    assert_eq!(tab_state(&mut visual, tab).selected, 2, "never past today");
}

#[gpui_kit::test]
fn dragging_the_playhead_snaps_to_stops_ticks_a_detent_for_each_and_reads_where_it_rests(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let day = 86_400_000;
    let base = 1_700_000_000_000;
    let fake = Fake::new(vec![
        moment("m4", base + 40 * day, MomentSource::VssShadow),
        moment("m3", base + 30 * day, MomentSource::VssShadow),
        moment("m2", base + 20 * day, MomentSource::VssShadow),
        moment("m1", base + 10 * day, MomentSource::VssShadow),
        moment("m0", base, MomentSource::VssShadow),
    ]);
    let reads = fake.reads.clone();
    let (_view, mut visual, tab, _) = open(cx, fake.source());
    visual.update(TestWindowExt::render_frame);
    assert_eq!(tab_state(&mut visual, tab).selected, 4);

    let at = |visual: &mut VisualTestContext, ix: usize| {
        visual.update(|window, _| {
            window
                .elements()
                .into_iter()
                .find(|e| {
                    e.label()
                        .is_some_and(|l| l.starts_with(&format!("Windows restore point of m{ix}")))
                })
                .map(|e| e.bounds().center())
                .unwrap()
        })
    };
    let (p4, p3, p1, p0) = (
        at(&mut visual, 4),
        at(&mut visual, 3),
        at(&mut visual, 1),
        at(&mut visual, 0),
    );
    let detents = || DETENTS.with(Cell::get);
    let before = detents();

    // Press on the newest stop (nothing changes), drag across 3, 1 and onto the oldest.
    visual.update(|window, cx| {
        window.pointer_down(p4, MouseButton::Left, cx);
        window.pointer_move(p3, Some(MouseButton::Left), cx);
        window.pointer_move(p1, Some(MouseButton::Left), cx);
        window.pointer_move(p0, Some(MouseButton::Left), cx);
    });
    assert_eq!(
        tab_state(&mut visual, tab).selected,
        0,
        "the playhead is on the stop the pointer is nearest"
    );
    assert_eq!(detents() - before, 3, "one detent for each stop it landed on");
    // The sweep read nothing but where it rests: the stops crossed were not read one by one.
    let reads_during = reads.load(Ordering::SeqCst);
    visual.update(|window, cx| window.pointer_up(p0, MouseButton::Left, cx));
    visual.run_until_parked();
    let state = tab_state(&mut visual, tab);
    assert!(!state.loading.entries && !state.deferred);
    assert_eq!(state.entries.len(), 2);
    assert!(
        reads.load(Ordering::SeqCst) - reads_during <= 2,
        "the stop it rests on, and its neighbour read ahead: {reads_during} then {}",
        reads.load(Ordering::SeqCst)
    );
}

#[gpui_kit::test]
fn source_chips_filter_the_rail_and_the_steps(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let base = 1_700_000_000_000;
    let (_view, mut visual, tab, _) = open(
        cx,
        Fake::new(vec![
            moment("v2", base + 25, MomentSource::VssShadow),
            moment("j1", base + 20, MomentSource::UsnActivity),
            moment("v1", base + 10, MomentSource::VssShadow),
        ])
        .source(),
    );
    visual.update(TestWindowExt::render_frame);
    let state = tab_state(&mut visual, tab);
    assert_eq!(
        state.sources_present(),
        [MomentSource::VssShadow, MomentSource::UsnActivity]
    );
    for label in ["All", "Windows Restore", "Journal"] {
        assert!(
            visual.update(|window, _| window
                .find_all_by_label(label)
                .iter()
                .any(|e| e.role() == Some(Role::Button))),
            "chip {label}"
        );
    }

    // Journal: the rail keeps one stop, and the selection moves to it.
    visual.update(|window, cx| window.click(("tm-source", 1usize), cx));
    visual.run_until_parked();
    let state = tab_state(&mut visual, tab);
    assert_eq!(state.source_filter, Some(MomentSource::UsnActivity));
    assert_eq!(state.visible().len(), 1);
    assert_eq!(selected_id(&mut visual, tab), "j1");
    visual.update(TestWindowExt::render_frame);
    assert!(visual.update(|window, _| {
        window
            .try_find_by_label("Windows restore point of v2, just now")
            .is_none()
    }));

    // Windows Restore: stepping goes between the restore points only, skipping the journal's stop between them.
    visual.update(|window, cx| window.click(("tm-source", 0usize), cx));
    visual.run_until_parked();
    assert_eq!(selected_id(&mut visual, tab), "v2", "the nearest restore point in time");
    visual.update(|window, cx| window.press("left", cx));
    assert_eq!(selected_id(&mut visual, tab), "v1");

    // All again; the filter is the tab's, and survives the folder changing under it.
    visual.update(|window, cx| window.click("tm-source-all", cx));
    assert_eq!(tab_state(&mut visual, tab).source_filter, None);
    visual.update(|window, cx| window.click(("tm-source", 0usize), cx));
    let model = model(&mut visual);
    visual.update(|_, cx| model.update(cx, |m, cx| m.load_folder(tab, "C:\\Work".into(), cx)));
    visual.run_until_parked();
    assert_eq!(tab_state(&mut visual, tab).source_filter, Some(MomentSource::VssShadow));
}

#[gpui_kit::test]
fn a_single_source_has_no_chips(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_view, mut visual, _tab, _) = open(
        cx,
        Fake::new(vec![moment("v1", 1_700_000_000_000, MomentSource::VssShadow)]).source(),
    );
    visual.update(TestWindowExt::render_frame);
    assert!(visual.update(|window, _| window.try_find_by_label("Windows Restore").is_none()));
    assert!(visual.update(|window, _| window.try_find_by_label("Journal").is_none()));
}

#[gpui_kit::test]
fn space_stages_the_row_and_opens_quick_look_over_time_machine_and_escape_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("tm-look");
    let file_path = dir.join("lost.txt");
    std::fs::write(&file_path, "the old version\n").unwrap();
    let mut fake = Fake::new(vec![moment("v1", 1_700_000_000_000, MomentSource::VssShadow)]);
    fake.stage_to = Some(file_path.to_string_lossy().into_owned());
    let staged = fake.staged.clone();
    let (_view, mut visual, tab, events) = open(cx, fake.source());

    // No row yet: Space does nothing. Down puts the keyboard on the first row (the deleted file).
    visual.update(|window, cx| window.press("space", cx));
    visual.run_until_parked();
    assert!(staged.lock().unwrap().is_empty());
    visual.update(|window, cx| window.press("down", cx));
    assert_eq!(tab_state(&mut visual, tab).row, Some(0));
    visual.update(|window, cx| window.press("down", cx));
    assert_eq!(tab_state(&mut visual, tab).row, Some(1));
    visual.update(|window, cx| window.press("up", cx));
    assert_eq!(tab_state(&mut visual, tab).row, Some(0));

    // Held, the key repeats while the version is copied out.
    visual.update(|window, cx| (0..3).for_each(|nth| window.key_down("space", nth > 0, cx)));
    visual.run_until_parked();
    assert_eq!(
        staged.lock().unwrap().len(),
        1,
        "the historical version was staged, once"
    );
    assert!(
        visual.update(WindowExt::has_active_dialog),
        "Quick Look is over Time Machine"
    );
    assert!(visual.update(|window, _| window.try_find_by_label("Quick Look: lost.txt").is_some()));
    assert!(
        visual.update(|window, _| window.try_find_by_label("Next item").is_none()),
        "one version of one file: there is no list to go through"
    );
    assert!(
        visual.update(|_, cx| shows(cx, tab)),
        "Time Machine is still there under it"
    );
    // What Quick Look does to a file has no meaning for a file as it was.
    for key in ["delete", "alt-1", "ctrl-z"] {
        visual.update(|window, cx| window.press(key, cx));
        visual.run_until_parked();
    }
    assert!(visual.update(|window, _| window.try_find_by_label("Quick Look: lost.txt").is_some()));
    assert!(file_path.exists());

    visual.update(|window, cx| window.press("escape", cx));
    visual.run_until_parked();
    assert!(
        !visual.update(WindowExt::has_active_dialog),
        "Escape closes Quick Look only"
    );
    assert!(visual.update(|_, cx| shows(cx, tab)));
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .all(|e| !matches!(e, TimeMachineEvent::Error { .. }))
    );
}

#[test]
fn a_file_the_journal_only_remembers_cannot_be_looked_at() {
    let m = moment("u", 1, MomentSource::UsnActivity);
    let mut e = entry_of(&m, "gone.txt", EntryDelta::Deleted);
    e.restore = RestoreSource::UsnMoved {
        now_path: None,
        was_path: "C:\\Work\\gone.txt".into(),
    };
    assert!(!look::can_look(&e));
    e.restore = RestoreSource::UsnMoved {
        now_path: Some("C:\\Elsewhere\\gone.txt".into()),
        was_path: "C:\\Work\\gone.txt".into(),
    };
    assert!(look::can_look(&e));
    e.dir = true;
    assert!(!look::can_look(&e));
    let _ = point(px(0.), px(0.));
}

/// Bug: with a larger text the date had no room beside the size and broke into two lines, in a row too low for them.
#[gpui_kit::test]
fn a_row_grows_with_the_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new(vec![moment("m-new", 2_000_000_000_000, MomentSource::VssShadow)]);
    let (_view, mut visual, _tab, _events) = open(cx, fake.source());
    for (size, rem) in [(FontSize::Medium, 16.), (FontSize::ExtraLarge, 20.)] {
        visual.update(|window, cx| {
            state::update(cx, |settings| settings.font_size = size);
            window.set_rem_size(theme::rem_size(cx));
            window.refresh();
        });
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
        let row = testing::by_id(&mut visual, ("tm-row", 0_usize)).bounds();
        assert_eq!(row.size.height, px(rem * 2.25));
    }
}

#[gpui_kit::test]
fn an_entry_row_says_its_name_and_what_changed(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let fake = Fake::new(vec![moment("m-new", 2_000_000_000_000, MomentSource::VssShadow)]);
    let (_view, mut visual, _tab, _events) = open(cx, fake.source());
    visual.update(TestWindowExt::render_frame);
    visual.update(|window, _| {
        // A deleted file's badge is in its label; an unchanged one has none.
        assert!(window.try_find_by_label("lost.txt, Deleted since").is_some());
        assert!(window.try_find_by_label("notes.txt").is_some());
    });
    // The name and the badge are set apart by the comma the language words, not by a ", " written in the code.
    let named = speaking(Language::Pseudo, || {
        let label = i18n::join(&["lost.txt", &t!("Deleted since")], i18n::Separator::Comma);
        visual.update(|window, cx| {
            window.refresh();
            window.render_frame(cx);
            window.try_find_by_label(&label).is_some()
        })
    });
    assert!(named);
}
