//! One item's preview after another in one place: the pane's, or Quick Look's.
//!
//! The old preview stays up until the next one is all there (its picture decoded, its text read, its details in), at
//! most [`HOLD`], so that going through a list never shows the empty frame of a preview still being read.
//!
//! An archive's preview is gone through ([`Walk`]): a file in it takes the archive's place on screen, and the archive's
//! own preview is kept as it was left, for the way back.

use super::choose::{Body, View, choose};
use super::frame::{EntryEvent, EntryView, Place, Position};
use super::look::Step;
use super::quick_look::SETTLE;
use super::walk::{self, Walk};
use crate::explorer;
use crate::keep::Keep;
use crate::kit::prelude::*;
use glint_model::entries::{FileEntry, is_closed, is_locked, is_online_only};
use gpui_kit::Size;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The longest a preview stays up for the next one to be ready; after it the next one shows as it is.
pub(super) const HOLD: Duration = Duration::from_millis(150);

/// The preview on screen, and the next one while it gets ready.
pub(super) struct Handover {
    place: Place,
    maximized: bool,
    shown: Preview,
    /// The preview of the archive that the one on screen is of a file in.
    archive: Option<Preview>,
    incoming: Option<Incoming>,
    /// The wait for the next preview. It isn't started anew when yet another item is asked for, so a held arrow key
    /// shows an item each [`HOLD`] even when none of them is ready by then.
    hold: Keep<Task<()>>,
    /// When it went on to another file in the archive last (the executor's clock), and the wait before the next one.
    followed_at: Option<Instant>,
    settling: Option<Task<()>>,
}

/// An item's preview, whose header asks through the [`Handover`].
struct Preview {
    view: Entity<EntryView>,
    /// The way through the archive that the item is.
    walk: Option<Entity<Walk>>,
    _header: Subscription,
    _walk: Option<Subscription>,
}

/// The next item's preview, which takes the place of the one on screen once it is ready.
struct Incoming {
    preview: Preview,
    /// Whether it is of a file in the archive on screen, and not of the next item.
    is_inside: bool,
    /// How large it is drawn unseen meanwhile, where that isn't the size of the one on screen.
    size: Option<Size<Pixels>>,
    _ready: Subscription,
}

impl Preview {
    fn new(entry: &FileEntry, place: Place, window: &mut Window, cx: &mut Context<Handover>) -> Self {
        let view = cx.new(|cx| EntryView::new(entry.clone(), place, window, cx));
        let walk = (choose(entry, View::File) == Body::Archive).then(|| walk::of(entry, cx));
        let follow = walk
            .as_ref()
            .map(|walk| cx.observe_in(walk, window, |this, _, window, cx| this.follow(window, cx)));
        Preview {
            _header: cx.subscribe(&view, |_, _, event: &EntryEvent, cx| cx.emit(*event)),
            view,
            walk,
            _walk: follow,
        }
    }

    /// The preview of `file`, which `walk` came to.
    fn inside(
        file: &FileEntry,
        walk: Entity<Walk>,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Handover>,
    ) -> Self {
        let preview = Self::new(file, place, window, cx);
        preview.view.update(cx, |view, cx| view.go_by(walk, cx));
        preview
    }

    /// Whether it is of the file that `entry` is: one that came within reach since (a cloud file downloaded, a closed
    /// folder opened) is another.
    fn is_of_file(&self, entry: &FileEntry, cx: &App) -> bool {
        let reach = |entry: &FileEntry| (is_online_only(entry), is_closed(entry), is_locked(entry));
        let shown = self.view.read(cx).entry();
        shown.path == entry.path && reach(shown) == reach(entry)
    }

    /// Whether it is of `entry`, as the file is now: written since, it isn't. A photo in the Gallery has the date it was
    /// taken then too, but hardly ever its size.
    fn is_of(&self, entry: &FileEntry, cx: &App) -> bool {
        let shown = self.view.read(cx).entry();
        self.is_of_file(entry, cx) && (shown.modified, shown.size) == (entry.modified, entry.size)
    }

    /// Shows `entry`, which is its file written since, in the place it is scrolled to. Returns whether it can.
    fn renew(&self, entry: &FileEntry, window: &mut Window, cx: &mut App) -> bool {
        self.is_of_file(entry, cx) && self.view.update(cx, |view, cx| view.renew(entry, window, cx))
    }
}

impl EventEmitter<EntryEvent> for Handover {}

impl Handover {
    /// The preview of `entry` in `place`. There is none before it to keep up, so it shows at once.
    pub(super) fn new(entry: &FileEntry, place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut handover = Handover {
            place,
            maximized: false,
            shown: Preview::new(entry, place, window, cx),
            archive: None,
            incoming: None,
            hold: Keep::default(),
            followed_at: None,
            settling: None,
        };
        // The archive may be gone through in the other place already.
        handover.follow(window, cx);
        handover.hand_over(window, cx);
        handover
    }

    /// The preview on screen.
    #[must_use]
    pub(super) fn view(&self) -> &Entity<EntryView> {
        &self.shown.view
    }

    /// Whether the preview is all there: none is on its way, and the one on screen has what it reads (a picture
    /// decoded, a text read, the details), which core's threads read.
    #[must_use]
    pub(super) fn at_rest(&self, cx: &App) -> bool {
        self.incoming.is_none() && self.shown.view.read(cx).ready(cx)
    }

    /// The preview getting ready to take its place.
    #[cfg(test)]
    #[must_use]
    pub(super) fn incoming(&self) -> Option<&Entity<EntryView>> {
        self.incoming.as_ref().map(|next| &next.preview.view)
    }

    /// The preview on its way that is drawn unseen, as that of a picture or a video's cover is.
    #[must_use]
    pub(super) fn unseen(&self, cx: &App) -> Option<&Entity<EntryView>> {
        let view = self.incoming.as_ref().map(|next| &next.preview.view);
        view.filter(|view| matches!(view.read(cx).body(), Body::Picture | Body::Cover))
    }

    /// Has that one be drawn as large as it will be in Quick Look's box, which takes its shape.
    pub(super) fn size_unseen(&mut self, size: Size<Pixels>) {
        if let Some(next) = &mut self.incoming {
            next.size = Some(size);
        }
    }

    /// Whether `entry` is the item asked for last: it is on screen, or on its way there.
    #[must_use]
    pub(super) fn is_showing(&self, entry: &FileEntry, cx: &App) -> bool {
        self.last().is_of(entry, cx)
    }

    /// The preview of the item on screen: of the archive, when that is of a file in one.
    fn own(&self) -> &Preview {
        self.archive.as_ref().unwrap_or(&self.shown)
    }

    /// The preview of the item asked for last.
    fn last(&self) -> &Preview {
        let next = self.incoming.as_ref().filter(|next| !next.is_inside);
        next.map_or_else(|| self.own(), |next| &next.preview)
    }

    /// Where the item asked for last is in the list Quick Look goes through.
    pub(super) fn set_position(&self, position: Option<Position>, cx: &mut App) {
        let view = self.last().view.clone();
        view.update(cx, |view, cx| view.set_position(position, cx));
    }

    /// Shows `entry` next, once its preview is ready.
    pub(super) fn show(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_showing(entry, cx) {
            // The pane rested while Quick Look went on in the archive.
            self.follow(window, cx);
            return;
        }
        // Whatever was on its way isn't wanted any more.
        let holding = self.incoming.take().is_some();
        self.settling = None;
        cx.notify();
        if self.own().is_of(entry, cx) || self.own().renew(entry, window, cx) {
            self.hold.hold(None);
            self.follow(window, cx);
            return;
        }
        let preview = Preview::new(entry, self.place, window, cx);
        self.expect(preview, false, holding, window, cx);
    }

    /// Has `preview` take the place of the one on screen once it is ready: that of the next item, or, when it
    /// `is_inside`, of a file in the archive. When another one was on its way, that one's wait is still `holding`.
    fn expect(
        &mut self,
        preview: Preview,
        is_inside: bool,
        holding: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.place == Place::QuickLook {
            preview.view.update(cx, |view, cx| {
                view.set_maximized(self.maximized, cx);
                view.announce();
            });
        }
        self.incoming = Some(Incoming {
            is_inside,
            size: None,
            _ready: cx.observe_in(&preview.view, window, |this, view, window, cx| {
                if view.read(cx).can_show(cx) {
                    this.hand_over(window, cx);
                }
            }),
            preview,
        });
        if self
            .incoming
            .as_ref()
            .is_some_and(|next| next.preview.view.read(cx).can_show(cx))
        {
            self.hand_over(window, cx);
        } else if !holding {
            self.hold.hold(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(HOLD).await;
                this.update_in(cx, Self::hand_over).ok();
            }));
        }
    }

    /// The next preview takes the place of the one on screen, which is let go of with all it held: all but an
    /// archive's, when the next one is of a file in it.
    fn hand_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hold.hold(None);
        let Some(next) = self.incoming.take() else {
            return;
        };
        let before = std::mem::replace(&mut self.shown, next.preview);
        if !next.is_inside {
            self.archive = None;
        } else if self.archive.is_none() {
            before.view.update(cx, |view, cx| view.set_behind(true, window, cx));
            self.archive = Some(before);
        }
        cx.notify();
        self.follow(window, cx);
    }

    /// Shows what the walk through the archive came to: a file, or the archive's own preview with the list.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The pane rests while Quick Look is over it.
        let rests = self.place == Place::Pane && explorer::explorer(cx).read(cx).quick_look();
        if rests || self.incoming.as_ref().is_some_and(|next| !next.is_inside) {
            return;
        }
        let Some(walk) = self.own().walk.clone() else {
            return;
        };
        let Some(file) = walk.read(cx).file().cloned() else {
            self.come_back(window, cx);
            return;
        };
        if self.incoming.as_ref().is_some_and(|next| next.preview.is_of(&file, cx)) {
            return;
        }
        if self.archive.is_some() && self.shown.is_of(&file, cx) {
            self.stop_going(cx);
            return;
        }
        // A held key goes past files that nobody sees.
        let now = cx.background_executor().now();
        let since = self.followed_at.map(|at| now.saturating_duration_since(at));
        let wait = since.map_or(Duration::ZERO, |since| SETTLE.saturating_sub(since));
        if !wait.is_zero() {
            if self.settling.is_none() {
                self.settling = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    this.update_in(cx, |this, window, cx| {
                        this.settling = None;
                        this.follow(window, cx);
                    })
                    .ok();
                }));
            }
            return;
        }
        self.followed_at = Some(now);
        let holding = self.incoming.take().is_some();
        let preview = Preview::inside(&file, walk, self.place, window, cx);
        self.expect(preview, true, holding, window, cx);
    }

    /// The archive's own preview is on screen again, as it was left.
    fn come_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_going(cx);
        if let Some(archive) = self.archive.take() {
            archive.view.update(cx, |view, cx| view.set_behind(false, window, cx));
            self.shown = archive;
            cx.notify();
        }
    }

    /// The file on its way isn't wanted any more.
    fn stop_going(&mut self, cx: &mut Context<Self>) {
        self.settling = None;
        self.hold.hold(None);
        if self.incoming.take().is_some() {
            cx.notify();
        }
    }

    /// What is on screen of the archive that the item is: a file or a folder in it. None for the archive itself, and
    /// for an item that isn't gone through.
    pub(super) fn inside(&self, cx: &App) -> Option<PathBuf> {
        let view = self.shown.view.read(cx);
        if view.is_inside() {
            return Some(view.entry().path.clone());
        }
        let walk = self.shown.walk.as_ref().filter(|_| view.body() == Body::Archive);
        let walk = walk?.read(cx);
        (!walk.is_at_top()).then(|| walk.place().to_path_buf())
    }

    /// Goes from a file in an archive to the one that `step` leads to there. Returns false when what is on screen isn't
    /// one.
    pub(super) fn step(&self, step: Step, cx: &mut App) -> bool {
        let walk = self.last().walk.clone();
        let Some(walk) = walk.filter(|walk| walk.read(cx).file().is_some()) else {
            return false;
        };
        walk.update(cx, |walk, cx| walk.step(step, cx));
        true
    }

    /// Goes a step back in an archive. Returns false at its top, and for what isn't gone through.
    pub(super) fn go_back(&self, window: &mut Window, cx: &mut App) -> bool {
        let is_walked = self.archive.is_some() || self.shown.view.read(cx).body() == Body::Archive;
        let walk = self.last().walk.clone().filter(|_| is_walked);
        walk.is_some_and(|walk| walk::back(&walk, self.place, window, cx))
    }

    /// Quick Look closed: what it was opened on in the archive's list is no longer on screen here either.
    pub(super) fn end_peek(&self, cx: &mut App) {
        if let Some(walk) = &self.own().walk {
            walk.update(cx, Walk::end_peek);
        }
    }

    /// What plays in it pauses: Quick Look opened over it, or the window goes to the tray.
    pub(super) fn suspend(&self, cx: &mut App) {
        let view = self.shown.view.clone();
        view.update(cx, |view, cx| view.suspend(cx));
    }

    /// Quick Look was maximized, or put back to its size: the header's button says what it does next.
    pub(super) fn set_maximized(&mut self, maximized: bool, cx: &mut Context<Self>) {
        self.maximized = maximized;
        let next = self.incoming.as_ref().map(|next| &next.preview);
        for preview in std::iter::once(&self.shown).chain(&self.archive).chain(next) {
            preview.view.update(cx, |view, cx| view.set_maximized(maximized, cx));
        }
    }
}

impl Render for Handover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A picture on its way is drawn unseen, under the preview before it, so its place is measured and the picture is
        // there on the frame it takes over. The mouse doesn't reach it there. Others wait undrawn: Windows' previewers
        // would show themselves.
        let size = self.incoming.as_ref().and_then(|next| next.size);
        let unseen = self.unseen(cx).map(|view| {
            let place = div().absolute().opacity(0.).child(view.clone());
            match size {
                Some(size) => place.w(size.width).h(size.height),
                None => place.size_full(),
            }
        });
        let shown = div()
            .size_full()
            .when(unseen.is_some(), InteractiveElement::occlude)
            .child(self.shown.view.clone());
        div().relative().size_full().min_w_0().children(unseen).child(shown)
    }
}
