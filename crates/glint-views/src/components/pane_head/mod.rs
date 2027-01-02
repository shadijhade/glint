//! The head of a pane: the folder's picture and name, large; what is in it, in a line; and a chip for every kind of
//! thing in it, which shows only that kind when pressed. Under them a thin band, the folder's make-up by kind: the
//! chips are its legend, and a part of it is pressed as its chip is.
//!
//! The address field says where you are as a path. This says it as a place, and answers "what is here?" before a row
//! is read. Pressing "Images" puts the kind's filter in the search box (pressing it again takes it out).
//!
//! One [`PaneHead`] per pane, for the views that show a folder's items. It draws nothing for This PC and while a
//! search's results are shown, but as one of several panes a line with the name, which the pane is carried by like by
//! any head. It reads the explorer and sets the tab's filter itself, and asks its window for one thing: the folder's own
//! menu, on a right click ([`PaneHeadEvent`]).

use crate::art::{HeadAt, Lettering};
use crate::components::menus::Dropdown;
use crate::components::places::KnownPlace;
use crate::components::row_facts::{self, RowFacts};
use crate::components::shown::{Shown, shown_in};
use crate::explorer::tags::{self, TagsChanged};
use crate::explorer::{self, Explorer, Tab, TabId};
use crate::kit::prelude::*;
use crate::plugins::{self, PluginMarks};
use crate::theme::region;
use crate::{state, t, theme};
use glint_core::marks::MarkedIn;
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::marks::{Label, Marks};
use glint_model::paths::{into_text, parent_path, path_key};
use glint_model::style::{HeadAlign, HeadSize};
use lenses::Lens;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use written::Written;

pub(crate) mod band;
pub(crate) mod cover;
pub(crate) mod draw;
mod head;
pub mod lenses;
pub(crate) mod pill;
mod probes;
mod rest;
#[cfg(test)]
mod tests;
mod tiled;
pub(crate) mod title;
mod written;

pub use band::shares;
pub(crate) use cover::SheetTop;
pub use cover::Told;
pub use cover::{has_strip, rows_region};
pub use head::{Head, LabelChip, holds, label_chips, line_of};
pub use probes::Probes;

/// How many kinds get a chip of their own: the commonest ones. One more counts the others and lists them (`rest.rs`).
pub(crate) const CHIPS: usize = 6;
/// A pane that is lower than one in a window of this height has the head on one line (the name, then the facts beside it),
/// so a small window keeps its room for the files.
const SHORT_WINDOW: Pixels = px(620.);
/// A pane narrower than this has the head on one line too, with the name in all of its width.
const NARROW: Rems = rems(20.);
/// A folder of more items than this, not in the index's memory, shows no label chips: every row's marks would have
/// to be read to count them.
const MARKS_BY_ROWS: usize = 5_000;

/// Whether pane `pane` has a head over its files: a folder's items are shown, not This PC, a search's results, the
/// map or Time Machine.
#[must_use]
pub fn is_headed(pane: usize, cx: &App) -> bool {
    let shows_items = matches!(shown_in(pane, cx), Some(Shown::List | Shown::Grid | Shown::Columns));
    let tab = explorer::explorer(cx).read(cx).pane_tab(pane);
    shows_items && tab.is_some_and(|tab| tab.find.is_none() && !tab.is_this_pc())
}

/// What of the theme goes out over the top of pane `pane`'s head: to be put after that in the same window.
pub fn out_of_head(pane: usize, cx: &App) -> Option<AnyElement> {
    if !is_headed(pane, cx) || state::settings(cx).head().size == HeadSize::Hidden {
        return None;
    }
    // In the colors that it has on the head.
    let region = cover::region(theme::head_cover(cx), crate::art::has_banner(cx));
    let out = region.within(|| crate::art::out_of_head(theme::stickers(cx), HeadAt::Window, cx))?;
    Some(region::on(region, || out).into_any_element())
}

/// What the head asks of its window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneHeadEvent {
    /// A right click on it: the folder's own menu, at `at` in the window. Another menu with `shift`, as beside the files.
    FolderMenu { at: Point<Pixels>, shift: bool },
}

impl EventEmitter<PaneHeadEvent> for PaneHead {}

/// Weak pointer to a listing's entries (keeps `let_go` able to free big listings off the UI thread).
type WeakEntries = std::sync::Weak<[glint_model::entries::FileEntry]>;

/// What a pane head is to work out again.
#[derive(Clone, Copy)]
struct Stale {
    /// The explorer changed since the head was worked out.
    head: bool,
    /// The labels' chips are to be worked out again.
    labels: bool,
}

/// The head of one pane.
pub struct PaneHead {
    explorer: Entity<Explorer>,
    pane: usize,
    head: Option<Head>,
    /// Counts the places shown, so each arrival is its own animation.
    arrivals: usize,
    /// The place the head last said (it survives a search hiding the head): only a different one is an arrival.
    last_place: Option<(TabId, Location)>,
    /// What is to be worked out again.
    stale: Stale,
    /// What had a chip in the frame last drawn: the band lights the kinds of the chip for the rest from it.
    fit: draw::Fit,
    /// How wide the head was when last drawn, in pixels (below 0 until it has been).
    across: Rc<Cell<f32>>,
    /// Where its words were when it was last drawn.
    written: Rc<Written>,
    /// What whoever lays its pane out says of the frame that is being drawn ([`Self::told`]).
    told: Rc<Told>,
    /// The place the folder is in, for the head to have its color.
    place: KnownPlace,
    /// The chip or the part of the band that the pointer is on.
    pointed: Option<band::Pointed>,
    /// The menu of the kinds with no chip of their own.
    rest: rest::Rest,
    /// That of the labels and the tags with none.
    more_labels: rest::Rest,
    /// The menu of drives and places, under the folder's picture.
    places: Dropdown,
    probes: Probes,
    /// Whether each folder has a history, and when that was learned.
    history: HashMap<Location, (bool, Instant)>,
    history_asked: HashSet<Location>,
    /// The buttons that came to be known after the place was drawn: they fade in (the others are just there).
    fresh: Vec<Lens>,
    /// Whether Time Machine's model is followed already.
    followed: bool,
    /// The rows' marks, for a folder the index doesn't know (read in one go, up to [`MARKS_BY_ROWS` items).
    facts: Entity<RowFacts>,
    /// What plugins say of the folder.
    marks: Entity<PluginMarks>,
    /// The place whose marks and beside-count were asked for.
    asked: Option<(TabId, Location)>,
    /// What the index said of the head's folder: Some(None) is "it doesn't know", no answer is None.
    index: Option<(Location, Option<Vec<MarkedIn>>)>,
    /// How many marks are beside the files, by folder.
    beside: HashMap<Location, u64>,
    /// "Move them into the files" is running.
    moving: bool,
    /// The settings' labels the chips were counted with.
    labels_seen: Vec<Label>,
    /// The listing the chips were counted for.
    counted: Option<WeakEntries>,
    subscriptions: Vec<Subscription>,
}

impl PaneHead {
    pub fn new(pane: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let (facts, marks) = (row_facts::shared(cx), plugins::marks(cx));
        let hub = tags::hub(cx);
        let subscriptions = vec![
            cx.observe(&explorer, |this: &mut Self, explorer, cx| {
                this.stale.head = true;
                // The second pane's head, once two-pane view was left, works nothing out and asks nothing at every
                // key press: it catches up when its pane is back (turning the view on tells it).
                if !explorer.read(cx).is_on_screen(this.pane) {
                    return;
                }
                this.refresh(cx);
                this.ask(cx);
                cx.notify();
            }),
            // Marks read for the rows (the list asks too) change the counts, when they are what the chips count. The
            // folder's own give its picture its color.
            cx.observe(&facts, |this: &mut Self, _, cx| {
                if matches!(this.index, Some((_, None))) {
                    this.stale.labels = true;
                    this.ask_rows(cx);
                }
                cx.notify();
            }),
            cx.observe(&marks, |this: &mut Self, _, cx| {
                this.stale.head = true;
                cx.notify();
            }),
            cx.subscribe(&hub, |this: &mut Self, _, event: &TagsChanged, cx| {
                this.tags_changed(&event.paths, cx);
            }),
        ];
        let probes = Probes::core();
        // A test never reaches the index (or the real disk's streams) unless it says so.
        #[cfg(any(test, feature = "test-support"))]
        let probes = {
            let quiet = Probes::quiet();
            Probes {
                marks_in: quiet.marks_in,
                beside: quiet.beside,
                move_in: quiet.move_in,
                ..probes
            }
        };
        PaneHead {
            explorer,
            pane,
            head: None,
            arrivals: 0,
            last_place: None,
            stale: Stale {
                head: true,
                labels: true,
            },
            fit: draw::Fit::default(),
            across: Rc::new(Cell::new(-1.)),
            written: Rc::default(),
            told: Rc::default(),
            place: KnownPlace::default(),
            pointed: None,
            rest: rest::Rest::default(),
            more_labels: rest::Rest::default(),
            places: Dropdown::default(),
            probes,
            facts,
            marks,
            asked: None,
            index: None,
            beside: HashMap::new(),
            moving: false,
            labels_seen: Vec::new(),
            counted: None,
            history: HashMap::new(),
            history_asked: HashSet::new(),
            fresh: Vec::new(),
            followed: false,
            subscriptions,
        }
    }

    /// Where to say how wide the head is, and how round its pane, before it is drawn. The head is lower in a narrow pane,
    /// and what it reads back of itself is the width of the frame before: a pane made narrow at once would have a
    /// tall head for a frame, and the files under it would move a frame later.
    #[must_use]
    pub fn told(&self) -> Rc<Told> {
        self.told.clone()
    }

    /// What the head says now (tests).
    #[cfg(test)]
    pub fn head(&mut self, cx: &App) -> Option<&Head> {
        self.refresh(cx);
        self.head.as_ref()
    }

    fn refresh(&mut self, cx: &App) {
        let _span = crate::perf::span("head refresh");
        if self.stale.head {
            let mut head = Head::of(self.explorer.read(cx), self.pane);
            // An arrival is a different place, not a refresh, a sort or a selection of this one.
            if let Some(head) = head.as_mut() {
                let signs = self.marks.read(cx).signs(&head.location);
                head.signs = signs.on_the_folder().into_iter().cloned().collect();
                let place = (head.tab, head.location.clone());
                if self.last_place.as_ref() != Some(&place) {
                    // Nor another tab on the same folder: its head is this one, and what the index said of the
                    // folder holds for it.
                    if self.last_place.as_ref().is_none_or(|(_, folder)| *folder != place.1) {
                        self.arrivals += 1;
                        self.index = None;
                    }
                    self.fresh.clear();
                    // What the pointer was on, and the menu, were the last place's.
                    self.pointed = None;
                    self.rest.close();
                    self.more_labels.close();
                    self.places.close();
                    self.last_place = Some(place);
                    self.asked = None;
                }
                // The chips are kept while the same place is redrawn, and counted again for a new listing.
                match self
                    .head
                    .as_ref()
                    .filter(|old| old.tab == head.tab && old.location == head.location)
                {
                    Some(old) => head.labels = old.labels.clone(),
                    None => self.stale.labels = true,
                }
                let entries = self.explorer.read(cx).tab(head.tab).and_then(Tab::shared_entries);
                let same = match (&entries, &self.counted) {
                    (Some(now), Some(then)) => {
                        then.strong_count() > 0 && std::ptr::addr_eq(std::sync::Weak::as_ptr(then), Arc::as_ptr(now))
                    }
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    self.counted = entries.as_ref().map(Arc::downgrade);
                    self.stale.labels = true;
                }
            }
            self.head = head;
            self.stale.head = false;
        }
        // Compared where they are: the head is worked out at every key press, the labels change once in a while.
        let labels = state::try_settings(cx).map_or(&[][..], |s| &s.labels[..]);
        if labels != &self.labels_seen[..] {
            self.labels_seen = labels.to_vec();
            self.stale.labels = true;
        }
        if self.stale.labels && self.head.is_some() {
            let chips = self.count_labels(cx);
            if let Some(head) = self.head.as_mut() {
                head.labels = chips;
            }
            self.stale.labels = false;
        }
    }

    /// The label chips of the head's folder now, from the first source that knows: the index's memory, else the
    /// rows' own marks of a folder of up to [`MARKS_BY_ROWS`] items once all are read. Empty while unknown.
    fn count_labels(&self, cx: &App) -> Vec<LabelChip> {
        let Some(head) = self.head.as_ref().filter(|head| head.real) else {
            return Vec::new();
        };
        match &self.index {
            Some((folder, Some(items))) if *folder == head.location => {
                let marks: Vec<Marks> = items
                    .iter()
                    .map(|item| Marks {
                        label: item.label.clone(),
                        tags: item.tags.clone(),
                        comment: None,
                    })
                    .collect();
                label_chips(&self.labels_seen, &marks)
            }
            Some((folder, None)) if *folder == head.location => {
                let Some(tab) = self.explorer.read(cx).tab(head.tab) else {
                    return Vec::new();
                };
                let Some(entries) = tab
                    .shared_entries()
                    .filter(|e| e.len() <= MARKS_BY_ROWS && !tab.loading)
                else {
                    return Vec::new();
                };
                let (key, facts) = (tab.view_key(), self.facts.read(cx));
                if !facts.has_all(&key) {
                    return Vec::new();
                }
                label_chips(
                    &self.labels_seen,
                    entries.iter().filter_map(|e| facts.marks_of(&key, &e.path)),
                )
            }
            _ => Vec::new(),
        }
    }

    /// Reads every row's marks when the index doesn't know the folder and it is small enough (the rows' facts keep
    /// what is read, and say so when it has landed).
    fn ask_rows(&mut self, cx: &mut Context<Self>) {
        let Some(head) = self.head.as_ref().filter(|head| head.real) else {
            return;
        };
        if !matches!(&self.index, Some((folder, None)) if *folder == head.location) {
            return;
        }
        let Some(tab) = self.explorer.read(cx).tab(head.tab).filter(|tab| !tab.loading) else {
            return;
        };
        let (key, Some(entries)) = (
            tab.view_key(),
            tab.shared_entries().filter(|e| e.len() <= MARKS_BY_ROWS),
        ) else {
            return;
        };
        self.facts.update(cx, |facts, cx| facts.ask_all(&key, &entries, cx));
    }

    /// Asks the index which items of `folder` are marked.
    fn ask_marks(&mut self, folder: Location, cx: &mut Context<Self>) {
        let probe = self.probes.marks_in.clone();
        cx.spawn(async move |this, cx| {
            let found = probe(folder.clone()).await.ok().flatten();
            this.update(cx, |this, cx| {
                if this.head.as_ref().is_some_and(|head| head.location == folder) {
                    this.index = Some((folder, found));
                    this.stale.labels = true;
                    this.ask_rows(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks how many marks of `folder` are beside the files.
    fn ask_beside(&mut self, folder: Location, cx: &mut Context<Self>) {
        let probe = self.probes.beside.clone();
        cx.spawn(async move |this, cx| {
            let n = probe(folder.clone()).await.unwrap_or(0);
            this.update(cx, |this, cx| {
                this.beside.insert(folder, n);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Marks changed on some items: when they are in the head's folder, its counts are asked again.
    fn tags_changed(&mut self, paths: &[String], cx: &mut Context<Self>) {
        let Some(head) = self.head.as_ref().filter(|head| head.real) else {
            return;
        };
        // Marks name their items by text.
        let key = path_key(&head.location.text());
        let inside = paths.iter().any(|path| path_key(&parent_path(path)) == key);
        if inside {
            let folder = head.location.clone();
            self.ask_marks(folder.clone(), cx);
            self.ask_beside(folder, cx);
        }
    }

    /// "Move them into the files": the marks beside the files go into them. They are what they were, only kept in
    /// another place, so there is no Undo step (a marks step could only put marks, and would write them into the
    /// files again).
    fn move_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(head) = self.head.as_ref().filter(|head| head.real && !self.moving) else {
            return;
        };
        let (tab, folder) = (head.tab, head.location.clone());
        let paths: Vec<String> = self
            .explorer
            .read(cx)
            .tab(tab)
            .and_then(Tab::shared_entries)
            // Marks are kept by the path as text.
            .map(|entries| entries.iter().map(|entry| into_text(entry.path.clone())).collect())
            .unwrap_or_default();
        self.moving = true;
        cx.notify();
        let probe = self.probes.move_in.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = probe(folder.clone()).await;
            this.update_in(cx, |this, window, cx| {
                this.moving = false;
                match result {
                    Ok(n) => {
                        this.beside.insert(folder, 0);
                        let n = usize::try_from(n).unwrap_or(usize::MAX);
                        window.push_notification(
                            Notification::success(t!("Moved the marks of {n} into the files", n = plural(n, "item"))),
                            cx,
                        );
                        let hub = tags::hub(cx);
                        hub.update(cx, |_, cx| cx.emit(TagsChanged { paths }));
                    }
                    Err(reason) => window.push_notification(Notification::error(reason.to_string()), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks what the smart button needs once the folder's listing is in: whether the folder has a history. It runs
    /// on a background thread; the answer is kept and the head redrawn, with the button fading in if it is new.
    fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(head) = self.head.as_ref() else {
            return;
        };
        if !(head.is_folder || head.is_gallery) {
            return;
        }
        // The marks: once for a place, and again when marks in it change (`tags_changed`).
        if head.real && self.asked.as_ref() != Some(&(head.tab, head.location.clone())) {
            self.asked = Some((head.tab, head.location.clone()));
            let folder = head.location.clone();
            self.ask_marks(folder.clone(), cx);
            self.ask_beside(folder, cx);
        }
        self.ask_rows(cx);
        let Some(head) = self.head.as_ref() else {
            return;
        };
        let (tab, folder, is_folder) = (head.tab, head.location.clone(), head.is_folder);
        let listed = self
            .explorer
            .read(cx)
            .tab(tab)
            .is_some_and(|tab| !tab.loading && tab.shared_entries().is_some());
        if !listed {
            return;
        }
        // History: once per folder, kept a minute.
        let known = self
            .history
            .get(&folder)
            .is_some_and(|(_, at)| at.elapsed() < lenses::HISTORY_KEPT);
        if is_folder && !known && self.history_asked.insert(folder.clone()) {
            let history = self.probes.history.clone();
            let key = folder;
            cx.spawn(async move |this, cx| {
                let folder = key.clone();
                let has = cx.background_spawn(async move { history(folder) }).await;
                this.update(cx, |this, cx| {
                    this.history_asked.remove(&key);
                    let before = this.history.get(&key).is_some_and(|(has, _)| *has);
                    if has && !before {
                        this.fresh.push(Lens::History);
                    }
                    this.history.insert(key, (has, Instant::now()));
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// Time Machine's model changes what is lit: follow it once it exists.
    fn follow_panels(&mut self, cx: &mut Context<Self>) {
        if !self.followed
            && let Some(model) = crate::components::time_machine::try_shared(cx)
        {
            self.subscriptions.push(cx.observe(&model, |_, _, cx| cx.notify()));
            self.followed = true;
        }
    }

    /// The smart buttons to draw now, each with whether its panel is open (it is then lit, and stays).
    fn lenses_now(&self, head: &Head, cx: &App) -> Vec<(Lens, bool)> {
        let on_disk = head.is_folder || head.is_gallery;
        let open = |lens: Lens| match lens {
            Lens::History => crate::components::time_machine::shows(cx, head.tab),
        };
        Lens::ALL
            .into_iter()
            .filter_map(|lens| {
                let open = open(lens);
                let offered = on_disk
                    && match lens {
                        Lens::History => {
                            head.is_folder && self.history.get(&head.location).is_some_and(|(has, _)| *has)
                        }
                    };
                (offered || open).then_some((lens, open))
            })
            .collect()
    }

    /// One smart button: a pill with the lens's icon and word (the icon alone unless `whole`: a narrow pane),
    /// lit while its panel is open, fading in when it has just become known.
    fn lens_pill(&self, lens: Lens, open: bool, whole: bool, head: &Head, cx: &mut Context<Self>) -> AnyElement {
        let tab = head.tab;
        let (icon, label, tip) = (
            match lens {
                Lens::History => IconName::RotateCcwClock,
            },
            lens.label(),
            lens.tip(),
        );
        let button = pill::pill((lens.id(), self.pane), open, cx).icon(Icon::new(icon));
        let button = if whole { button.label(label) } else { button };
        let button = button
            .accessibility_label(tip.clone())
            .tooltip(tip)
            .on_click(cx.listener(move |_, _, _, cx| {
                match lens {
                    Lens::History => crate::components::time_machine::toggle(cx, tab),
                }
                cx.notify();
            }));
        let slot = div().flex_none().child(button);
        if cx.reduce_motion() || !self.fresh.contains(&lens) {
            return slot.into_any_element();
        }
        arrives((lens.id(), self.pane * 4 + lens.index()), slot, Arrival::fade())
    }

    /// `head` with the folder's own menu on a right click, as the empty part beside the files has it: where there are more
    /// files than the pane has room for, nothing of that is in sight (issue #221).
    fn with_menu<E: InteractiveElement>(head: E, cx: &mut Context<Self>) -> E {
        head.on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                window.prevent_default();
                let pane = this.pane;
                this.explorer.update(cx, |explorer, cx| {
                    explorer.focus_pane(pane, cx);
                    explorer.select_only(None, cx);
                });
                cx.emit(PaneHeadEvent::FolderMenu {
                    at: event.position,
                    shift: event.modifiers.shift,
                });
            }),
        )
    }

    /// A kind's chip: shows only that kind, or everything again when it already does.
    fn toggle(&mut self, tab: TabId, query: &str, cx: &mut Context<Self>) {
        if query.is_empty() {
            return;
        }
        let shown = self.head.as_ref().is_some_and(|head| head.filter.trim() == query);
        let next = if shown { "" } else { query };
        self.explorer
            .update(cx, |explorer, cx| explorer.set_filter(next, Some(tab), cx));
    }
}

/// A layer over the box it is in that notes how wide the box is, for the next frame of the view `id`. (That is asked for
/// when it changed: a redraw asked for while drawing is dropped.)
fn measured(across: &Rc<Cell<f32>>, id: EntityId) -> impl IntoElement + use<> {
    let across = across.clone();
    canvas(
        move |bounds, window, _| {
            let width = f32::from(bounds.size.width);
            if (across.get() - width).abs() > 0.5 {
                across.set(width);
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

impl Render for PaneHead {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let first = self.stale.head;
        self.refresh(cx);
        if first {
            self.ask(cx);
        }
        self.follow_panels(cx);
        let style = state::settings(cx).head();
        // One of several panes has a line where it shows no folder's items, and where a head isn't wanted.
        let headed = is_headed(self.pane, cx) && style.size != HeadSize::Hidden;
        let line = if headed { None } else { self.line(cx) };
        let shown = headed || style.size != HeadSize::Hidden;
        let Some(head) = self.head.clone().filter(|_| line.is_none() && shown) else {
            return line.unwrap_or_else(|| div().into_any_element());
        };
        let region = cover::region(theme::head_cover(cx), crate::art::has_banner(cx));
        region::on(region, || self.headed(&head, window, cx)).into_any_element()
    }
}

impl PaneHead {
    /// The head of a pane that shows a folder's items, as the person chose to have it.
    fn headed(&mut self, head: &Head, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (style, cover) = (state::settings(cx).style.head, theme::head_cover(cx));
        let t = theme::tokens(cx).clone();
        let across = self.told.width().unwrap_or_else(|| self.across.get());
        let rems = across / f32::from(window.rem_size());
        let narrow = across >= 0. && rems < NARROW.0;
        let short = narrow || style.size == HeadSize::Small || self.is_low(window, cx);
        let across_name = across - draw::signs_width(&head.signs, window);
        let looks = draw::Looks::of(style.size, short).with_room_for(&head.title, across_name, window, cx);
        let middle = style.align == HeadAlign::Center;
        let name_row = if middle && !short {
            self.in_the_middle(head, looks, rems, &t, cx)
        } else {
            self.in_a_row(head, looks, narrow, middle, &t, cx)
        };
        let band = self.band(head, self.fit, cx);
        let (name_row, band) = self.arrive(name_row, band, cx);
        let beside = self.beside_note(head, &t, cx);
        let words = if looks.one_line {
            Some(Lettering::EVERYWHERE)
        } else if beside.is_some() {
            // That is longer than most names.
            Some(Lettering::over(style.align, 1.))
        } else {
            self.written.lettering()
        };
        let front = col()
            .id(("pane-head", self.pane))
            .group(self.group())
            .role(Role::Group)
            .aria_label(t!("About this folder"))
            .test_support()
            .relative()
            .w_full()
            .text_color(t.foreground);
        let front = Self::with_menu(front, cx);
        let front = self
            .on_cover(front, head, (cover, words), cx)
            // In line with the columns under it, whose rows are inset as much.
            .px(space(3.))
            .pt(space(looks.over))
            .pb(space(looks.under))
            .gap(space(looks.gap))
            .children(self.stuck(short, self.written.lines(), cx))
            .child(name_row)
            .children(beside.map(|note| if middle { note.justify_center() } else { note }))
            .children(style.band.then_some(band))
            .child(measured(&self.across, cx.entity_id()))
            .children(cover::gives_way(cx).then(|| self.written.over_head(style.align, looks.name(), cx.entity_id())))
            .children(self.rest.layer())
            .children(self.more_labels.layer())
            .children(self.places.layer());
        cover::placed(front, cover)
    }
}
