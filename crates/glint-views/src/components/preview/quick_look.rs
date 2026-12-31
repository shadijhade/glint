//! Quick Look: Space on the focused item shows it large over the window, or in a window of its own
//! (`quick_look/window.rs`); the arrows, Home and End and the box's buttons go through the list underneath, or through what
//! is selected in it when that is several items; Enter opens the item, and Space or Escape closes it. Held, Space shows the
//! item only until it is let go of.
//!
//! A folder can be cleared out from here too. Delete sends the item to the Recycle Bin and goes on to the next one, Alt
//! and a digit label it, Ctrl+C copies it, and Ctrl+Z takes back the last thing done here and shows its item again. One
//! deleted from a search's results is back in its folder then, but not in the results, so it isn't shown.
//!
//! While a picture is looked at, the next one is read, so that it is there when it is gone on to.
//!
//! The box it is in, and its keys, are [`Look`]'s, holding the same previewer the pane would show for the item.
//!
//! [`Explorer::quick_look`] says whether it is asked for: opening here sets it, the view clears it when it goes, and the
//! model clears it when another tab comes forward. The workspace calls [`sync`] whenever it changes.

pub(super) mod window;

use super::frame::{EntryView, Position};
use super::look::{Look, LookEvent, Step};
use super::picture::ahead;
use crate::explorer::tags::{self, TagsChanged};
use crate::explorer::{self, Deleting, DriveKind, Explorer, ExplorerEvent, OpNotice, Selection, Tab, UndoId};
use crate::keep::Keep;
use crate::kit::DialogView;
use crate::kit::prelude::*;
use crate::state;
use glint_model::aware::ClipboardMode;
use glint_model::entries::FileEntry;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The shortest time between two items shown: a held arrow key (30 steps a second) shows an item each 70 ms,
/// not a full picture decoded for every row it passes. A single press is still shown at once.
pub(super) const SETTLE: Duration = Duration::from_millis(70);
/// How long an item is looked at before the picture after it is read: a held arrow key goes on sooner.
const REST: Duration = Duration::from_millis(120);
/// How often it is seen whether the item is all there by then, before the next one is left alone.
const TRIES: usize = 40;

/// Quick Look's dialog content.
pub struct QuickLook {
    /// It has a window to itself.
    alone: bool,
    explorer: Entity<Explorer>,
    look: Entity<Look>,
    /// When the item shown last changed (the executor's clock), and the change waiting for `SETTLE` to pass.
    shown_at: Option<Instant>,
    settling: Option<Task<()>>,
    /// The way the person goes through the list, and the wait before the next picture that way is read.
    way: Step,
    ahead: Keep<Task<()>>,
    /// An item is on its way to the Recycle Bin.
    deleting: bool,
    /// An item's label is being written.
    labeling: bool,
    /// The item that Delete was pressed for, and the one to go on to once it is gone.
    next: Option<(PathBuf, PathBuf)>,
    /// The item Ctrl+Z took something back for, until it is shown.
    back: Option<PathBuf>,
    /// What was selected as it opened, when that is gone through: an item brought back is selected with the others again.
    picked: Option<Selection>,
    /// The last step there was to undo as it opened. Only what was done since is taken back here.
    before: Option<UndoId>,
    _subscriptions: [Subscription; 4],
}

/// The item the keyboard is on in the active tab, else the first selected: Quick Look's item (`looked`).
#[must_use]
pub fn looked(explorer: &Explorer) -> Option<FileEntry> {
    let tab = explorer.active_tab()?;
    let by_path = |path: &Path| tab.rows.position_of(path).and_then(|i| tab.rows.get(i)).cloned();
    tab.selection
        .focus()
        .and_then(by_path)
        .or_else(|| tab.selection.iter().next().and_then(by_path))
}

/// Whether `path` is one of several items selected in `tab`: those are gone through then, and stay selected.
fn is_one_of_several(tab: &Tab, path: &Path) -> bool {
    tab.selection.len() > 1 && tab.selection.contains(path)
}

/// Where [`looked`]'s item is among those gone through, and with it these, in the order of the list, when they are the ones
/// selected and not the whole list. None when it is the only one: there is nowhere to go.
fn among(explorer: &Explorer) -> Option<(Position, Option<Vec<&FileEntry>>)> {
    let tab = explorer.active_tab()?;
    let shown = looked(explorer)?.path;
    let picked = is_one_of_several(tab, &shown).then(|| tab.rows.chosen(&tab.selection));
    // A filter may hide the others.
    let picked = picked.filter(|picked| picked.len() > 1);
    let (at, of) = match &picked {
        Some(picked) => {
            let is_shown = |entry: &&FileEntry| entry.path.as_os_str() == shown.as_os_str();
            (picked.iter().position(is_shown)?, picked.len())
        }
        None => (tab.rows.position_of(&shown)?, tab.rows.len()),
    };
    (of > 1).then_some((Position { at, of }, picked))
}

/// Where [`looked`]'s item is among those gone through ([`among`]).
fn position(explorer: &Explorer) -> Option<Position> {
    among(explorer).map(|(position, _)| position)
}

/// The item `step` goes to from the one shown. None past the ends (no wrap-around, as the arrows in the list).
fn toward(explorer: &Explorer, step: Step) -> Option<FileEntry> {
    let (position, picked) = among(explorer)?;
    let to = step.from(position)?;
    match picked {
        Some(picked) => picked.get(to).copied().cloned(),
        None => explorer.active_tab()?.rows.get(to).cloned(),
    }
}

/// Moves the keyboard to `path`, which Quick Look follows. What is selected stays when that is one of several.
fn go_to(path: &Path, explorer: &mut Explorer, cx: &mut Context<Explorer>) {
    if explorer.active_tab().is_some_and(|tab| is_one_of_several(tab, path)) {
        explorer.set_focus(Some(path), None, cx);
    } else {
        explorer.select_only(Some(path), cx);
    }
}

/// Whether `path` is on a disk in this PC, or a stick: nothing is read ahead over a network.
fn is_near(explorer: &Explorer, path: &Path) -> bool {
    let here = |kind: DriveKind| kind.is_hard_disk() || kind == DriveKind::Removable;
    let mut drives = explorer.drives().iter();
    drives.any(|drive| here(drive.kind) && path.starts_with(&drive.path))
}

impl QuickLook {
    fn new(entry: &FileEntry, alone: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let position = position(explorer.read(cx));
        let look = cx.new(|cx| {
            let mut look = Look::new("quick-look", entry, window, cx);
            look.set_position(position, window, cx);
            if alone {
                look.settle_in(window);
            }
            look
        });
        let hub = tags::hub(cx);
        let subscriptions = [
            // Quick Look follows the cursor, so arrowing through the list flips through previews.
            cx.observe_in(&explorer, window, |this, explorer, window, cx| {
                this.follow(&explorer, window, cx);
            }),
            cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, _| {
                // The item isn't back, and another may get its name.
                if matches!(event, ExplorerEvent::Operation(OpNotice::UndoFailed { .. })) {
                    this.back = None;
                }
            }),
            // The label is written, or couldn't be.
            cx.subscribe(&hub, |this, _, _: &TagsChanged, _| this.labeling = false),
            cx.subscribe_in(&look, window, |this, _, event: &LookEvent, window, cx| match event {
                LookEvent::Step(step) => this.step(*step, cx),
                LookEvent::Delete => this.delete(cx),
                LookEvent::Label(nth) => this.label(*nth, window, cx),
                LookEvent::Copy => this.copy(cx),
                LookEvent::Undo => this.undo(window, cx),
                LookEvent::Closed => ended(cx),
            }),
        ];
        // The model's flag stays set only while this is open.
        cx.on_release(|_, cx| {
            if let Some(explorer) = explorer::try_explorer(cx) {
                explorer.update(cx, |explorer, cx| explorer.set_quick_look(false, cx));
            }
        })
        .detach();
        let tab = explorer.read(cx).active_tab();
        let picked = tab.filter(|tab| is_one_of_several(tab, &entry.path));
        let mut this = QuickLook {
            picked: picked.map(|tab| tab.selection.clone()),
            before: explorer.read(cx).next_undo().map(|(step, _)| step),
            alone,
            explorer,
            look,
            shown_at: None,
            settling: None,
            way: Step::Next,
            ahead: Keep::default(),
            deleting: false,
            labeling: false,
            next: None,
            back: None,
            _subscriptions: subscriptions,
        };
        this.look_ahead(window, cx);
        this
    }

    /// The item shown.
    #[cfg(test)]
    pub fn entry(&self, cx: &App) -> FileEntry {
        self.view(cx).read(cx).entry().clone()
    }

    /// The preview in the dialog.
    #[cfg(test)]
    pub fn view(&self, cx: &App) -> Entity<EntryView> {
        self.look.read(cx).view(cx).clone()
    }

    /// Whether its preview is all there.
    #[cfg(test)]
    pub fn at_rest(&self, cx: &App) -> bool {
        self.look.read(cx).at_rest(cx)
    }

    /// Whether it is maximized.
    #[cfg(test)]
    pub fn is_maximized(&self, cx: &App) -> bool {
        self.look.read(cx).is_maximized()
    }

    /// The explorer changed: show the item the keyboard is on now, or close when there is none.
    fn follow(&mut self, explorer: &Entity<Explorer>, window: &mut Window, cx: &mut Context<Self>) {
        // Another tab came forward: its selection isn't Quick Look's.
        if !explorer.read(cx).quick_look() {
            close(window, cx);
            return;
        }
        if let Some((path, with)) = self.bound_for(explorer.read(cx)) {
            explorer.update(cx, |explorer, cx| {
                if with.len() > 1 {
                    explorer.set_selection(with, Some(&path), Some(&path), cx);
                } else {
                    go_to(&path, explorer, cx);
                }
            });
        }
        let Some(entry) = looked(explorer.read(cx)) else {
            close(window, cx);
            return;
        };
        if self.look.read(cx).is_showing(&entry, cx) {
            self.settling = None;
            // The list around it may have changed: more of a search's hits came in, or a filter was cleared.
            self.place(window, cx);
            return;
        }
        let now = cx.background_executor().now();
        let wait = self.shown_at.map_or(Duration::ZERO, |at| {
            SETTLE.saturating_sub(now.saturating_duration_since(at))
        });
        if wait.is_zero() {
            self.settling = None;
            self.show(&entry, window, cx);
        } else if self.settling.is_none() {
            // The item the keyboard is on when the wait is over is the one shown.
            self.settling = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update_in(cx, |this, window, cx| {
                    this.settling = None;
                    if let Some(entry) = looked(this.explorer.read(cx)) {
                        this.show(&entry, window, cx);
                    }
                })
                .ok();
            }));
        }
    }

    fn show(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.shown_at = Some(cx.background_executor().now());
        self.look.update(cx, |look, cx| look.show(entry, window, cx));
        if self.alone {
            window.set_window_title(&window::title(entry));
        }
        self.place(window, cx);
        self.look_ahead(window, cx);
    }

    /// Reads the picture that comes next once this item is there and was looked at for a moment.
    fn look_ahead(&mut self, window: &Window, cx: &mut Context<Self>) {
        let explorer = self.explorer.read(cx);
        let next = toward(explorer, self.way).filter(|next| ahead::is_wanted(next) && is_near(explorer, &next.path));
        let reading = next.map(|next| {
            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..TRIES {
                    cx.background_executor().timer(REST).await;
                    let read = this.update_in(cx, |this, window, cx| {
                        let is_there = this.look.read(cx).at_rest(cx);
                        if is_there {
                            ahead::read(&next, window, cx);
                        }
                        is_there
                    });
                    if read.unwrap_or(true) {
                        return;
                    }
                }
            })
        });
        self.ahead.hold(reading);
    }

    /// Tells the box where its item is in the list.
    fn place(&self, window: &mut Window, cx: &mut Context<Self>) {
        let position = position(self.explorer.read(cx));
        self.look.update(cx, |look, cx| look.set_position(position, window, cx));
    }

    /// Another item of the list: the list's own selection moves, and Quick Look follows.
    fn step(&mut self, step: Step, cx: &mut Context<Self>) {
        let Some(next) = toward(self.explorer.read(cx), step) else {
            return;
        };
        (self.next, self.back) = (None, None);
        self.way = match step {
            Step::Next | Step::First => Step::Next,
            Step::Previous | Step::Last => Step::Previous,
        };
        self.explorer.update(cx, |explorer, cx| go_to(&next.path, explorer, cx));
    }

    /// The item to go to by itself: the one something was taken back for, once the list has it, or the one after the item
    /// deleted. The explorer goes on to that one too when nothing else is selected, but the list may be read again before it
    /// does. Beside one that is back are the items to select with it: those of [`Self::picked`] that are still there, if it
    /// was one of them.
    fn bound_for(&mut self, explorer: &Explorer) -> Option<(PathBuf, Vec<PathBuf>)> {
        let tab = explorer.active_tab()?;
        let listed = |path: &Path| tab.rows.position_of(path).is_some();
        if let Some(back) = self.back.take_if(|back| listed(back)) {
            let picked = self.picked.as_ref().filter(|picked| picked.contains(&back));
            let with = picked.map(|picked| tab.rows.chosen(picked)).unwrap_or_default();
            return Some((back, with.into_iter().map(|entry| entry.path.clone()).collect()));
        }
        let goes_on = |(gone, next): &mut (PathBuf, PathBuf)| !tab.selection.contains(gone) && listed(next);
        self.next.take_if(goes_on).map(|(_, next)| (next, Vec::new()))
    }

    /// The preview on screen, if it is of the item the keyboard is on. One stepped to a moment ago isn't on screen yet, and
    /// nothing is done to an item before it is seen.
    fn seen(&self, cx: &App) -> Option<Entity<EntryView>> {
        let view = self.look.read(cx).view(cx);
        let entry = looked(self.explorer.read(cx))?;
        (view.read(cx).entry().path == entry.path).then(|| view.clone())
    }

    /// Sends the item to the Recycle Bin, as Delete does in the list, and goes on to the one after it, or from the last to
    /// the one before. An item that stays is still shown: it was in use, or the answer to a question was no. An archive
    /// stays while something in it is on screen.
    fn delete(&mut self, cx: &mut Context<Self>) {
        let explorer = self.explorer.read(cx);
        let in_the_bin = explorer.active_tab().is_some_and(Tab::is_recycle_bin);
        let is_inside = self.look.read(cx).inside(cx).is_some();
        let Some(view) = self.seen(cx).filter(|_| !self.deleting && !in_the_bin && !is_inside) else {
            return;
        };
        let path = view.read(cx).entry().path.clone();
        let next = toward(explorer, Step::Next)
            .or_else(|| toward(explorer, Step::Previous))
            .map(|next| next.path);
        (self.next, self.back) = (next.clone().map(|next| (path.clone(), next)), None);
        self.deleting = true;
        let deletion = self.explorer.update(cx, |explorer, cx| {
            // What is selected elsewhere isn't gone through, and Quick Look would go on to it instead of the next one.
            go_to(&path, explorer, cx);
            explorer.delete_paths(vec![path], Deleting::ToRecycleBin, next, cx)
        });
        // Detached: it goes on when the box is closed.
        cx.spawn(async move |this, cx| {
            deletion.await;
            this.update(cx, |this, _| this.deleting = false).ok();
        })
        .detach();
    }

    /// Copies the item, as Ctrl+C does in the list, or what is on screen of the archive that it is.
    fn copy(&self, cx: &mut Context<Self>) {
        let inside = self.look.read(cx).inside(cx);
        let seen = self.seen(cx).map(|view| view.read(cx).entry().path.clone());
        self.explorer.update(cx, |explorer, cx| match (inside, seen) {
            (Some(inside), _) => Explorer::copy_out(vec![inside], cx),
            (None, Some(item)) => explorer.copy_to_clipboard(vec![item], ClipboardMode::Copy, cx).detach(),
            (None, None) => {}
        });
    }

    /// Presses the item's label at this place, as its dot in the strip under the preview does.
    fn label(&mut self, nth: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let label = match nth.map(|nth| state::settings(cx).labels.get(nth)) {
            // There are fewer labels.
            Some(None) => return,
            Some(Some(label)) => Some(label.name.clone()),
            None => None,
        };
        let marks = self.seen(cx).and_then(|view| view.read(cx).marks().cloned());
        if let Some(marks) = marks {
            self.labeling = true;
            marks.update(cx, |marks, cx| marks.press_label(label.as_deref(), window, cx));
        }
    }

    /// Takes back the last thing done to an item here, and shows that item once the list has it again.
    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.explorer.read(cx).last_change_of_one(self.before);
        // A deletion or a label can be taken back once it is done, and what was done before it isn't meant.
        let Some((step, path)) = last.filter(|_| !self.deleting && !self.labeling) else {
            return;
        };
        self.back = Some(path);
        let explorer = self.explorer.clone();
        explorer.update(cx, |explorer, cx| explorer.undo(Some(step), cx).detach());
        self.follow(&explorer, window, cx);
    }
}

impl Render for QuickLook {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.look.clone()
    }
}

/// Whether Quick Look is showing, over `window` or in its own.
pub fn is_open(window: &mut Window, cx: &mut App) -> bool {
    window::is_open(cx) || DialogView::<QuickLook>::is_showing(window, cx)
}

/// Whether `handle` is Quick Look's own window, so a "last window closed" check can leave it out.
#[must_use]
pub fn is_its_window(cx: &App, handle: AnyWindowHandle) -> bool {
    window::is_one(cx, handle)
}

/// The main window is put away: Quick Look's own goes too.
pub fn leave_with_main(cx: &mut App) {
    if window::is_open(cx) {
        ended(cx);
    }
}

/// The open Quick Look, if one is, over the window or in its own.
#[cfg(test)]
pub fn current(cx: &App) -> Option<Entity<QuickLook>> {
    window::current(cx)
        .map(|(look, _)| look)
        .or_else(|| DialogView::get(cx))
}

/// Opens Quick Look on the item the keyboard is on in the active tab; nothing happens without one, or when
/// it is open already, but that its own window comes to the front.
pub fn open(window: &mut Window, cx: &mut App) {
    if is_open(window, cx) {
        window::show(cx);
        return;
    }
    let explorer = explorer::explorer(cx);
    let entry = looked(explorer.read(cx));
    explorer.update(cx, |explorer, cx| explorer.set_quick_look(entry.is_some(), cx));
    let Some(entry) = entry else {
        return;
    };
    if state::settings(cx).quick_look.own_window && window::open(&entry, cx) {
        return;
    }
    let view = cx.new(|cx| QuickLook::new(&entry, false, window, cx));
    DialogView::set(&view, cx);
    let look = view.read(cx).look.clone();
    // It opens out of the row or tile of what it shows, and goes back into it (the one it shows now: the arrows move
    // it).
    let from = |window: &Window, cx: &App| {
        let explorer = explorer::try_explorer(cx)?.read(cx);
        let shown = looked(explorer)?;
        crate::stage::spot_of(explorer.active_pane(), &shown.path, window, cx)
    };
    Look::open(&look, view, from, window, cx);
}

/// Closes Quick Look.
pub fn close(window: &mut Window, cx: &mut App) {
    if !window::is_open(cx) && is_open(window, cx) {
        window.close_dialog(cx);
    }
    ended(cx);
}

/// Quick Look's window goes, if it has one, as it does with the main window, and nobody asks for Quick Look any longer.
fn ended(cx: &mut App) {
    window::close(cx);
    if let Some(explorer) = explorer::try_explorer(cx) {
        explorer.update(cx, |explorer, cx| explorer.set_quick_look(false, cx));
    }
}

/// Space: opens Quick Look when it is closed, closes it when it is open (the `QuickLook` action).
pub fn toggle(window: &mut Window, cx: &mut App) {
    if is_open(window, cx) {
        close(window, cx);
    } else {
        open(window, cx);
    }
}

/// Makes Quick Look match what the explorer asks for: opens it (a Recycle Bin item is looked at rather than opened), or
/// closes it (another tab came forward).
pub fn sync(window: &mut Window, cx: &mut App) {
    let wanted = explorer::try_explorer(cx).is_some_and(|e| e.read(cx).quick_look());
    let open_now = is_open(window, cx);
    if wanted && !open_now {
        open(window, cx);
    } else if !wanted && open_now {
        close(window, cx);
    }
}
