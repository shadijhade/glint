//! The disk usage map: a squarified treemap of what fills a tab's folder, like WizTree or WinDirStat.
//!
//! [`model::Usage`] holds which tabs show their map; [`DiskUsage`] is the view, one per pane. [`plan::Plan`] (made off
//! the UI thread) and [`plan::paint`] lay out and paint it, [`colors`] has the palettes, and [`status`] says what the
//! status bar's right side shows. [`toggle`], [`set`] and [`shows`] need only the app. A pane shows its map instead
//! of the list when [`visible`] says so, and `focus_files` must hand it the keyboard through
//! [`DiskUsage::focus_handle`]. It has the `FileList` key context, so the file keys act on the tab's selection.
//! It asks the window for menus, Clean up and instant search through [`DiskUsageEvent`]. Files dropped on it go into
//! the folder mapped (`Explorer::drop_files`), never into an archive or a closed folder.

pub mod colors;
pub mod model;
pub mod plan;
mod view;
mod words;

#[cfg(test)]
mod tests;

use crate::explorer::{Explorer, NavOptions, Tab, TabId, droppable, explorer, is_bin};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use crate::{actions, drops, i18n, shortcuts, t};
use colors::{ColorMode, MapColors};
use glint_model::entries::FileEntry;
use glint_model::format::format_duration;
use glint_model::location::Location;
use glint_model::usage::{SizedBy, UsageEngine};
use model::{Shown, Usage};
use plan::{LabelCache, Plan, Want};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

pub use model::{init, shared, try_shared};

/// Whether the tab shows its disk-usage map.
pub fn shows(cx: &App, tab: TabId) -> bool {
    try_shared(cx).is_some_and(|usage| usage.read(cx).shows(tab))
}

/// Whether the tab's pane should draw its map: the tab shows it and its folder is a real folder (not This PC, the
/// Recycle Bin, Recent, a server's list of shares, or a search's results).
pub fn visible(cx: &App, tab: TabId) -> bool {
    shows(cx, tab) && explorer(cx).read(cx).tab(tab).is_some_and(Tab::shows_a_folder)
}

/// Shows the tab's folder as a map (`on`), or as a list again.
pub fn set(cx: &mut App, tab: TabId, on: bool) {
    let usage = shared(cx);
    usage.update(cx, |usage, cx| usage.set(tab, on, cx));
}

/// Map or list for the tab.
pub fn toggle(cx: &mut App, tab: TabId) {
    let usage = shared(cx);
    usage.update(cx, |usage, cx| usage.toggle(tab, cx));
}

/// What the status bar's right side says while a tab shows its map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusLine {
    /// The work is under way: a spinner rather than the bolt.
    pub busy: bool,
    /// "pdu · measuring…", "index · mapped 12 GB in 3.2 ms · shown in 41 ms" ("12 GB on disk" where the map goes by that), or
    /// "index · 12 GB" where Settings leave out the times.
    pub text: SharedString,
    /// The same in a word or two, for where there is little room: "mapped in 3.2 ms".
    pub brief: Option<SharedString>,
    /// Who mapped it and how long it took, for the hover.
    pub tooltip: Option<SharedString>,
}

impl StatusLine {
    /// The line as the status bar draws its work: a spinner or a bolt in the primary color, then the text, or the `brief`
    /// one where it has it.
    pub fn element(&self, brief: bool, cx: &App) -> AnyElement {
        let t = crate::theme::tokens(cx);
        let lead = if self.busy {
            Spinner::new().color(t.primary).into_any_element()
        } else {
            icon(IconName::Zap)
                .size_3()
                .text_color(t.primary)
                .flex_none()
                .into_any_element()
        };
        let line = row_start()
            .id("disk-usage-status")
            .role(Role::Status)
            .aria_label(self.text.clone())
            .test_support()
            .items_center()
            .gap(space(1.))
            .child(lead)
            .child(
                div().child(
                    self.brief
                        .clone()
                        .filter(|_| brief)
                        .unwrap_or_else(|| self.text.clone()),
                ),
            );
        match self.tooltip.clone() {
            Some(tip) => line
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .into_any_element(),
            None => line.into_any_element(),
        }
    }
}

/// The status bar's line for the tab's map, or nothing when the tab doesn't show one or has nothing to say yet.
pub fn status(cx: &App, tab: TabId) -> Option<StatusLine> {
    let usage = try_shared(cx)?;
    let usage = usage.read(cx);
    let run = usage.run(tab)?;
    let current = run.current();
    if run.running && (run.preview || current.is_none()) {
        let text = if run.engine.reads_the_disk() {
            t!("{engine} · measuring…", engine = run.engine)
        } else {
            t!("{engine} · mapping…", engine = run.engine)
        };
        return Some(StatusLine {
            busy: true,
            text,
            brief: None,
            tooltip: None,
        });
    }
    let shown = current?;
    let map = &shown.map;
    let size = words::size_on(map, map.size.first().copied().unwrap_or(0.));
    if crate::state::settings(cx).status.hide_times {
        return Some(StatusLine {
            busy: false,
            text: i18n::join(&[map.engine.to_string(), size], i18n::Separator::Dot).into(),
            brief: None,
            tooltip: None,
        });
    }
    let took = format_duration(map.elapsed);
    let shown_in = run.shown_in.map(|shown| format_duration(shown.as_secs_f64() * 1000.0));
    let text = if let Some(shown) = &shown_in {
        t!(
            "{engine} · mapped {size} in {duration} · shown in {shown}",
            engine = map.engine,
            size = size,
            duration = took,
            shown = shown
        )
    } else {
        t!(
            "{engine} · mapped {size} in {duration}",
            engine = map.engine,
            size = size,
            duration = took
        )
    };
    let who = match map.engine {
        UsageEngine::Index => t!("The instant search index"),
        UsageEngine::Pdu | UsageEngine::Glint => map.engine.to_string().into(),
        UsageEngine::Archive(_) => t!("The archive's own list of entries"),
    };
    // Said once the map is on screen.
    let tooltip = shown_in.map(|shown| {
        t!(
            "{who} mapped this folder in {duration}; it was on screen {shown} after the click.",
            who = who,
            duration = took,
            shown = shown
        )
    });
    Some(StatusLine {
        busy: false,
        text,
        brief: Some(t!("mapped in {duration}", duration = took)),
        tooltip,
    })
}

/// What the map asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiskUsageEvent {
    /// A right-click (or the menu key) on an item: show the item menu for `entries` (what is selected; the item
    /// pressed alone when it wasn't part of the selection) at `position` in the window. `shift` says that Shift was held.
    ItemMenu {
        entries: Vec<FileEntry>,
        position: Point<Pixels>,
        shift: bool,
    },
    /// A right-click on the folder mapped itself, where none of its items is: the folder's own menu.
    FolderMenu {
        folder: Location,
        position: Point<Pixels>,
        shift: bool,
    },
    /// "Free up space": Clean up for the folder mapped.
    FreeUpSpace { folder: String },
    /// "Update instant search" or "Turn on instant search" (Windows asks for administrator approval).
    EnableInstantSearch,
}

impl EventEmitter<DiskUsageEvent> for DiskUsage {}

/// A map and a plan made from it: what is on screen. A newer map keeps this one drawn until its own plan is
/// ready, so the map never blanks.
struct Drawn {
    plan: Arc<Plan>,
    shown: Arc<Shown>,
}

/// What is under the pointer.
#[derive(Clone, Copy, Debug)]
struct Hover {
    node: usize,
    rest: bool,
}

/// The disk usage map of a pane's tab. See the module docs for how the window uses it.
pub struct DiskUsage {
    pane: usize,
    explorer: Entity<Explorer>,
    usage: Entity<Usage>,
    focus: FocusHandle,
    mode: ColorMode,
    /// The legend entry clicked (stays lit) and the one the pointer is on.
    pinned_spot: Option<SharedString>,
    hover_spot: Option<SharedString>,
    /// The mode and folder the spots belong to: they reset when either changes.
    spot_for: Option<(ColorMode, Location)>,
    drawn: Option<Drawn>,
    /// What a background job is making a plan for.
    building: Option<Want>,
    /// When the map on screen arrived (Unix ms): ages count from it.
    arrived: Option<(u64, f64)>,
    /// Where the map is on screen, measured by a canvas while painting.
    body: Rc<Cell<Bounds<Pixels>>>,
    /// The pointer over the map, in window pixels.
    pointer: Option<Point<Pixels>>,
    /// Files dragged in could be dropped on the map (into the folder mapped): it is outlined.
    drop_over: bool,
    labels: Rc<RefCell<LabelCache>>,
    /// Redraws once a second-ish while pdu measures, so the seconds tick.
    ticker: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl DiskUsage {
    /// The map for `pane`'s tab. It follows the pane's tab and the shared model; it draws nothing until the
    /// tab shows its map ([`set`]).
    pub fn new(pane: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer(cx);
        let usage = shared(cx);
        let focus = cx.focus_handle().tab_stop(true);
        let mut subscriptions = vec![
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            cx.observe(&usage, |_, _, cx| cx.notify()),
        ];
        // Two keys of the files do something else on a map: Backspace goes back out, as Alt+Up does, and F5 maps again.
        // They are taken before the key bindings see them, and only while the map has the keyboard.
        let this = cx.weak_entity();
        let intercept = cx.intercept_keystrokes(move |event, window, cx| {
            let wanted = this
                .upgrade()
                .is_some_and(|view| view.read(cx).focus.is_focused(window) && view.read(cx).showing(cx));
            let Some(action) = shortcuts::in_files(&event.keystroke).filter(|_| wanted) else {
                return;
            };
            let go_up = action.as_any().is::<actions::BackOrUp>();
            if go_up || action.as_any().is::<actions::Refresh>() {
                cx.stop_propagation();
                this.update(cx, |this, cx| if go_up { this.go_up(cx) } else { this.refresh(cx) })
                    .ok();
            }
        });
        subscriptions.push(intercept);
        Self {
            pane,
            explorer,
            usage,
            focus,
            mode: ColorMode::Type,
            pinned_spot: None,
            hover_spot: None,
            spot_for: None,
            drawn: None,
            building: None,
            arrived: None,
            body: Rc::new(Cell::new(Bounds::default())),
            pointer: None,
            drop_over: false,
            labels: Rc::new(RefCell::new(LabelCache::default())),
            ticker: None,
            _subscriptions: subscriptions,
        }
    }

    /// The handle the window gives the keyboard to.
    #[must_use]
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The color mode in use (T goes round them).
    #[cfg(test)]
    #[must_use]
    pub fn color_mode(&self) -> ColorMode {
        self.mode
    }

    /// The tab this pane shows now.
    fn tab(&self, cx: &App) -> TabId {
        self.explorer.read(cx).pane_tab_id(self.pane)
    }

    /// Whether the pane's tab shows its map.
    fn showing(&self, cx: &App) -> bool {
        visible(cx, self.tab(cx))
    }

    /// The map on screen, when it is the one wanted now (not an earlier one shown meanwhile).
    fn live(&self, cx: &App) -> Option<&Drawn> {
        let drawn = self.drawn.as_ref()?;
        let usage = self.usage.read(cx);
        let run = usage.run(self.tab(cx))?;
        run.is_of(&drawn.shown).then_some(drawn)
    }

    /// What is under `position` (window pixels), if the map on screen is live.
    fn hit_at(&self, position: Point<Pixels>, cx: &App) -> Option<Hover> {
        let drawn = self.live(cx)?;
        let local = position - self.body.get().origin;
        let hit = drawn.plan.hit(&drawn.shown, f32::from(local.x), f32::from(local.y))?;
        Some(Hover {
            node: hit.node,
            rest: hit.rest,
        })
    }

    /// The pane has the keyboard and the explorer's active pane follows: a click on this map makes this pane
    /// the active one.
    fn take_pane(&self, cx: &mut Context<Self>) {
        let pane = self.pane;
        if self.explorer.read(cx).active_pane() != pane {
            self.explorer.update(cx, |e, cx| e.focus_pane(pane, cx));
        }
    }

    /// Backspace: up one folder, as Alt+Up does.
    pub fn go_up(&mut self, cx: &mut Context<Self>) {
        self.take_pane(cx);
        self.explorer.update(cx, |e, cx| e.go_up(cx).detach());
    }

    /// F5: reads the folder again and maps it again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab(cx);
        self.usage.update(cx, |_, cx| Usage::refresh(tab, cx));
    }

    /// T: the next way to color the tiles.
    pub fn next_mode(&mut self, cx: &mut Context<Self>) {
        self.set_mode(self.mode.next(), cx);
    }

    /// Colors the tiles by `mode`.
    pub fn set_mode(&mut self, mode: ColorMode, cx: &mut Context<Self>) {
        self.mode = mode;
        cx.notify();
    }

    /// The selected items that `shown` has, also those deeper than the folder's own, which the tab doesn't list.
    fn selected_in(&self, shown: &Shown, cx: &App) -> Vec<FileEntry> {
        let Some(tab) = self.explorer.read(cx).tab(self.tab(cx)) else {
            return Vec::new();
        };
        let nodes = tab.selection.iter().filter_map(|path| shown.node_of(path));
        nodes.filter_map(|node| shown.entry(node).cloned()).collect()
    }

    /// Asks for the menu of `entries`, items of `shown`, at `position`. A map by what is taken up on the disk doesn't have
    /// their own sizes, which the menu tells and goes by: they are read first.
    fn ask_for_menu(
        &self,
        shown: &Shown,
        entries: Vec<FileEntry>,
        position: Point<Pixels>,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        let menu = move |entries| DiskUsageEvent::ItemMenu {
            entries,
            position,
            shift,
        };
        if shown.map.sized_by == SizedBy::Length {
            cx.emit(menu(entries));
            return;
        }
        let paths = entries.into_iter().map(|entry| entry.path).collect();
        let reading = self.explorer.read(cx).rows_of(paths);
        let folder = shown.folder.clone();
        cx.spawn(async move |this, cx| {
            let entries = reading.await;
            this.update(cx, |this, cx| {
                // Not once another folder is on screen.
                if this.live(cx).is_some_and(|drawn| drawn.shown.folder.same(&folder)) {
                    cx.emit(menu(entries));
                }
            })
            .ok();
        })
        .detach();
    }

    /// Enter: opens what is selected, as Enter in the list does.
    fn open_selected(&mut self, cx: &mut Context<Self>) {
        let Some(drawn) = self.drawn.as_ref() else { return };
        let entries = self.selected_in(&drawn.shown, cx);
        self.take_pane(cx);
        self.explorer.update(cx, |e, cx| e.open_chosen(entries, cx));
    }

    /// F7: puts what is selected in a new folder.
    fn put_selected_in_new_folder(&mut self, cx: &mut Context<Self>) {
        let Some(drawn) = self.drawn.as_ref() else { return };
        let entries = self.selected_in(&drawn.shown, cx);
        self.take_pane(cx);
        self.explorer
            .update(cx, |e, cx| e.put_in_new_folder(Some(&entries), cx).detach());
    }

    /// The items of the folder mapped, biggest first: what the arrow keys step through.
    fn top_items(&self) -> Vec<usize> {
        let Some(drawn) = self.drawn.as_ref() else {
            return Vec::new();
        };
        let map = &drawn.shown.map;
        let first = map.first.first().map_or(0, |&v| v as usize).max(1);
        let end = map.end.first().map_or(0, |&v| v as usize).min(map.count);
        (first..end).collect()
    }

    /// An arrow key, Home or End: selects another of the folder's own items. Left and Up go to the previous one,
    /// Right and Down to the next (the other way round in Arabic for Left and Right).
    fn step(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let items = self.top_items();
        let (Some(drawn), false) = (self.drawn.as_ref(), items.is_empty()) else {
            return false;
        };
        let rtl = i18n::is_rtl();
        let tab = self.tab(cx);
        let at = self
            .explorer
            .read(cx)
            .tab(tab)
            .and_then(|t| t.selection.focus().and_then(|p| drawn.shown.node_of(p)))
            .and_then(|n| items.iter().position(|&i| i == n));
        let last = items.len() - 1;
        let to = match (key, rtl) {
            ("home", _) => 0,
            ("end", _) => last,
            ("up", _) | ("left", false) | ("right", true) => at.map_or(last, |a| a.saturating_sub(1)),
            ("down", _) | ("right", false) | ("left", true) => at.map_or(0, |a| (a + 1).min(last)),
            _ => return false,
        };
        let Some(path) = drawn.shown.map.paths.get(items[to]).cloned() else {
            return false;
        };
        self.take_pane(cx);
        self.explorer
            .update(cx, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        true
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let m = keystroke.modifiers;
        let plain = !m.control && !m.alt && !m.platform;
        let key = keystroke.key.as_str();
        if plain && !m.shift && key == "t" {
            cx.stop_propagation();
            self.next_mode(cx);
        } else if plain && !m.shift && self.step(key, cx) {
            cx.stop_propagation();
        } else if plain && key == "escape" {
            let tab = self.tab(cx);
            if self.explorer.read(cx).tab(tab).is_some_and(|t| !t.selection.is_empty()) {
                cx.stop_propagation();
                self.take_pane(cx);
                self.explorer.update(cx, |e, cx| e.select_only(None, cx));
            }
        }
    }

    /// The menu key (or Shift+F10): the menu of what is selected at its corner, else the folder's.
    fn keyboard_menu(&mut self, cx: &mut Context<Self>) {
        let Some(drawn) = self.drawn.as_ref() else { return };
        let tab = self.tab(cx);
        let body = self.body.get();
        let selected: Vec<(usize, FileEntry)> = self
            .explorer
            .read(cx)
            .tab(tab)
            .map(|t| {
                t.selection
                    .iter()
                    .filter_map(|p| {
                        let n = drawn.shown.node_of(p)?;
                        Some((n, drawn.shown.entry(n)?.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(&(node, _)) = selected.first() {
            let (x, y, w, h) = drawn.plan.rect(node);
            // The bottom start corner of the item.
            let corner_x = if drawn.plan.rtl { x + w } else { x };
            let position = body.origin + point(px(corner_x), px(y + h));
            let entries = selected.into_iter().map(|(_, e)| e).collect();
            self.ask_for_menu(&drawn.shown.clone(), entries, position, false, cx);
        } else {
            cx.emit(DiskUsageEvent::FolderMenu {
                folder: drawn.shown.folder.clone(),
                position: body.origin,
                shift: false,
            });
        }
    }

    /// Click: a folder (or its smaller items) is mapped; a file is selected, in its own folder if it's deeper.
    /// A second click on a file the first one selected opens it.
    fn clicked(&mut self, position: Point<Pixels>, count: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hover) = self.hit_at(position, cx) else { return };
        let Some(drawn) = self.live(cx) else { return };
        let shown = drawn.shown.clone();
        let map = &shown.map;
        let tab = self.tab(cx);
        self.take_pane(cx);
        let node = hover.node;
        if node == 0 {
            self.explorer.update(cx, |e, cx| e.select_only(None, cx));
            return;
        }
        let Some(path) = map.paths.get(node).cloned() else {
            return;
        };
        // The scan names each item as text.
        if hover.rest || glint_model::usage::is_folder(map, node) {
            self.explorer.update(cx, |e, cx| {
                e.navigate(Location::parse(&path), NavOptions::in_tab(tab), cx);
            });
        } else {
            let folder = map.parent.get(node).copied().unwrap_or(0) as usize;
            if folder == 0 {
                self.explorer
                    .update(cx, |e, cx| e.select_only(Some(Path::new(&path)), cx));
                // A double-click opens a file that the first click selected, not one that a click took you to.
                if window.clicks_on(path, count) >= 2
                    && let Some(entry) = shown.entry(node).cloned()
                {
                    self.explorer.update(cx, |e, cx| e.open_entry(&entry, cx).detach());
                }
            } else if let Some(folder_path) = map.paths.get(folder) {
                let folder = Location::parse(folder_path);
                self.explorer.update(cx, |e, cx| {
                    e.navigate(folder, NavOptions::in_tab(tab).selecting(path.clone()), cx);
                });
            }
        }
    }

    /// Right-click, with Shift held or not: the folder mapped has the folder's menu; any other item is selected (unless
    /// it is already) and gets the item menu.
    fn context_menu(&mut self, position: Point<Pixels>, shift: bool, cx: &mut Context<Self>) {
        let Some(hover) = self.hit_at(position, cx) else { return };
        let Some(drawn) = self.live(cx) else { return };
        let shown = drawn.shown.clone();
        let tab = self.tab(cx);
        self.take_pane(cx);
        if hover.node == 0 {
            cx.emit(DiskUsageEvent::FolderMenu {
                folder: shown.folder.clone(),
                position,
                shift,
            });
            return;
        }
        let Some(path) = shown.map.paths.get(hover.node).cloned() else {
            return;
        };
        let selected = self
            .explorer
            .read(cx)
            .tab(tab)
            .is_some_and(|t| t.selection.contains(Path::new(&path)));
        if !selected {
            self.explorer
                .update(cx, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        }
        let entries = self.selected_in(&shown, cx);
        self.ask_for_menu(&shown, entries, position, shift, cx);
    }

    /// The pointer moved over the map.
    fn pointer_moved(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.pointer != Some(position) {
            self.pointer = Some(position);
            cx.notify();
        }
    }

    /// The pointer left the map.
    fn pointer_left(&mut self, cx: &mut Context<Self>) {
        if self.pointer.take().is_some() {
            cx.notify();
        }
    }

    /// What a drop of `dragged` on the map would go into: the folder mapped. `None`
    /// where nothing can be dropped (an archive has no map, a folder Windows keeps closed takes nothing) or
    /// where it would do nothing (they are in it already).
    fn drop_target(&self, dragged: &[PathBuf], cx: &App) -> Option<PathBuf> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        if tab.location.is_page() || tab.find.is_some() || tab.archive().is_some() || tab.is_closed() {
            return None;
        }
        let dest = tab.location.to_path_buf();
        let nothing = !dragged.is_empty() && !is_bin(&dest) && !dragged.iter().any(|path| droppable(path, &dest));
        (!nothing).then_some(dest)
    }

    /// The words on the drag's picture for a drop into `dest`.
    fn drop_words(&self, dest: &Path, cx: &App) -> Under {
        drops::into_folder(self.explorer.read(cx).tab_name(&Location::from_path(dest)), dest, cx)
    }

    /// Files dragged over the window moved (every listener hears every move): when the pointer is over the map,
    /// answer what a drop would do and outline the map.
    fn files_over(&mut self, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let target = if drops::are_over(event) && self.live(cx).is_some() {
            self.drop_target(drops::dragged(event), cx)
        } else {
            None
        };
        if let Some(dest) = &target {
            drops::answer(cx, Answer::Accept(self.drop_words(dest, cx)));
        }
        let over = target.is_some();
        if self.drop_over != over {
            self.drop_over = over;
            cx.notify();
        }
    }

    /// Files were dropped on the map: copied, moved or linked into the folder mapped, as the drop says.
    fn files_dropped(&mut self, drop: &ExternalPaths, cx: &mut Context<Self>) {
        self.drop_over = false;
        cx.notify();
        let Some(dest) = self.drop_target(drop.paths(), cx) else {
            return;
        };
        let Some(action) = drops::action(drop.paths(), &dest, cx) else {
            return;
        };
        let paths = drop.paths().to_vec();
        self.explorer
            .update(cx, |_, cx| Explorer::drop_files(paths, &dest, action, cx).detach());
    }

    /// Makes sure the plan for the map and size now is being made or is there. Cheap when nothing changed. The work
    /// runs on a background thread; the old plan stays on screen meanwhile.
    fn ensure_plan(&mut self, shown: &Arc<Shown>, cx: &mut Context<Self>) {
        let size = self.body.get().size;
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        if width <= 0. || height <= 0. {
            return;
        }
        let now_ms = match self.arrived {
            Some((id, now)) if id == shown.id => now,
            _ => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0., |d| d.as_secs_f64() * 1000.);
                self.arrived = Some((shown.id, now));
                now
            }
        };
        let want = Want {
            shown: shown.clone(),
            width,
            height,
            mode: self.mode,
            colors: MapColors::new(crate::theme::settled(cx), crate::theme::map_tones(cx)),
            now_ms,
            rtl: i18n::is_rtl(),
        };
        if self.drawn.as_ref().is_some_and(|d| want.is_met_by(&d.plan)) {
            return;
        }
        if self.building.as_ref().is_some_and(|b| b.same_as(&want)) {
            return;
        }
        self.building = Some(want.clone());
        cx.spawn(async move |this, cx| {
            let for_plan = want.clone();
            let plan = cx
                .background_executor()
                .spawn(async move { Plan::build(&for_plan) })
                .await;
            this.update(cx, |this, cx| this.plan_ready(&want, plan, cx)).ok();
        })
        .detach();
    }

    /// A plan came back. It's used unless something newer is wanted meanwhile.
    fn plan_ready(&mut self, want: &Want, plan: Plan, cx: &mut Context<Self>) {
        let wanted_still = self.building.as_ref().is_some_and(|b| b.same_as(want));
        if !wanted_still {
            return;
        }
        self.building = None;
        let tab = self.tab(cx);
        let run = self
            .usage
            .read(cx)
            .run(tab)
            .map(|r| (r.id, r.current().is_some_and(|s| s.id == want.shown.id)));
        self.drawn = Some(Drawn {
            plan: Arc::new(plan),
            shown: want.shown.clone(),
        });
        // Timed when this folder's own map is drawn (not a part of an earlier one shown meanwhile).
        if let Some((id, true)) = run {
            self.usage.update(cx, |usage, cx| usage.mark_shown(tab, id, cx));
        }
        cx.notify();
    }
}
