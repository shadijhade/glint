//! Headless tests of the disk usage map: a fake measurement drawn as a map with its legend and totals, what
//! hovering and clicking do (drilling into a folder, going back out, opening a file), Stop, a failure, the keys, the
//! growth strip, the status bar's line, and the Arabic interface with an Arabic name. The measurement comes from a
//! fake [`Source`], so nothing touches the real core; the explorer runs on a fake disk.

use super::colors::{ColorMode, DAY_MS};
use super::model::{self, Ask, Fut, Source};
use super::*;
use crate::core_bridge::CallError;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{self, ExplorerEvent, Notice, Request};
use crate::platform::dragdrop::DropEffect;
use crate::testing;
use glint_model::entries::attr;
use glint_model::format::format_size;
use glint_model::location::{Location, Place};
use glint_model::paths::join_path;
use glint_model::style::TreemapTone;
use glint_model::usage::{NO_PARENT, SizedBy, UsageEngine, UsageGrowth, UsageMap, WAS_NOT_THERE};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// A node of a fixture map: name, folder or not, size, the node it is in, and how many days ago it changed.
type Node = (&'static str, bool, f64, u32, f64);

/// A map as core's measuring makes it: `nodes` in the index's order (the folder first, each folder's items
/// together after it).
fn build_map(path: &str, engine: UsageEngine, nodes: &[Node]) -> UsageMap {
    let count = nodes.len();
    let (mut first, mut end) = (vec![0u32; count], vec![0u32; count]);
    let mut paths: Vec<String> = Vec::new();
    for (i, (name, _, _, parent, _)) in nodes.iter().enumerate() {
        if i == 0 {
            paths.push(path.to_string());
            continue;
        }
        let p = *parent as usize;
        let at = u32::try_from(i).unwrap();
        paths.push(join_path(&paths[p], name));
        if end[p] == 0 {
            first[p] = at;
        }
        end[p] = at + 1;
    }
    let now = glint_model::num::nearest_f64(now_ms());
    UsageMap {
        path: path.to_string(),
        engine,
        sized_by: SizedBy::Length,
        elapsed: 1.5,
        limited: false,
        service_too_old: false,
        growth_too_old: false,
        growth: None,
        count,
        size: nodes.iter().map(|n| n.2).collect(),
        modified: nodes.iter().map(|n| now - n.4 * DAY_MS).collect(),
        attrs: nodes.iter().map(|n| if n.1 { attr::DIRECTORY } else { 0 }).collect(),
        parent: nodes
            .iter()
            .enumerate()
            .map(|(i, n)| if i == 0 { NO_PARENT } else { n.3 })
            .collect(),
        names: nodes.iter().map(|n| n.0.to_string()).collect(),
        paths,
        first,
        end,
    }
}

/// `C:\data`: a folder of pictures, a video and an Arabic-named document.
fn data_map(engine: UsageEngine) -> UsageMap {
    build_map(
        "C:\\data",
        engine,
        &[
            ("data", true, 1000., NO_PARENT, 0.),
            ("photos", true, 600., 0, 0.),
            ("movie.mp4", false, 250., 0, 40.),
            ("تقرير.pdf", false, 150., 0, 400.),
            ("a.png", false, 350., 1, 0.5),
            ("b.jpg", false, 250., 1, 3.),
        ],
    )
}

/// `C:\data\photos` on its own.
fn photos_map(engine: UsageEngine) -> UsageMap {
    build_map(
        "C:\\data\\photos",
        engine,
        &[
            ("photos", true, 600., NO_PARENT, 0.),
            ("a.png", false, 350., 0, 0.5),
            ("b.jpg", false, 250., 0, 3.),
        ],
    )
}

/// `map` by what its items take up on the disk: half of their sizes.
fn on_disk(map: UsageMap) -> UsageMap {
    UsageMap {
        engine: match map.engine {
            UsageEngine::Pdu => UsageEngine::Glint,
            engine => engine,
        },
        sized_by: SizedBy::Disk,
        size: map.size.iter().map(|size| size / 2.).collect(),
        ..map
    }
}

#[derive(Default)]
struct FakeState {
    maps: HashMap<(String, SizedBy), UsageMap>,
    asked: Vec<Ask>,
    cancelled: Vec<String>,
    held: HashSet<String>,
    gates: HashMap<String, (String, async_channel::Sender<bool>)>,
    errors: HashMap<String, String>,
    missing: Vec<String>,
}

/// The fake source: answers with the maps it was given, can hold an answer back, fail it, and sees Stop.
#[derive(Clone, Default)]
struct Fake {
    inner: Arc<Mutex<FakeState>>,
}

fn key(path: &str) -> String {
    path.trim_end_matches('\\').to_lowercase()
}

impl Fake {
    fn with(maps: Vec<UsageMap>) -> Self {
        let fake = Fake::default();
        for map in maps {
            let of = (key(&map.path), map.sized_by);
            fake.inner.lock().unwrap().maps.insert(of, map);
        }
        fake
    }

    fn hold(&self, path: &str) {
        self.inner.lock().unwrap().held.insert(key(path));
    }

    fn release(&self, path: &str) {
        let mut state = self.inner.lock().unwrap();
        state.held.remove(&key(path));
        for (wanted, sender) in state.gates.values() {
            if *wanted == key(path) {
                sender.try_send(true).ok();
            }
        }
    }

    fn fail(&self, path: &str, reason: &str) {
        self.inner.lock().unwrap().errors.insert(key(path), reason.into());
    }

    fn mend(&self, path: &str) {
        self.inner.lock().unwrap().errors.remove(&key(path));
    }

    fn asked(&self) -> Vec<Ask> {
        self.inner.lock().unwrap().asked.clone()
    }

    /// The folders asked for, as text.
    fn asked_paths(&self) -> Vec<String> {
        self.asked().into_iter().map(|a| a.folder.text().into_owned()).collect()
    }

    fn cancelled(&self) -> Vec<String> {
        self.inner.lock().unwrap().cancelled.clone()
    }

    fn set_missing(&self, paths: &[&str]) {
        self.inner.lock().unwrap().missing = paths.iter().map(ToString::to_string).collect();
    }
}

impl Source for Fake {
    fn measure(&self, ask: Ask) -> Fut<Result<UsageMap, CallError>> {
        let mut state = self.inner.lock().unwrap();
        state.asked.push(ask.clone());
        let wanted = key(&ask.folder.text());
        let held = state.held.contains(&wanted);
        let (sender, receiver) = async_channel::unbounded::<bool>();
        state.gates.insert(ask.lane.clone(), (wanted.clone(), sender));
        let answer = match state.errors.get(&wanted) {
            Some(reason) => Err(CallError::Failed(reason.clone())),
            None => state
                .maps
                .get(&(wanted.clone(), ask.sized_by))
                .cloned()
                .ok_or_else(|| CallError::Failed(format!("no map for {}", ask.folder.text()))),
        };
        Box::pin(async move {
            if held && !matches!(receiver.recv().await, Ok(true)) {
                return Err(CallError::Cancelled);
            }
            answer
        })
    }

    fn cancel(&self, lane: &str) {
        let mut state = self.inner.lock().unwrap();
        state.cancelled.push(lane.to_string());
        if let Some((_, sender)) = state.gates.get(lane) {
            sender.try_send(false).ok();
        }
    }

    fn missing(&self, paths: Vec<String>) -> Fut<Vec<String>> {
        let known = self.inner.lock().unwrap().missing.clone();
        Box::pin(async move { paths.into_iter().filter(|p| known.contains(p)).collect() })
    }
}

struct Env {
    visual: VisualTestContext,
    view: Entity<DiskUsage>,
    explorer: Entity<Explorer>,
    usage: Entity<Usage>,
    disk: FakeDisk,
    fake: Fake,
    tab: TabId,
    events: Rc<RefCell<Vec<DiskUsageEvent>>>,
    /// Files the explorer tried to open with their app: the fake disk has no app for any, so each one is
    /// reported as "couldn't open" with its path, which is how the tests see it.
    tried: Rc<RefCell<Vec<String>>>,
}

fn setup(cx: &mut TestAppContext, rtl: bool, fake: Fake) -> Env {
    cx.update(testing::init);
    testing::set_rtl(rtl);
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\data",
        vec![
            folder("C:\\data", "photos"),
            file("C:\\data", "movie.mp4", 250, 1),
            file("C:\\data", "تقرير.pdf", 150, 2),
        ],
    );
    disk.folder(
        "C:\\data\\photos",
        vec![
            file("C:\\data\\photos", "a.png", 350, 1),
            file("C:\\data\\photos", "b.jpg", 250, 2),
        ],
    );
    disk.folder("C:\\", vec![folder("C:\\", "data")]);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let source: Rc<dyn Source> = Rc::new(fake.clone());
    cx.update(|cx| model::init_with(cx, source));
    let explorer = cx.update(|cx| explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path("C:\\data"), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let (mut visual, view) = testing::open_window(cx, |window, cx| cx.new(|cx| DiskUsage::new(0, window, cx)));
    let usage = cx.update(shared);
    let tab = explorer.read_with(&visual, |e, _| e.pane_tab_id(0));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    visual.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &DiskUsageEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    let tried = Rc::new(RefCell::new(Vec::new()));
    let sink = tried.clone();
    visual.update(|_, cx| {
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::Notice(Notice::CouldNotOpenFile { path, .. }) = event {
                sink.borrow_mut().push(path.clone());
            }
        })
        .detach();
    });
    Env {
        visual,
        view,
        explorer,
        usage,
        disk,
        fake,
        tab,
        events,
        tried,
    }
}

impl Env {
    /// Lets the fake disk, the model's background work and the canvas measurement run until things are still.
    /// The test executor is deterministic: running it parked is enough, with no real waiting.
    fn settle(&mut self) {
        for _ in 0..12 {
            self.visual.run_until_parked();
            self.visual.update(TestWindowExt::render_frame);
        }
    }

    /// Settles until `done` holds, moving the executor's clock a moment per round so the app's timers run when
    /// they are due, with no real waiting.
    fn settle_until(&mut self, what: &str, mut done: impl FnMut(&mut Env) -> bool) {
        for _ in 0..300 {
            self.visual.run_until_parked();
            self.visual.update(TestWindowExt::render_frame);
            if done(self) {
                self.settle();
                return;
            }
            self.visual.executor().advance_clock(Duration::from_millis(1));
        }
        panic!("never happened: {what}");
    }

    /// Turns the tab's map on and waits until the map is drawn.
    fn show_map(&mut self) {
        let tab = self.tab;
        self.visual.update(|_, cx| set(cx, tab, true));
        self.wait_drawn();
    }

    fn wait_drawn(&mut self) {
        self.settle_until("the map is drawn", |env| {
            let view = env.view.clone();

            view.read_with(&env.visual, |v, cx| v.live(cx).is_some())
        });
    }

    /// The tab goes to `path`.
    fn go(&mut self, path: &str) {
        let task = self.explorer.update(&mut self.visual, |e, cx| {
            e.navigate_task(Location::parse(path), NavOptions::default(), cx)
        });
        self.visual.foreground_executor().block_test(task);
        self.settle();
    }

    fn run(&mut self) -> Option<model::Run> {
        let tab = self.tab;
        self.usage.read_with(&self.visual, |u, _| u.run(tab).cloned())
    }

    fn path(&mut self) -> String {
        self.explorer.read_with(&self.visual, |e, _| {
            e.pane_tab(0)
                .map(|t| t.location.text().into_owned())
                .unwrap_or_default()
        })
    }

    fn selection(&mut self) -> Vec<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            e.pane_tab(0)
                .map(|t| t.selection.iter().map(|p| p.to_str().unwrap().to_owned()).collect())
                .unwrap_or_default()
        })
    }

    fn plan(&mut self) -> Arc<Plan> {
        self.view
            .read_with(&self.visual, |v, _| v.drawn.as_ref().map(|d| d.plan.clone()))
            .expect("a plan is drawn")
    }

    fn shown(&mut self) -> Arc<Shown> {
        self.view
            .read_with(&self.visual, |v, _| v.drawn.as_ref().map(|d| d.shown.clone()))
            .expect("a map is drawn")
    }

    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    fn has_id(&mut self, id: &'static str) -> bool {
        testing::has_id(&mut self.visual, id)
    }

    fn role_of(&mut self, label: &str) -> Option<Role> {
        testing::role_of(&mut self.visual, label)
    }

    /// The middle of node `i` in the map's own pixels, mirrored if the plan is.
    fn middle_of(&mut self, node: usize) -> Point<Pixels> {
        let (x, y, w, h) = self.plan().rect(node);
        point(px(x + w / 2.), px(y + h / 2.))
    }

    fn node(&mut self, path: &str) -> usize {
        self.shown()
            .node_of(path)
            .unwrap_or_else(|| panic!("{path} is not in the map"))
    }

    /// A click in the middle of `path`'s tile (`count` is 1 for a click, 2 for a double-click).
    fn click_node(&mut self, path: &str, count: usize) {
        let node = self.node(path);
        let at = self.middle_of(node);
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click_with_options(
                ("disk-usage-map", 0usize),
                test::ClickOptions::new().with_offset(at).with_count(count),
                cx,
            );
        });
        self.settle();
    }

    /// The second click of a double click on `path`'s tile, whose first went to something else.
    fn second_click_node(&mut self, path: &str) {
        let node = self.node(path);
        let at = self.middle_of(node);
        let origin = self.view.read_with(&self.visual, |v, _| v.body.get().origin);
        testing::second_click_at(&mut self.visual, origin + at);
        self.settle();
    }

    /// The pointer over node `path`'s tile.
    fn hover_node(&mut self, path: &str) {
        let node = self.node(path);
        let at = self.middle_of(node);
        let origin = self.view.read_with(&self.visual, |v, _| v.body.get().origin);
        self.visual.update(|window, cx| {
            window.dispatch_event(
                MouseMoveEvent {
                    position: origin + at,
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }
                .to_platform_input(),
                cx,
            );
            window.render_frame(cx);
        });
    }

    fn right_click_node(&mut self, path: &str) {
        let node = self.node(path);
        let at = self.middle_of(node);
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click_with_options(
                ("disk-usage-map", 0usize),
                test::ClickOptions::new()
                    .with_offset(at)
                    .with_button(MouseButton::Right),
                cx,
            );
        });
        self.settle();
    }

    fn press(&mut self, key: &str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        });
        self.settle();
    }

    fn click(&mut self, id: &'static str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.settle();
    }
}

use gpui_kit::InputEvent as _;

#[gpui_kit::test]
fn a_measurement_is_drawn_as_a_map_with_its_legend_and_totals(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();

    let run = env.run().expect("the tab shows its map");
    assert!(run.current().is_some() && !run.running && run.error.is_empty());
    assert_eq!(env.fake.asked_paths(), ["C:\\data"]);
    // The index would have been asked for what grew: this many days back.
    let since = env.fake.asked()[0].since.expect("growth is asked for");
    let week = 7. * DAY_MS;
    assert!(
        (glint_model::num::nearest_f64(now_ms()) - since - week).abs() < 60_000.,
        "7 days by default"
    );

    // The photos folder is a frame around its two pictures; the other two files are tiles.
    let plan = env.plan();
    let shown = env.shown();
    let named = |nodes: &[u32]| -> Vec<String> { nodes.iter().map(|&n| shown.map.names[n as usize].clone()).collect() };
    assert_eq!(named(&plan.frames), ["photos"]);
    let mut blocks = named(&plan.blocks);
    blocks.sort();
    assert_eq!(blocks, ["a.png", "b.jpg", "movie.mp4", "تقرير.pdf"]);

    // The legend: bytes per kind among the files, biggest first.
    let legend: Vec<_> = plan.legend.iter().map(|(g, bytes)| (g.name, *bytes)).collect();
    assert_eq!(
        legend,
        [("Images", 600.), ("Videos", 250.), ("Documents", 150.)],
        "pictures 350 + 250, the video, the Arabic-named PDF"
    );
    assert!(!plan.whole_folders, "no folder is drawn whole");
    for name in ["Images", "Videos", "Documents"] {
        assert_eq!(env.role_of(name), Some(Role::Button), "{name} is a legend button");
    }
    assert!(!env.has("Folders"), "no Folders entry without folders drawn whole");

    // Names and sizes of the biggest items are the map's accessible name; the Arabic name is not isolated there.
    assert_eq!(
        env.role_of("Disk usage of data: photos 600 B, movie.mp4 250 B, تقرير.pdf 150 B, a.png 350 B and b.jpg 250 B"),
        Some(Role::Image)
    );
    // The status bar's line: who mapped it, what size, how long, and how long after the click it was shown.
    let line = env.visual.update(|_, cx| status(cx, env.tab)).expect("a status line");
    assert!(!line.busy);
    assert!(
        line.text.starts_with("pdu · mapped 1000 B in 1.5 ms · shown in "),
        "{}",
        line.text
    );
    assert!(
        line.tooltip
            .expect("a tooltip")
            .starts_with("pdu mapped this folder in 1.5 ms; it was on screen ")
    );
    // Without the times it says who mapped it and what size.
    let line = env.visual.update(|_, cx| {
        crate::state::update(cx, |s| s.status.hide_times = true);
        status(cx, env.tab)
    });
    let line = line.expect("a status line");
    assert_eq!((&*line.text, line.brief, line.tooltip), ("pdu · 1000 B", None, None));
}

/// [#177](https://github.com/shadijhade/glint/issues/177)
#[gpui_kit::test]
fn the_button_at_the_end_of_its_bar_closes_the_map(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut env = setup(cx, rtl, Fake::with(vec![data_map(UsageEngine::Pdu)]));
        env.show_map();
        let (bar, close) = env.visual.update(|window, cx| {
            window.render_frame(cx);
            let at = |id: &'static str| window.find(id).bounds();
            (at("disk-usage-bar"), at("disk-usage-close"))
        });
        let gap = if rtl {
            close.left() - bar.left()
        } else {
            bar.right() - close.right()
        };
        assert!(px(0.) <= gap && gap < px(16.), "{rtl}: {close:?} in {bar:?}");
        env.click("disk-usage-close");
        assert!(env.run().is_none(), "the tab shows its list");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_folder_opened_as_its_map_is_timed_to_the_map_not_to_a_list_that_comes_later(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    let took = |env: &mut Env| {
        env.explorer
            .read_with(&env.visual, |e, _| e.pane_tab(0).map_or(0.0, |tab| tab.shown_in))
    };
    assert_eq!(took(&mut env), 0.0, "nothing has shown the folder yet");
    env.show_map();
    let to_the_map = took(&mut env);
    assert!(to_the_map > 0.0);

    // The list is back and says that it is on screen.
    let tab = env.tab;
    env.visual.update(|_, cx| set(cx, tab, false));
    env.explorer.update(&mut env.visual, |e, cx| e.mark_shown(tab, cx));
    assert_eq!(took(&mut env), to_the_map);
}

#[gpui_kit::test]
fn tiles_fill_the_map_without_overlapping_and_are_hit_where_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    let plan = env.plan();
    let shown = env.shown();
    for &node in &plan.blocks {
        let (x, y, w, h) = plan.rect(node as usize);
        assert!(w > 0. && h > 0.);
        assert!(x >= 0. && y >= 0. && x + w <= plan.width + 0.5 && y + h <= plan.height + 0.5);
        // A point in the middle of a tile finds that tile, and nothing else.
        let hit = plan
            .hit(&shown, x + w / 2., y + h / 2.)
            .expect("a tile is under its middle");
        assert_eq!((hit.node, hit.rest), (node as usize, false));
    }
    // Outside the map is nothing.
    assert!(plan.hit(&shown, -1., 5.).is_none());
    // The biggest item of the folder (photos, 600 of 1000) has the most room.
    let area = |n: usize| {
        let (_, _, w, h) = plan.rect(n);
        w * h
    };
    assert!(area(1) > area(2) && area(2) > area(3));
}

#[gpui_kit::test]
fn hovering_an_item_explains_it_and_the_pointer_leaving_clears_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    env.hover_node("C:\\data\\movie.mp4");
    let shown = env.shown();
    let node = env.node("C:\\data\\movie.mp4");
    let lines = words::tooltip_lines(&shown.map, shown.entry(node), node, false, false);
    let label = words::tooltip_label(&lines);
    // Name, path, "size · share · type · exact bytes", when it changed, and what a click does.
    assert_eq!(lines[0].text, "movie.mp4");
    assert_eq!(lines[1].text, "C:\\data\\movie.mp4");
    assert!(lines[2].text.starts_with("250 B · 25% · "), "{}", lines[2].text);
    assert_eq!(lines.last().expect("a hint").text, "Double-click to open");
    // A screen reader hears them as the facts of one thing.
    assert!(
        label.starts_with("movie.mp4, C:\\data\\movie.mp4, 250 B · 25% · "),
        "{label}"
    );
    assert!(label.ends_with(", Double-click to open"), "{label}");
    assert_eq!(env.role_of(&label), Some(Role::Tooltip));

    // Over a folder's frame the hint says it maps the folder; over a file inside, it goes to the folder.
    env.hover_node("C:\\data\\photos\\a.png");
    let node = env.node("C:\\data\\photos\\a.png");
    let lines = words::tooltip_lines(&shown.map, shown.entry(node), node, false, false);
    assert_eq!(lines.last().expect("a hint").text, "Click to go to its folder");
    assert!(env.has(&words::tooltip_label(&lines)));

    // Leaving the map takes the tooltip away.
    env.view.update(&mut env.visual, DiskUsage::pointer_left);
    env.settle();
    assert!(!env.has(&label));
}

#[gpui_kit::test]
fn a_tooltips_lines_are_said_with_the_languages_separator(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    let (label, role) = speaking(Language::Pseudo, || {
        env.hover_node("C:\\data\\movie.mp4");
        let shown = env.shown();
        let node = env.node("C:\\data\\movie.mp4");
        let texts = words::tooltip_lines(&shown.map, shown.entry(node), node, false, false)
            .into_iter()
            .map(|line| line.text.to_string());
        // The pseudo-language words the catalog's "{line}, {part}" as "[{line}, {part} ·]".
        let label = texts
            .reduce(|line, part| format!("[{line}, {part} ·]"))
            .unwrap_or_default();
        let role = env.role_of(&label);
        (label, role)
    });
    assert_eq!(role, Some(Role::Tooltip), "{label}");
}

#[test]
fn a_tooltips_facts_are_set_apart_by_the_languages_separator() {
    use glint_model::i18n::{Language, speaking};
    // A folder of 1000 bytes with one item of 400 listed: the other 600 are its smaller items.
    let map = build_map(
        "C:\\data",
        UsageEngine::Pdu,
        &[("data", true, 1000., NO_PARENT, 0.), ("photos", true, 400., 0, 0.)],
    );
    // The pseudo-language words the catalog's "{line} · {part}" as "[{line} · {part} ·]".
    let dotted = |facts: Vec<String>| {
        facts
            .into_iter()
            .reduce(|line, part| format!("[{line} · {part} ·]"))
            .unwrap_or_default()
    };
    speaking(Language::Pseudo, || {
        let folder = words::tooltip_lines(&map, None, 1, false, false);
        let rest = words::tooltip_lines(&map, None, 0, true, false);
        assert_eq!(
            folder[2].text,
            dotted(vec![
                format_size(400),
                t!("{n}%", n = 40).to_string(),
                t!("Folder").into()
            ])
        );
        assert_eq!(
            rest[2].text,
            dotted(vec![format_size(600), t!("{n}%", n = 60).to_string()])
        );
    });
}

#[test]
fn a_stat_task_that_panicked_is_a_failure_not_an_empty_answer() {
    use glint_core::host::async_runtime::JoinError;
    let why = model::gone_of(Err(JoinError::Panicked("boom".into())));
    assert!(why.is_err(), "a task with no answer checked nothing");
    let gone = vec!["C:\\data\\movie.mp4".to_string()];
    assert_eq!(model::gone_of(Ok(gone.clone())), Ok(gone));
}

#[gpui_kit::test]
fn clicking_a_file_in_a_folder_goes_to_that_folder_and_up_comes_back_without_measuring_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(
        cx,
        false,
        Fake::with(vec![data_map(UsageEngine::Pdu), photos_map(UsageEngine::Pdu)]),
    );
    env.show_map();
    assert_eq!(env.path(), "C:\\data");

    // a.png is inside photos: the click goes to photos with a.png selected, and photos is mapped.
    env.click_node("C:\\data\\photos\\a.png", 1);
    env.settle_until("photos is mapped", |env| {
        env.run()
            .is_some_and(|r| r.folder == Location::parse("C:\\data\\photos") && r.current().is_some() && !r.running)
    });
    assert_eq!(env.path(), "C:\\data\\photos");
    assert_eq!(env.selection(), ["C:\\data\\photos\\a.png"]);
    assert_eq!(env.fake.asked_paths(), ["C:\\data", "C:\\data\\photos"]);
    env.wait_drawn();
    let map = env.shown().map.clone();
    assert_eq!((map.path.as_str(), map.count), ("C:\\data\\photos", 3));

    // Backspace goes up one folder, as Alt+Up does; the map of data pdu measured before is shown again at once.
    env.visual.update(|window, cx| {
        let focus = env.view.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    env.press("backspace");
    env.settle_until("back in data", |env| {
        env.run()
            .is_some_and(|r| r.folder == Location::parse("C:\\data") && r.current().is_some())
    });
    assert_eq!(env.path(), "C:\\data");
    assert_eq!(
        env.fake.asked_paths(),
        ["C:\\data", "C:\\data\\photos"],
        "a pdu map measured lately is shown again, not measured again"
    );
}

#[gpui_kit::test]
fn clicking_a_folder_maps_it_while_showing_its_part_of_the_map_meanwhile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::with(vec![data_map(UsageEngine::Pdu), photos_map(UsageEngine::Pdu)]);
    let mut env = setup(cx, false, fake.clone());
    env.show_map();
    fake.hold("C:\\data\\photos");
    // The folder's frame (not a file in it) is the photos folder itself.
    let photos = env.node("C:\\data\\photos");
    let (x, y, _, _) = env.plan().rect(photos);
    let at = point(px(x + 2.), px(y + 2.));
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click_with_options(
            ("disk-usage-map", 0usize),
            test::ClickOptions::new().with_offset(at),
            cx,
        );
    });
    env.settle_until("the part of the map shows", |env| env.run().is_some_and(|r| r.preview));
    let run = env.run().expect("a run");
    assert!(
        run.running && run.preview,
        "pdu measures while photos' part of the old map is shown"
    );
    assert_eq!(
        run.shown.as_ref().map(|s| s.map.path.clone()).as_deref(),
        Some("C:\\data\\photos")
    );
    let line = env.visual.update(|_, cx| status(cx, env.tab)).expect("a line");
    assert!(line.busy && line.text == "pdu · measuring…");
    fake.release("C:\\data\\photos");
    env.settle_until("the measurement arrives", |env| env.run().is_some_and(|r| !r.running));
    assert!(!env.run().expect("a run").preview);
}

#[gpui_kit::test]
fn a_file_at_the_top_is_selected_by_a_click_and_opened_by_the_second(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    env.click_node("C:\\data\\movie.mp4", 1);
    assert_eq!(env.selection(), ["C:\\data\\movie.mp4"]);
    assert!(env.tried.borrow().is_empty(), "one click only selects");
    assert_eq!(env.path(), "C:\\data", "and a file at the top stays in this folder");
    env.click_node("C:\\data\\movie.mp4", 2);
    env.settle();
    assert_eq!(
        *env.tried.borrow(),
        ["C:\\data\\movie.mp4"],
        "the second click opens it with its app"
    );
}

#[gpui_kit::test]
fn a_second_click_opens_only_a_file_that_the_first_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let maps = vec![data_map(UsageEngine::Pdu), photos_map(UsageEngine::Pdu)];
    let mut env = setup(cx, false, Fake::with(maps));
    env.show_map();
    env.second_click_node("C:\\data\\movie.mp4");
    assert_eq!(env.selection(), ["C:\\data\\movie.mp4"]);
    assert!(env.tried.borrow().is_empty(), "the file had one click");

    // The first click went to the file's folder, whose map has the file somewhere else.
    env.click_node("C:\\data\\photos\\a.png", 1);
    env.settle_until("photos is mapped", |env| {
        env.run()
            .is_some_and(|r| r.folder == Location::parse("C:\\data\\photos") && r.current().is_some() && !r.running)
    });
    env.wait_drawn();
    let node = env.node("C:\\data\\photos\\a.png");
    let at = env.view.read_with(&env.visual, |v, _| v.body.get().origin) + env.middle_of(node);
    testing::press_at(&mut env.visual, at, 2);
    env.settle();
    assert_eq!(env.path(), "C:\\data\\photos");
    assert_eq!(env.selection(), ["C:\\data\\photos\\a.png"]);
    assert!(env.tried.borrow().is_empty(), "the first click only went to it");
}

#[gpui_kit::test]
fn the_keys_step_through_the_items_open_and_clear(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    // Give the map the keyboard by clicking its empty root, which also clears the selection.
    env.visual.update(|window, cx| {
        let focus = env.view.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    env.press("down");
    assert_eq!(env.selection(), ["C:\\data\\photos"], "the biggest first");
    env.press("down");
    assert_eq!(env.selection(), ["C:\\data\\movie.mp4"]);
    env.press("end");
    assert_eq!(env.selection(), ["C:\\data\\تقرير.pdf"]);
    env.press("up");
    assert_eq!(env.selection(), ["C:\\data\\movie.mp4"]);
    env.press("home");
    assert_eq!(env.selection(), ["C:\\data\\photos"]);
    // Escape clears the selection.
    env.press("escape");
    assert_eq!(env.selection(), Vec::<String>::new());
    // Enter opens what is selected: a file opens in its app.
    env.press("right");
    env.press("right");
    assert_eq!(env.selection(), ["C:\\data\\movie.mp4"]);
    env.press("enter");
    assert_eq!(*env.tried.borrow(), ["C:\\data\\movie.mp4"]);
}

/// Of several items the files open, and many are asked about.
#[gpui_kit::test]
fn enter_opens_many_as_the_list_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let names = [
        "a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt", "h.txt", "i.txt", "j.txt", "k.txt",
    ];
    let mut nodes: Vec<Node> = vec![("data", true, 1200., NO_PARENT, 0.), ("photos", true, 100., 0, 0.)];
    nodes.extend(names.map(|name| (name, false, 100., 0, 0.)));
    let mut env = setup(
        cx,
        false,
        Fake::with(vec![build_map("C:\\data", UsageEngine::Pdu, &nodes)]),
    );
    env.show_map();
    let asked = Rc::new(RefCell::new(Vec::new()));
    let sink = asked.clone();
    let _watch = env.visual.update(|_, cx| {
        cx.subscribe(&env.explorer, move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::Request(Request::OpenMany { files }) = event {
                sink.borrow_mut().push(files.len());
            }
        })
    });
    let enter_on = |env: &mut Env, files: usize| {
        let files = names.iter().take(files).map(|name| format!("C:\\data\\{name}"));
        let paths: Vec<PathBuf> = files.chain(["C:\\data\\photos".into()]).map(PathBuf::from).collect();
        env.visual.update(|window, cx| {
            env.explorer.update(cx, |e, cx| e.set_selection(&paths, None, None, cx));
            let focus = env.view.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        env.press("enter");
    };
    enter_on(&mut env, 11);
    assert_eq!(*asked.borrow(), [11]);
    assert!(env.tried.borrow().is_empty(), "asked first");
    enter_on(&mut env, 2);
    assert_eq!(env.tried.borrow().len(), 2);
    assert_eq!(env.path(), "C:\\data", "the folder among them stays closed");
}

#[gpui_kit::test]
fn t_goes_round_type_age_and_growth_and_the_legend_follows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    env.visual.update(|window, cx| {
        let focus = env.view.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    assert_eq!(env.view.read_with(&env.visual, |v, _| v.color_mode()), ColorMode::Type);
    env.press("t");
    assert_eq!(env.view.read_with(&env.visual, |v, _| v.color_mode()), ColorMode::Age);
    env.settle_until("the age plan", |env| env.plan().mode == ColorMode::Age);
    // a.png changed 12 hours ago, b.jpg 3 days, movie.mp4 40 days, the PDF over a year: four bands, hot to frozen.
    let names: Vec<_> = env.plan().legend.iter().map(|(g, _)| g.name).collect();
    assert_eq!(names, ["Hot (<24h)", "Recent (≤7d)", "Cool (≤6m)", "Frozen (>1y)"]);
    assert_eq!(env.role_of("Hot (<24h)"), Some(Role::Button));
    assert_eq!(env.role_of("Age"), Some(Role::RadioButton));
    env.press("t");
    assert_eq!(
        env.view.read_with(&env.visual, |v, _| v.color_mode()),
        ColorMode::Growth
    );
    // pdu can't tell what grew: types stay, and the strip says where growth comes from.
    env.settle_until("the growth plan", |env| env.plan().mode == ColorMode::Growth);
    assert!(!env.plan().growing);
    assert!(env.has("What grew"));
    env.press("t");
    assert_eq!(env.view.read_with(&env.visual, |v, _| v.color_mode()), ColorMode::Type);
}

#[gpui_kit::test]
fn growth_colors_show_what_grew_and_the_days_picker_maps_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mb = f64::from(1u32 << 20);
    let mut map = build_map(
        "C:\\data",
        UsageEngine::Index,
        &[
            ("data", true, 10. * mb, NO_PARENT, 0.),
            ("cache", true, 6. * mb, 0, 0.),
            ("old.bin", false, 3. * mb, 0, 40.),
            ("new.log", false, mb, 0, 0.),
        ],
    );
    map.growth = Some(UsageGrowth {
        since: glint_model::num::nearest_f64(now_ms()) - DAY_MS,
        oldest: glint_model::num::nearest_f64(now_ms()) - 20. * DAY_MS,
        drive_then: 100. * mb,
        drive_now: 108. * mb,
        previous: vec![6. * mb, 2. * mb, 3. * mb, WAS_NOT_THERE],
    });
    let mut env = setup(cx, false, Fake::with(vec![map]));
    env.show_map();
    env.visual.update(|_, cx| {
        env.view.update(cx, |v, cx| v.set_mode(ColorMode::Growth, cx));
    });
    env.settle_until("the growth plan", |env| env.plan().mode == ColorMode::Growth);
    let plan = env.plan();
    assert!(plan.growing);
    let names: Vec<_> = plan.legend.iter().map(|(g, _)| g.name).collect();
    // new.log is new; cache tripled (+4 MB); old.bin is the same.
    assert_eq!(names, ["New since the mark", "Doubled or more", "Same"]);
    assert_eq!(env.role_of("Doubled or more"), Some(Role::Button));
    // The strip: the day choices (7 chosen) and the headline.
    assert_eq!(env.role_of("What grew in the last"), Some(Role::RadioGroup));
    assert_eq!(env.role_of("7 days"), Some(Role::RadioButton));
    let before = env.fake.asked().len();
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("disk-usage-days-2", cx);
    });
    env.settle();
    assert_eq!(env.visual.update(|_, cx| crate::state::settings(cx).growth_days), 30);
    let asked = env.fake.asked();
    assert_eq!(asked.len(), before + 1, "the folder is mapped again for the new span");
    let since = asked.last().and_then(|a| a.since).expect("since");
    assert!((glint_model::num::nearest_f64(now_ms()) - since - 30. * DAY_MS).abs() < 60_000.);
    // Growth in words.
    let (shown, headline) = (env.shown(), words::growth_headline("data", 4. * mb, 0.));
    assert!(headline.starts_with("data grew 4.0 MB since "), "{headline}");
    assert_eq!(
        words::growth_line(&shown.map, 3).unwrap_or_default().split(' ').next(),
        Some("New")
    );
}

#[gpui_kit::test]
fn f5_reads_the_folder_again_and_measures_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    env.visual.update(|window, cx| {
        let focus = env.view.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    let listed = env.disk.listed().len();
    assert_eq!(env.fake.asked().len(), 1);
    env.press("f5");
    env.settle_until("measured again", |env| env.fake.asked().len() == 2);
    assert!(env.disk.listed().len() > listed, "the folder is read again too");
    assert_eq!(env.fake.asked()[1].folder, Location::parse("C:\\data"));
    // So does the key that a person chose in its place.
    env.visual
        .update(|_, cx| testing::choose_keys(cx, r#"{"Refresh":["F9"]}"#));
    env.press("f5");
    env.press("f9");
    env.settle_until("measured once more", |env| env.fake.asked().len() == 3);
}

#[gpui_kit::test]
fn stop_ends_a_slow_measurement_and_measure_again_runs_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::with(vec![data_map(UsageEngine::Pdu)]);
    fake.hold("C:\\data");
    let mut env = setup(cx, false, fake.clone());
    let tab = env.tab;
    env.visual.update(|_, cx| set(cx, tab, true));
    env.settle();
    // pdu is working: the page says so, with a way to stop it, and nothing is drawn yet.
    let run = env.run().expect("a run");
    assert!(run.running && run.shown.is_none());
    assert_eq!(env.role_of("Measuring “data” with pdu…"), Some(Role::Status));
    assert_eq!(env.role_of("Stop"), Some(Role::Button));
    assert_eq!(
        env.visual
            .update(|_, cx| status(cx, tab))
            .map(|l| (l.busy, l.text.to_string())),
        Some((true, "pdu · measuring…".to_string()))
    );
    env.click("disk-usage-stop");
    env.settle_until("stopped", |env| env.run().is_some_and(|r| !r.running));
    assert_eq!(fake.cancelled(), [tab.to_string()]);
    let run = env.run().expect("a run");
    assert!(run.error.is_empty(), "Stop is not a failure");
    assert_eq!(env.role_of("Measuring stopped."), Some(Role::Status));
    assert_eq!(env.role_of("Measure again"), Some(Role::Button));
    // Measure again: it runs once more, and this time it is let through.
    fake.release("C:\\data");
    env.click("disk-usage-measure-again");
    env.wait_drawn();
    assert_eq!(fake.asked().len(), 2);
    assert!(env.run().is_some_and(|r| r.current().is_some()));
}

#[gpui_kit::test]
fn a_stopped_map_is_not_measured_again_because_its_folder_changed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::with(vec![data_map(UsageEngine::Pdu), photos_map(UsageEngine::Pdu)]);
    fake.hold("C:\\data");
    let mut env = setup(cx, false, fake.clone());
    let tab = env.tab;
    env.visual.update(|_, cx| set(cx, tab, true));
    env.settle();
    env.click("disk-usage-stop");
    // The folder is read again, as it is when something in it changes.
    let reading = env.explorer.update(&mut env.visual, |e, cx| e.reload(Some(tab), cx));
    env.visual.foreground_executor().block_test(reading);
    env.settle();
    assert_eq!(fake.asked_paths(), ["C:\\data"]);
    assert_eq!(env.role_of("Measuring stopped."), Some(Role::Status));
    // Another folder is measured as ever, and so is this one on the way back.
    env.go("C:\\data\\photos");
    env.go("C:\\data");
    assert_eq!(fake.asked_paths(), ["C:\\data", "C:\\data\\photos", "C:\\data"]);
    // The window put away in the tray stops it as well.
    env.usage.update(&mut env.visual, Usage::stop_all);
    env.settle();
    assert_eq!(env.role_of("Measuring stopped."), Some(Role::Status));
}

#[gpui_kit::test]
fn leaving_a_folder_stops_pdu_where_nothing_else_is_measured_instead(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::with(vec![data_map(UsageEngine::Pdu), photos_map(UsageEngine::Pdu)]);
    let mut env = setup(cx, false, fake.clone());
    env.disk.folder(glint_model::paths::RECYCLE_BIN, Vec::new());
    let lane = env.tab.to_string();
    env.show_map();
    fake.hold("C:\\data\\photos");
    env.go("C:\\data\\photos");
    env.go("C:\\data");
    assert_eq!(
        fake.cancelled(),
        [lane.as_str()],
        "its map is known, so it is only shown again"
    );
    env.go("C:\\data\\photos");
    env.go(glint_model::paths::RECYCLE_BIN);
    assert_eq!(fake.cancelled(), [lane.as_str(); 2], "the Recycle Bin has no map");
    fake.release("C:\\data\\photos");
    env.go("C:\\data\\photos");
    assert!(
        env.run().is_some_and(|run| run.current().is_some()),
        "measured on the way back"
    );
}

#[gpui_kit::test]
fn the_status_line_is_read_from_the_right_in_arabic_after_the_engines_name(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let fake = Fake::with(vec![data_map(UsageEngine::Pdu)]);
    fake.hold("C:\\data");
    let mut env = setup(cx, false, fake.clone());
    let tab = env.tab;
    env.visual.update(|_, cx| set(cx, tab, true));
    env.settle();
    let said =
        |env: &mut Env| speaking(Language::Ar, || env.visual.update(|_, cx| status(cx, tab))).expect("a status line");
    let measuring = said(&mut env);
    fake.release("C:\\data");
    env.wait_drawn();
    let measured = said(&mut env);
    assert!(measuring.busy && !measured.busy);
    for line in [measuring, measured] {
        assert!(line.text.starts_with("\u{200F}pdu · "), "{:?}", line.text);
    }
}

#[gpui_kit::test]
fn a_failed_measurement_says_why_and_try_again_works(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::with(vec![data_map(UsageEngine::Pdu)]);
    fake.fail("C:\\data", "Failed to start pdu: not found");
    let mut env = setup(cx, false, fake.clone());
    let tab = env.tab;
    env.visual.update(|_, cx| set(cx, tab, true));
    env.settle_until("the failure", |env| env.run().is_some_and(|r| !r.error.is_empty()));
    assert_eq!(env.role_of("Couldn't map “data”"), Some(Role::Alert));
    assert_eq!(
        env.run().map(|r| r.error).as_deref(),
        Some("Failed to start pdu: not found")
    );
    assert!(
        env.visual.update(|_, cx| status(cx, tab)).is_none(),
        "nothing to say about a map that isn't there"
    );
    fake.mend("C:\\data");
    env.click("disk-usage-retry");
    env.wait_drawn();
    assert!(env.run().is_some_and(|r| r.error.is_empty() && r.current().is_some()));
}

#[gpui_kit::test]
fn an_empty_folder_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let empty = build_map("C:\\data", UsageEngine::Pdu, &[("data", true, 0., NO_PARENT, 0.)]);
    let mut env = setup(cx, false, Fake::with(vec![empty]));
    let tab = env.tab;
    env.visual.update(|_, cx| set(cx, tab, true));
    env.settle_until("the map", |env| env.run().is_some_and(|r| r.current().is_some()));
    assert_eq!(env.role_of("This folder is empty."), Some(Role::Status));
}

#[gpui_kit::test]
fn toggling_a_tab_off_stops_pdu_and_closing_the_tab_drops_the_map(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::with(vec![data_map(UsageEngine::Pdu)]);
    fake.hold("C:\\data");
    let mut env = setup(cx, false, fake.clone());
    let tab = env.tab;
    assert!(!env.visual.update(|_, cx| shows(cx, tab)));
    env.visual.update(|_, cx| toggle(cx, tab));
    env.settle();
    assert!(env.visual.update(|_, cx| shows(cx, tab) && visible(cx, tab)));
    env.visual.update(|_, cx| toggle(cx, tab));
    env.settle();
    assert!(!env.visual.update(|_, cx| shows(cx, tab)), "back to the list");
    assert_eq!(fake.cancelled(), [tab.to_string()], "the pdu run that was going stops");

    // A second tab's map goes when the tab closes.
    env.visual.update(|_, cx| {
        env.explorer
            .update(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\data")), cx));
    });
    env.settle();
    let second = env.explorer.read_with(&env.visual, |e, _| e.active_tab_id());
    assert_ne!(second, tab);
    fake.release("C:\\data");
    env.visual.update(|_, cx| set(cx, second, true));
    env.settle();
    assert!(env.visual.update(|_, cx| shows(cx, second)));
    env.visual
        .update(|_, cx| env.explorer.update(cx, |e, cx| e.close_tab(Some(second), cx)));
    env.settle();
    assert!(
        !env.visual.update(|_, cx| shows(cx, second)),
        "the closed tab took its map along"
    );
}

#[gpui_kit::test]
fn this_pc_and_search_results_keep_their_own_views(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    let tab = env.tab;
    env.visual.update(|_, cx| set(cx, tab, true));
    env.settle();
    assert!(env.visual.update(|_, cx| visible(cx, tab)));
    let task = env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate_task(Location::Place(Place::ThisPc), NavOptions::default(), cx)
    });
    env.visual.foreground_executor().block_test(task);
    env.settle();
    assert!(
        env.visual.update(|_, cx| shows(cx, tab) && !visible(cx, tab)),
        "the run waits; This PC draws This PC"
    );
}

#[gpui_kit::test]
fn renaming_hands_over_to_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    env.click_node("C:\\data\\movie.mp4", 1);
    let tab = env.tab;
    env.visual.update(|_, cx| {
        env.explorer
            .update(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\data\\movie.mp4")), cx));
    });
    env.settle();
    assert!(
        !env.visual.update(|_, cx| shows(cx, tab)),
        "names are edited in the list"
    );
    assert_eq!(
        env.explorer
            .read_with(&env.visual, |e, _| e.pane_tab(0).and_then(|t| t.renaming.clone()))
            .as_deref(),
        Some(Path::new("C:\\data\\movie.mp4"))
    );
}

#[gpui_kit::test]
fn right_click_selects_the_item_and_asks_for_its_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    env.right_click_node("C:\\data\\photos\\b.jpg");
    assert_eq!(env.selection(), ["C:\\data\\photos\\b.jpg"]);
    let events = env.events.borrow().clone();
    let [DiskUsageEvent::ItemMenu { entries, .. }] = events.as_slice() else {
        panic!("one item menu, got {events:?}")
    };
    assert_eq!(
        entries.iter().map(|e| e.path.to_str().unwrap()).collect::<Vec<_>>(),
        ["C:\\data\\photos\\b.jpg"]
    );
    env.events.borrow_mut().clear();
}

/// F7 takes what the map has selected, as Enter does: the tab doesn't list an item deeper than the folder's own.
#[gpui_kit::test]
fn f7_puts_an_item_deeper_down_in_a_new_folder_beside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    env.right_click_node("C:\\data\\photos\\b.jpg");
    env.visual.update(|window, cx| {
        let focus = env.view.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    env.press("f7");
    assert_eq!(env.disk.names("C:\\data\\photos\\b"), ["b.jpg"]);
    assert_eq!(env.path(), "C:\\data");
}

#[gpui_kit::test]
fn right_click_where_no_item_is_asks_for_the_folder_s_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The folder holds 1200 but its items add up to 1000: the rest is "smaller items" of the folder itself.
    let mut map = data_map(UsageEngine::Pdu);
    map.size[0] = 1200.;
    let mut env = setup(cx, false, Fake::with(vec![map]));
    env.show_map();
    let (x, y, w, h) = env.plan().rest_rect(0);
    assert!(w > 0. && h > 0., "the folder has a room for its smaller items");
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click_with_options(
            ("disk-usage-map", 0usize),
            test::ClickOptions::new()
                .with_offset(point(px(x + w / 2.), px(y + h / 2.)))
                .with_button(MouseButton::Right),
            cx,
        );
    });
    let events = env.events.borrow().clone();
    assert!(
        matches!(events.as_slice(), [DiskUsageEvent::FolderMenu { folder, .. }] if folder.text() == "C:\\data"),
        "{events:?}"
    );
    // A left click there clears the selection rather than mapping anything.
    env.click_node("C:\\data\\movie.mp4", 1);
    assert_eq!(env.selection().len(), 1);
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click_with_options(
            ("disk-usage-map", 0usize),
            test::ClickOptions::new().with_offset(point(px(x + w / 2.), px(y + h / 2.))),
            cx,
        );
    });
    env.settle();
    assert_eq!(env.selection(), Vec::<String>::new());
    assert_eq!(env.path(), "C:\\data");
}

#[gpui_kit::test]
fn the_menu_key_asks_for_the_selection_s_menu_at_its_corner(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    env.click_node("C:\\data\\movie.mp4", 1);
    env.view.update(&mut env.visual, DiskUsage::keyboard_menu);
    let events = env.events.borrow().clone();
    let (x, y, _, h) = env.plan().rect(env.node("C:\\data\\movie.mp4"));
    let origin = env.view.read_with(&env.visual, |v, _| v.body.get().origin);
    let [
        DiskUsageEvent::ItemMenu {
            entries,
            position,
            shift: false,
        },
    ] = events.as_slice()
    else {
        panic!("one item menu, got {events:?}")
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(*position, origin + point(px(x), px(y + h)), "the bottom start corner");
}

#[gpui_kit::test]
fn free_up_space_and_the_instant_search_buttons_ask_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut old = data_map(UsageEngine::Pdu);
    old.service_too_old = true;
    let mut env = setup(cx, false, Fake::with(vec![old]));
    env.show_map();
    assert_eq!(
        env.role_of("Free up space"),
        Some(Role::Button),
        "the button's name is its label"
    );
    env.click("disk-usage-free-up");
    env.click("disk-usage-update-service");
    let events = env.events.borrow().clone();
    assert_eq!(
        events,
        [
            DiskUsageEvent::FreeUpSpace {
                folder: "C:\\data".into()
            },
            DiskUsageEvent::EnableInstantSearch
        ]
    );
}

#[gpui_kit::test]
fn a_tight_map_keeps_what_is_in_its_bar_whole_and_leaves_the_name_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    for (wide, named) in [(640., true), (240., false)] {
        env.visual.simulate_resize(size(px(wide), px(600.)));
        // The first frame tells how wide the map is.
        env.has("Free up space");
        assert_eq!(env.has_id("disk-usage-folder"), named, "{wide}");
        let button = testing::bounds_of(&mut env.visual, "disk-usage-free-up");
        assert!(button.right() <= px(wide), "{wide}: {button:?}");
        let (legend, kind) = env.visual.update(|window, _| {
            let kind = window.try_find(("disk-usage-legend", 0_usize));
            (
                window.find("disk-usage-legend").bounds(),
                kind.map(|kind| kind.bounds()),
            )
        });
        // What has no room is on a second line, which the legend doesn't show.
        let seen = kind.filter(|kind| kind.intersects(&legend));
        assert_eq!(
            seen.is_some(),
            named,
            "{wide}: a kind of files has no room in the narrow one"
        );
        assert!(seen.is_none_or(|kind| kind.left() >= legend.left()), "{wide}: {kind:?}");
    }
}

/// A portable copy can't change an installed Glint's service, so its map has no button for that.
#[gpui_kit::test]
fn a_portable_copys_map_has_no_button_for_instant_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let mut old = data_map(UsageEngine::Pdu);
    old.service_too_old = true;
    let mut env = setup(cx, false, Fake::with(vec![old]));
    env.show_map();
    assert_eq!(env.role_of("Free up space"), Some(Role::Button));
    assert_eq!(env.role_of("Update instant search"), None);
}

/// A run on `folder` showing `map`, as the model keeps it.
fn run_of(map: UsageMap, folder: &str) -> model::Run {
    let folder = Location::parse(folder);
    let shown = Shown::new(folder.clone(), map);
    model::Run {
        id: 1,
        folder,
        sized_by: SizedBy::Length,
        shown: Some(Arc::new(shown)),
        running: false,
        engine: UsageEngine::Pdu,
        pace: model::Pace::Slow,
        error: String::new(),
        started: std::time::Instant::now(),
        shown_in: None,
        preview: false,
        stopped: false,
    }
}

#[test]
fn free_up_space_follows_the_maps_folder_not_who_drew_it() {
    // A folder on a disk: offered, whoever drew the map (the dialog is what refuses a place).
    for engine in [UsageEngine::Pdu, UsageEngine::Index, UsageEngine::Archive("zip")] {
        assert!(view::offers_clean_up(&run_of(data_map(engine), "C:\\data")), "{engine}");
    }
    // An archive's map: not offered (Clean up refuses an archive).
    let archive = build_map(
        "C:\\data\\x.zip\\inner",
        UsageEngine::Archive("zip"),
        &[("inner", true, 10., NO_PARENT, 0.)],
    );
    assert!(!view::offers_clean_up(&run_of(archive, "C:\\data\\x.zip\\inner")));
    // A place is no folder on a disk.
    let bin = build_map(
        glint_model::paths::RECYCLE_BIN,
        UsageEngine::Pdu,
        &[("bin", true, 10., NO_PARENT, 0.)],
    );
    assert!(!view::offers_clean_up(&run_of(bin, glint_model::paths::RECYCLE_BIN)));
}

#[gpui_kit::test]
fn the_legend_spotlights_a_kind_on_hover_and_keeps_it_on_click(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    let plan = env.plan();
    let shown = env.shown();
    let images = plan.spotlight(&shown, "Images");
    let mut paths: Vec<_> = images.iter().map(|&n| shown.map.paths[n as usize].clone()).collect();
    paths.sort();
    assert_eq!(paths, ["C:\\data\\photos\\a.png", "C:\\data\\photos\\b.jpg"]);
    assert_eq!(plan.spotlight(&shown, "Folders"), Vec::<u32>::new());
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.hover(("disk-usage-legend", 0usize), cx);
    });
    assert_eq!(
        env.view.read_with(&env.visual, |v, _| v.hover_spot.clone()).as_deref(),
        Some("Images")
    );
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("disk-usage-legend", 1usize), cx);
    });
    assert_eq!(
        env.view.read_with(&env.visual, |v, _| v.pinned_spot.clone()).as_deref(),
        Some("Videos")
    );
    assert_eq!(env.role_of("Videos"), Some(Role::Button));
}

#[gpui_kit::test]
fn an_index_map_is_made_again_after_the_folder_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Index)]));
    env.usage
        .update(&mut env.visual, |u, _| u.set_remap_after(Duration::from_millis(10)));
    env.show_map();
    assert_eq!(env.fake.asked().len(), 1);
    // The folder is read again (a file was pasted, say): a moment later the index map is asked for again.
    let tab = env.tab;
    env.explorer
        .update(&mut env.visual, |e, cx| e.reload(Some(tab), cx).detach());
    env.settle();
    // The wait is on the test clock.
    env.visual.executor().advance_clock(Duration::from_millis(20));
    env.settle_until("the map is made again", |env| env.fake.asked().len() >= 2);
}

#[gpui_kit::test]
fn a_pdu_map_stays_as_measured_when_the_folder_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.usage
        .update(&mut env.visual, |u, _| u.set_remap_after(Duration::from_millis(10)));
    env.show_map();
    let tab = env.tab;
    env.explorer
        .update(&mut env.visual, |e, cx| e.reload(Some(tab), cx).detach());
    env.settle();
    env.visual.executor().advance_clock(Duration::from_secs(5));
    env.settle();
    assert_eq!(env.fake.asked().len(), 1, "a pdu map stays as measured until F5");
}

#[gpui_kit::test]
fn what_was_selected_and_is_gone_leaves_the_map_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    env.click_node("C:\\data\\movie.mp4", 1);
    // The item is deleted: the folder is read again, the selection is gone, the disk says the file is missing.
    env.fake.set_missing(&["C:\\data\\movie.mp4"]);
    let tab = env.tab;
    env.explorer
        .update(&mut env.visual, |e, cx| e.reload(Some(tab), cx).detach());
    env.settle_until("the item is gone from the map", |env| {
        env.run()
            .and_then(|r| r.shown)
            .is_some_and(|s| s.node_of("C:\\data\\movie.mp4").is_none())
    });
    let run = env.run().expect("a run");
    let shown = run.shown.expect("a map");
    assert_eq!(shown.map.count, 5);
    // Folders shrink with it: the folder mapped was 1000, minus the video's 250.
    assert_eq!(shown.map.size[0], 750.);
    assert_eq!(env.fake.asked().len(), 1, "no new measuring: the map was cut");
}

#[gpui_kit::test]
fn in_arabic_the_map_mirrors_and_names_stay_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, true, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    let plan = env.plan();
    assert!(plan.rtl);
    // The biggest item (photos) sits at the top right: its right edge is the map's.
    let (x, y, w, _) = plan.rect(1);
    assert!(
        (x + w - plan.width).abs() < 1.5 && y < 5.,
        "photos at the top right: {x} {y} {w}"
    );
    // A click where the tile is, mirrored, finds it; the unmirrored point finds the other side.
    let shown = env.shown();
    let movie = env.node("C:\\data\\movie.mp4");
    let middle = env.middle_of(movie);
    let node = plan
        .hit(&shown, f32::from(middle.x), f32::from(middle.y))
        .map(|h| h.node);
    assert_eq!(node, Some(movie));
    // The Arabic name is in the accessible name as it is, and the tooltip over it says its own name.
    assert!(env.has("Disk usage of data: photos 600 B, movie.mp4 250 B, تقرير.pdf 150 B, a.png 350 B and b.jpg 250 B"));
    env.click_node("C:\\data\\تقرير.pdf", 1);
    assert_eq!(env.selection(), ["C:\\data\\تقرير.pdf"]);
    env.hover_node("C:\\data\\تقرير.pdf");
    let node = env.node("C:\\data\\تقرير.pdf");
    let lines = words::tooltip_lines(&shown.map, shown.entry(node), node, false, false);
    assert_eq!(lines[0].text, "تقرير.pdf");
    assert!(env.has(&words::tooltip_label(&lines)));
    // The arrows swap sides: Left is the next item in Arabic.
    env.visual.update(|window, cx| {
        let focus = env.view.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    env.press("home");
    env.press("left");
    assert_eq!(
        env.selection(),
        ["C:\\data\\movie.mp4"],
        "Left goes forward in a right-to-left interface"
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_labels_of_an_arabic_name_are_shaped_and_placed_at_the_start_edge(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, true, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    // The first paint shapes the labels; the cache holds the lines drawn.
    env.settle();
    let nodes = {
        let cache = env.view.read_with(&env.visual, |v, _| v.labels.clone());

        cache.borrow().nodes()
    };
    assert!(!nodes.is_empty(), "labels are shaped on the first paint");
    let arabic = u32::try_from(env.node("C:\\data\\تقرير.pdf")).unwrap();
    let photos = u32::try_from(env.node("C:\\data\\photos")).unwrap();
    let plan = env.plan();
    // The Arabic file's tile is wide and tall enough for a name; photos' frame has a header.
    assert!(plan.labels.contains(&arabic) && plan.labels.contains(&photos));
    assert!(nodes.contains(&arabic) && nodes.contains(&photos), "{nodes:?}");
    testing::set_rtl(false);
}

/// The window's drop target's events for files dragged in, as `drops::dispatch` hands them over.
struct Dragging {
    answers: crate::platform::dragdrop::DropAnswers,
    files: Vec<PathBuf>,
}

impl Dragging {
    fn new(files: &[&str]) -> Self {
        Dragging {
            answers: crate::platform::dragdrop::DropAnswers::default(),
            files: files.iter().map(PathBuf::from).collect(),
        }
    }

    fn over(&self, env: &mut Env, at: Point<Pixels>, first: bool) -> Answer {
        use crate::platform::dragdrop::DropEvent;
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            if first {
                drops::dispatch(DropEvent::Leave, &self.answers, window, cx);
            }
            let event = if first {
                DropEvent::Enter {
                    paths: self.files.clone(),
                    x,
                    y,
                }
            } else {
                DropEvent::Over { x, y }
            };
            drops::dispatch(event, &self.answers, window, cx);
            window.render_frame(cx);
        });
        self.answers.get()
    }

    fn drop_at(&self, env: &mut Env, at: Point<Pixels>, effect: DropEffect) {
        use crate::platform::dragdrop::DropEvent;
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        env.visual.update(|window, cx| {
            drops::dispatch(
                DropEvent::Drop {
                    paths: self.files.clone(),
                    x,
                    y,
                    drag: testing::drag_for(effect),
                },
                &self.answers,
                window,
                cx,
            );
        });
        env.visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn files_dropped_on_the_map_go_into_the_folder_mapped(cx: &mut TestAppContext) {
    use crate::explorer::FileOp;
    use crate::platform::dragdrop::{Answer, DropPlace};
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    let origin = env.view.read_with(&env.visual, |v, _| v.body.get().origin);
    let node = env.node("C:\\data\\movie.mp4");
    let on_a_tile = origin + env.middle_of(node);
    let outside = "C:\\other\\ملف.txt";
    let files = Dragging::new(&[outside]);

    // Over the map (a tile or not, the folder mapped takes them): the drag says "Copy to data", and the map is
    // outlined.
    let Answer::Accept(under) = files.over(&mut env, on_a_tile, true) else {
        panic!("the map takes files")
    };
    assert_eq!((under.name.as_str(), under.copy.as_str()), ("data", "Copy to %1"));
    assert_eq!(under.place, DropPlace::Folder { drive: "C:".into() });
    assert!(env.view.read_with(&env.visual, |v, _| v.drop_over));
    assert!(env.has_id("disk-usage-drop"));
    files.drop_at(&mut env, on_a_tile, DropEffect::Copy);
    assert_eq!(
        env.disk.ops(),
        [FileOp::Copy {
            sources: vec![outside.into()],
            dest: "C:\\data".into()
        }]
    );
    assert!(
        !env.view.read_with(&env.visual, |v, _| v.drop_over),
        "nothing outlined after the drop"
    );

    // Shift moves.
    files.over(&mut env, on_a_tile, true);
    files.drop_at(&mut env, on_a_tile, DropEffect::Move);
    assert_eq!(env.disk.ops().len(), 2);
    assert!(matches!(env.disk.ops()[1], FileOp::Move { .. }));

    // Files already in the folder have nothing to do there; outside the map nothing is answered.
    let here = Dragging::new(&["C:\\data\\movie.mp4"]);
    assert_eq!(here.over(&mut env, on_a_tile, true), Answer::Refuse);
    assert!(!env.view.read_with(&env.visual, |v, _| v.drop_over));
    assert_eq!(files.over(&mut env, point(px(-5.), px(-5.)), true), Answer::Refuse);
}

#[gpui_kit::test]
fn the_icons_the_map_draws_are_in_the_embedded_assets(_cx: &mut TestAppContext) {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::Layers,
        IconName::Flame,
        IconName::TrendingUp,
        IconName::BrushCleaning,
        IconName::HardDrive,
        IconName::Sparkles,
        IconName::Square,
        IconName::TriangleAlert,
        IconName::Zap,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

#[gpui_kit::test]
fn the_pdu_maps_kept_to_show_again_are_the_last_four_one_per_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::default());
    let map_of = |folder: &str| {
        Arc::new(Shown::new(
            Location::parse(folder),
            build_map(folder, UsageEngine::Pdu, &[("f", true, 1., NO_PARENT, 0.)]),
        ))
    };
    env.usage.update(&mut env.visual, |usage, _| {
        for n in 0..6 {
            usage.remember(map_of(&format!("C:\\f{n}")));
        }
        usage.remember(map_of("C:\\F3"));
    });
    let kept: Vec<String> = env.usage.read_with(&env.visual, |usage, _| {
        usage.measured().iter().map(|s| s.map.path.clone()).collect()
    });
    // f0 and f1 were pushed out; f3 came again (any case) and moved to the end.
    assert_eq!(kept, ["C:\\f2", "C:\\f4", "C:\\f5", "C:\\F3"]);
}

mod sizes;

/// A theme's own colors are those of the tiles and of the legend, and are put on a map that is there already.
#[gpui_kit::test]
fn a_theme_says_how_the_map_is_colored(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx, false, Fake::with(vec![data_map(UsageEngine::Pdu)]));
    env.show_map();
    let before = env.plan();
    assert_eq!(before.colors.tones.tone, TreemapTone::Kinds);
    for tone in [TreemapTone::Monochrome, TreemapTone::Pastel, TreemapTone::Thermal] {
        testing::restyle(&mut env.visual, |style| {
            (style.light.treemap, style.dark.treemap) = (Some(tone), Some(tone));
        });
        env.settle_until("the map in other colors", |env| env.plan().colors.tones.tone == tone);
        let plan = env.plan();
        assert_eq!(plan.legend, before.legend, "what is in the folder is the same");
        let movie = env.node("C:\\data\\movie.mp4");
        let videos = plan.legend.iter().find(|(group, _)| group.name == "Videos");
        let (videos, _) = videos.expect("there is a video");
        assert_eq!(plan.fills[movie], plan.swatch(videos), "{tone:?}");
        assert_ne!(plan.fills[movie], before.fills[movie], "{tone:?}");
        let swatches: Vec<_> = plan.legend.iter().map(|(group, _)| plan.swatch(group)).collect();
        for (at, swatch) in swatches.iter().enumerate() {
            assert!(
                !swatches[..at].contains(swatch),
                "each kind can be told apart, {tone:?}"
            );
        }
    }
    assert_eq!(env.fake.asked_paths(), ["C:\\data"], "it isn't measured again");
}

#[gpui_kit::test]
fn the_explorer_s_events_reach_the_model_once_a_listing_changes_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(
        cx,
        false,
        Fake::with(vec![data_map(UsageEngine::Pdu), photos_map(UsageEngine::Pdu)]),
    );
    env.show_map();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = seen.clone();
    let explorer = env.explorer.clone();
    env.visual.update(|_, cx| {
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::ListingChanged { .. } = event {
                sink.borrow_mut().push(());
            }
        })
        .detach();
    });
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::from_path("C:\\data\\photos"), NavOptions::default(), cx);
    });
    env.settle_until("photos is mapped", |env| {
        env.run()
            .is_some_and(|r| r.folder == Location::parse("C:\\data\\photos") && r.current().is_some())
    });
    assert!(!seen.borrow().is_empty());
}
