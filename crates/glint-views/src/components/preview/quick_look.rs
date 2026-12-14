//! Quick Look: Space on the focused item shows it large over the window; the arrows flip through the list underneath;
//! Space or Escape closes it.
//!
//! The box it is in, and its keys, are [`Look`]'s, holding the same previewer the pane would show for the item.
//!
//! `Explorer::quick_look` says Quick Look is open; the model clears it when the tab changes.
//! Opening here sets it, and the view clears it when it goes.

use super::look::{Look, LookEvent};
use crate::explorer::{self, Explorer};
use crate::kit::DialogView;
use crate::kit::prelude::*;
use glint_model::entries::FileEntry;
use std::path::Path;
use std::time::{Duration, Instant};

/// The shortest time between two items shown: a held arrow key (30 steps a second) shows an item each 70 ms,
/// not a full picture decoded for every row it passes. A single press is still shown at once.
const SETTLE: Duration = Duration::from_millis(70);

/// Quick Look's dialog content.
pub struct QuickLook {
    explorer: Entity<Explorer>,
    look: Entity<Look>,
    /// When the item shown last changed (the executor's clock), and the change waiting for `SETTLE` to pass.
    shown_at: Option<Instant>,
    settling: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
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

/// The item `step` rows from the focused one, kept inside the list (no wrap-around, as the arrows in the list).
fn neighbour(explorer: &Explorer, step: isize) -> Option<FileEntry> {
    let tab = explorer.active_tab()?;
    let current = looked(explorer)?;
    let at = tab.rows.position_of(&current.path)?;
    let next = at.checked_add_signed(step)?;
    tab.rows.get(next).cloned()
}

impl QuickLook {
    fn new(entry: FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let look = cx.new(|cx| Look::new("quick-look", entry, window, cx));
        let subscriptions = [
            // Quick Look follows the cursor, so arrowing through the list flips through previews.
            cx.observe_in(&explorer, window, |this, explorer, window, cx| {
                this.follow(&explorer, window, cx);
            }),
            cx.subscribe(&look, |this, _, event: &LookEvent, cx| match event {
                LookEvent::Step(step) => this.step(*step, cx),
                LookEvent::Closed => this.explorer.update(cx, |explorer, _| explorer.quick_look = false),
            }),
        ];
        // The model's flag stays set only while this is open.
        cx.on_release(|_, cx| {
            if let Some(explorer) = explorer::try_explorer(cx) {
                explorer.update(cx, |explorer, _| explorer.quick_look = false);
            }
        })
        .detach();
        QuickLook {
            explorer,
            look,
            shown_at: None,
            settling: None,
            _subscriptions: subscriptions,
        }
    }

    /// The item shown.
    #[cfg(test)]
    pub fn entry(&self, cx: &App) -> FileEntry {
        self.view(cx).read(cx).entry().clone()
    }

    /// The preview in the dialog.
    #[cfg(test)]
    pub fn view(&self, cx: &App) -> Entity<super::frame::EntryView> {
        self.look.read(cx).view().clone()
    }

    /// Whether it is maximized.
    #[cfg(test)]
    pub fn is_maximized(&self, cx: &App) -> bool {
        self.look.read(cx).is_maximized()
    }

    /// Whether `entry` is what it shows now.
    fn shows(&self, entry: &FileEntry, cx: &App) -> bool {
        let shown = self.look.read(cx).view().read(cx).entry();
        shown.path == entry.path && shown.modified == entry.modified
    }

    /// The explorer changed: show the item the keyboard is on now, or close when there is none.
    fn follow(&mut self, explorer: &Entity<Explorer>, window: &mut Window, cx: &mut Context<Self>) {
        // Anything that changes the tab clears the flag (the model's rule).
        if !explorer.read(cx).quick_look {
            close(window, cx);
            return;
        }
        let Some(entry) = looked(explorer.read(cx)) else {
            close(window, cx);
            return;
        };
        if self.shows(&entry, cx) {
            self.settling = None;
            return;
        }
        let now = cx.background_executor().now();
        let wait = self.shown_at.map_or(Duration::ZERO, |at| {
            SETTLE.saturating_sub(now.saturating_duration_since(at))
        });
        if wait.is_zero() {
            self.settling = None;
            self.show(entry, window, cx);
        } else if self.settling.is_none() {
            // The item the keyboard is on when the wait is over is the one shown.
            self.settling = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update_in(cx, |this, window, cx| {
                    this.settling = None;
                    if let Some(entry) = looked(this.explorer.read(cx)) {
                        this.show(entry, window, cx);
                    }
                })
                .ok();
            }));
        }
    }

    /// Shows `entry`, unless it is already the one shown.
    fn show(&mut self, entry: FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows(&entry, cx) {
            return;
        }
        self.shown_at = Some(cx.background_executor().now());
        self.look.update(cx, |look, cx| look.show(entry, window, cx));
    }

    /// Next or previous item of the list: the list's own selection moves, and Quick Look follows.
    fn step(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(next) = neighbour(self.explorer.read(cx), step) else {
            return;
        };
        self.explorer
            .update(cx, |explorer, cx| explorer.select_only(Some(&next.path), cx));
    }
}

impl Render for QuickLook {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.look.clone()
    }
}

/// Whether Quick Look is showing.
pub fn is_open(window: &mut Window, cx: &mut App) -> bool {
    DialogView::<QuickLook>::is_showing(window, cx)
}

/// The open Quick Look, if one is.
#[cfg(test)]
pub fn current(cx: &App) -> Option<Entity<QuickLook>> {
    DialogView::get(cx)
}

/// Opens Quick Look on the item the keyboard is on in the active tab; nothing happens without one, or when
/// it is open already.
pub fn open(window: &mut Window, cx: &mut App) {
    if is_open(window, cx) {
        return;
    }
    let explorer = explorer::explorer(cx);
    let Some(entry) = looked(explorer.read(cx)) else {
        return;
    };
    explorer.update(cx, |explorer, _| explorer.quick_look = true);
    let view = cx.new(|cx| QuickLook::new(entry, window, cx));
    DialogView::set(&view, cx);
    let look = view.read(cx).look.clone();
    // It opens out of the row or tile of what it shows, and goes back into it (the one it shows now: the arrows move
    // it).
    let from = |window: &Window, cx: &App| {
        let explorer = explorer::try_explorer(cx)?.read(cx);
        let shown = looked(explorer)?;
        crate::stage::spot_of(explorer.active_pane().min(1), &shown.path, window, cx)
    };
    Look::open(&look, view, from, window, cx);
}

/// Closes Quick Look.
pub fn close(window: &mut Window, cx: &mut App) {
    if is_open(window, cx) {
        window.close_dialog(cx);
    }
    if let Some(explorer) = explorer::try_explorer(cx) {
        explorer.update(cx, |explorer, _| explorer.quick_look = false);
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

/// Makes Quick Look match the explorer's flag: opens it when the model asked for it (a Recycle Bin item is
/// looked at rather than opened), closes it when the model cleared it (another tab came forward). The
/// workspace calls this after the explorer changes.
pub fn sync(window: &mut Window, cx: &mut App) {
    let wanted = explorer::try_explorer(cx).is_some_and(|e| e.read(cx).quick_look);
    let open_now = is_open(window, cx);
    if wanted && !open_now {
        open(window, cx);
    } else if !wanted && open_now {
        close(window, cx);
    }
}
