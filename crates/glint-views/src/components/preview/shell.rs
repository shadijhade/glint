//! A file Glint can't show itself, as Windows' own previewer for its type shows it: Word, Excel and PowerPoint
//! documents, fonts… (with `platform::preview_host` behind it).
//!
//! The handler draws into an owned pop-up window kept over this box (GPUI's own window is a DirectComposition
//! window, where child windows are invisible). The host shows one preview at a time, and Quick Look's wins over the
//! pane's.

use super::cover::{Covered, covers, is_covered};
use super::find::{FindCommand, FindStatus, Searched};
use super::frame::Place;
use super::previewer::{AnyPreviewer, Previewer};
use super::sources::{Native, UnblockFn, sources};
use super::states::{Middle, Waiting, before_waiting, big_icon};
use super::trouble::{Told, Trouble, cant_show, no_preview};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::platform::preview_host::{Event, Lost, Options, Reason, Token};
use crate::{state, t, theme};
use glint_model::entries::FileEntry;
use gpui_kit::{Bounds, FutureExt as _, Subscription, Task, canvas};
use std::cell::Cell;
use std::path::PathBuf;
use std::time::Duration;

/// A box smaller than this isn't worth a preview (`r.width < 8`).
const TOO_SMALL: f32 = 8.;
/// How long the host has to answer. It stops a previewer that hangs itself, so this is for one whose program doesn't
/// start, and for a disk that doesn't answer.
pub(super) const PATIENCE: Duration = Duration::from_secs(30);

thread_local! {
    /// Raised whenever Quick Look takes the host: a pane preview shown before must be shown again.
    static TAKEN: Cell<u64> = const { Cell::new(0) };
    /// How many Quick Look hosts are alive (one at most, but one that is closing counts until it is gone).
    static QUICK_LOOKS: Cell<usize> = const { Cell::new(0) };
}

/// Emitted by [`unblocks`] after the workspace tried to take Windows' "downloaded from the internet" mark off
/// files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unblocked {
    pub paths: Vec<PathBuf>,
}

/// The emitter of [`Unblocked`]. Every [`ShellHost`] subscribes to it, so a preview refused for the mark is asked
/// for again.
pub struct Unblocks;

impl EventEmitter<Unblocked> for Unblocks {}

struct SharedUnblocks(Entity<Unblocks>);

impl Global for SharedUnblocks {}

/// The shared [`Unblocks`].
pub fn unblocks(cx: &mut App) -> Entity<Unblocks> {
    if let Some(shared) = cx.try_global::<SharedUnblocks>() {
        return shared.0.clone();
    }
    let unblocks = cx.new(|_| Unblocks);
    cx.set_global(SharedUnblocks(unblocks.clone()));
    unblocks
}

/// Tells every [`ShellHost`] that the workspace tried to take Windows' "downloaded from the internet" mark off
/// `paths` (`MenuEvent::Unblock`). A preview refused for the mark is asked for again, and a file that still has it
/// is refused again.
pub fn unblocked(paths: &[PathBuf], cx: &mut App) {
    let paths = paths.to_vec();
    unblocks(cx).update(cx, |_, cx| cx.emit(Unblocked { paths }));
}

/// How the host stands for this preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// To be asked for, once the box has a place and nothing is over it.
    Waiting,
    /// Asked for.
    Starting(Token),
    /// On screen.
    Ready(Token),
    /// No preview, and why.
    Unavailable(Reason),
    /// No previewer while Windows marks the file as downloaded from the internet.
    Downloaded,
    /// Glint let the file go for a rename, move or delete.
    Released,
}

impl State {
    /// The preview as the host knows it, while it has one for this view.
    fn token(&self) -> Option<Token> {
        match self {
            State::Starting(token) | State::Ready(token) => Some(*token),
            State::Waiting | State::Unavailable(_) | State::Downloaded | State::Released => None,
        }
    }
}

/// What is in the box while Windows' previewer isn't over it.
enum Under {
    /// The file's bytes. They are something to see, so why there is no more than that goes unsaid.
    Bytes(AnyPreviewer),
    /// The file's kind, with this spinner from when its previewer was asked for until it is there, and why there is no
    /// preview once that is known.
    Kind(Option<Entity<Waiting>>),
}

/// Windows' previewer for one file, over a box.
pub struct ShellHost {
    entry: FileEntry,
    place: Place,
    under: Under,
    native: Native,
    unblock: UnblockFn,
    state: State,
    /// Hidden now for a dialog or menu.
    hidden: bool,
    /// What this preview was asked for with.
    options: Option<Options>,
    /// [`TAKEN`] when it was asked for.
    taken: u64,
    /// The box, as drawn last.
    bounds: Cell<Option<Bounds<Pixels>>>,
    events: Keep<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ShellHost {
    /// A host for `entry` in `place`. Where Windows' previewer isn't there, the box has the file's `bytes`, or its kind
    /// and why.
    pub fn new(entry: &FileEntry, place: Place, bytes: Option<AnyPreviewer>, cx: &mut Context<Self>) -> Self {
        if place == Place::QuickLook {
            QUICK_LOOKS.set(QUICK_LOOKS.get() + 1);
        }
        let sources = sources(cx);
        let unblocks = unblocks(cx);
        let unblocked = cx.subscribe(&unblocks, |this, _, event: &Unblocked, cx| {
            this.unblocked(&event.paths, cx);
        });
        let covers = covers(cx);
        let covered = cx.subscribe(&covers, |this, _, _: &Covered, _| this.hide());
        let followed = bytes.as_ref().map(|bytes| bytes.notifies(cx));
        ShellHost {
            entry: entry.clone(),
            place,
            under: bytes.map_or(Under::Kind(None), Under::Bytes),
            native: sources.native,
            unblock: sources.unblock,
            state: State::Waiting,
            hidden: false,
            options: None,
            taken: 0,
            bounds: Cell::new(None),
            events: Keep::default(),
            _subscriptions: [unblocked, covered].into_iter().chain(followed).collect(),
        }
    }

    /// The bytes, while they can be seen.
    fn seen(&self) -> Option<&AnyPreviewer> {
        match &self.under {
            Under::Bytes(bytes) if !matches!(self.state, State::Ready(_)) => Some(bytes),
            Under::Bytes(_) | Under::Kind(_) => None,
        }
    }

    /// How the host stands.
    #[cfg(test)]
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Where the box was drawn last, in the window.
    #[cfg(test)]
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.bounds.get()
    }

    /// Whether Quick Look took the host since this preview was asked for.
    fn overtaken(&self) -> bool {
        self.place == Place::Pane && self.taken != TAKEN.get()
    }

    /// The host says `event` of the preview `token`.
    fn on_event(&mut self, token: Token, event: Event, cx: &mut Context<Self>) {
        self.state = match event {
            Event::Ready => State::Ready(token),
            Event::Unavailable(reason) => State::Unavailable(reason),
            Event::Downloaded => State::Downloaded,
            Event::Released => State::Released,
            Event::Returned => State::Waiting,
        };
        cx.notify();
    }

    /// The preview `token` doesn't come, as its previewer or the host itself is `lost`. One that Quick Look took is asked
    /// for again once Quick Look is gone ([`Self::follow`]).
    fn given_up(&mut self, token: Token, lost: Lost, cx: &mut Context<Self>) {
        if self.state != State::Starting(token) {
            return;
        }
        self.state = if self.overtaken() {
            State::Waiting
        } else {
            (self.native.unload)(token);
            State::Unavailable(Reason::Stopped(lost))
        };
        cx.notify();
    }

    /// Has the preview asked for on the next frame, as if it never was.
    fn again(&mut self, cx: &mut Context<Self>) {
        self.state = State::Waiting;
        cx.notify();
    }

    /// Asks for the preview again on the next frame when this file was refused for its mark and is in `paths`.
    fn unblocked(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.state == State::Downloaded
            && paths
                .iter()
                .any(|path| self.entry.path.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
        {
            self.again(cx);
        }
    }

    /// Asks the host for the previewer over `bounds`, in place of the one it had for this view.
    fn ask(&mut self, bounds: Bounds<Pixels>, options: Options, window: &mut Window, cx: &mut Context<Self>) {
        if self.place == Place::QuickLook {
            TAKEN.set(TAKEN.get().wrapping_add(1));
        }
        self.taken = TAKEN.get();
        self.options = Some(options);
        self.hidden = false;
        let Ok((token, events)) = (self.native.show)(window, Some(bounds), &self.entry.path, options) else {
            // The window has no handle (a headless one), so nothing can be drawn over it.
            self.state = State::Unavailable(Reason::NoPreviewer);
            return;
        };
        self.state = State::Starting(token);
        if let Under::Kind(waiting) = &mut self.under {
            *waiting = Some(cx.new(|cx| Waiting::new(&self.entry, None, cx)));
            // This frame was drawn before that, and the window may ask for no other until the previewer is there.
            window.request_animation_frame();
        }
        self.events.hold(cx.spawn(async move |this, cx| {
            let answer = events.recv().with_timeout(PATIENCE, cx.background_executor()).await;
            let Ok(mut next) = answer else {
                this.update(cx, |this, cx| this.given_up(token, Lost::Hung, cx)).ok();
                return;
            };
            while let Ok(event) = next {
                if this.update(cx, |this, cx| this.on_event(token, event, cx)).is_err() {
                    return;
                }
                next = events.recv().await;
            }
            this.update(cx, |this, cx| this.given_up(token, Lost::Ended, cx)).ok();
        }));
    }

    /// Hides the previewer, if it is there, until the box is drawn with nothing over it.
    fn hide(&mut self) {
        if let Some(token) = self.state.token()
            && !self.hidden
        {
            self.hidden = true;
            (self.native.hide)(token);
        }
    }

    /// Follows the box: asks for the previewer once it has a place, then keeps it there, and hides it while something is
    /// over it. A previewer asked for with other options, such as in the other theme, is asked for again.
    fn follow(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.bounds.set(Some(bounds));
        let options = Options {
            dark: theme::tokens(cx).dark,
            allowed: state::settings(cx).preview.windows_previewers,
        };
        let current = self.options == Some(options);
        match self.state {
            State::Released => return,
            State::Unavailable(_) | State::Downloaded if current => return,
            _ => {}
        }
        let small = f32::from(bounds.size.width) < TOO_SMALL || f32::from(bounds.size.height) < TOO_SMALL;
        // Quick Look is a dialog, so the pane's preview is covered while it is open; Quick Look's own is not.
        let covered = small || is_covered() || (self.place == Place::Pane && window.has_active_dialog(cx));
        if covered {
            self.hide();
            return;
        }
        let Some(token) = self.state.token().filter(|_| current && !self.overtaken()) else {
            // Quick Look's goes first, which it may do some frames after Quick Look was closed.
            if self.place == Place::Pane && QUICK_LOOKS.get() > 0 {
                window.request_animation_frame();
            } else {
                self.ask(bounds, options, window, cx);
            }
            return;
        };
        (self.native.set_rect)(token, bounds);
        if self.hidden {
            self.hidden = false;
            (self.native.reveal)(token);
        }
    }

    /// The kind's card, `waiting` while the previewer starts, and with why there is no preview when there is none.
    fn card(&self, waiting: Option<&Entity<Waiting>>, cx: &Context<Self>) -> AnyElement {
        if let (State::Starting(_), Some(waiting)) = (&self.state, waiting) {
            return waiting.clone().into_any_element();
        }
        let entry = &self.entry;
        let card = match &self.state {
            State::Waiting | State::Starting(_) => before_waiting(entry, cx),
            State::Ready(_) | State::Released => big_icon(entry, cx),
            State::Downloaded => cant_show(entry, Told::new(&downloaded()).child(self.unblock_button()), cx),
            State::Unavailable(reason) => match reason {
                Reason::NoPreviewer => no_preview(entry, t!("There is no preview for this type of file."), cx),
                Reason::Off(why) => no_preview(entry, why.clone(), cx),
                Reason::Stopped(lost) => self.failed(&stopped(*lost), cx),
                Reason::Failed { why, error } => self.failed(&Trouble::new(why.clone()).passing().with_raw(error), cx),
            },
        };
        card.into_any_element()
    }

    /// The card of a preview that failed, with another try where that may help.
    fn failed(&self, trouble: &Trouble, cx: &Context<Self>) -> Middle {
        let told = Told::new(trouble).or_again(cx.listener(|this, _, _, cx| this.again(cx)));
        cant_show(&self.entry, told, cx)
    }

    /// Takes the mark of a download off the file.
    fn unblock_button(&self) -> Button {
        let (path, unblock) = (self.entry.path.clone(), self.unblock.clone());
        Button::new(format!("{}-unblock", self.place.prefix()))
            .outline()
            .small()
            .icon(IconName::LockOpen)
            .label(t!("Unblock"))
            .accessibility_label(t!("Unblock"))
            .on_click(move |_, _, cx| unblock(&path, cx))
    }
}

/// A file that Windows marked as downloaded from the internet.
fn downloaded() -> Trouble {
    Trouble::new(t!(
        "Downloaded from the internet: like File Explorer, Glint doesn't preview these. Open it to see it."
    ))
}

/// A file whose previewer answers no more. Only one that hung isn't tried again.
fn stopped(lost: Lost) -> Trouble {
    let trouble = Trouble::new(t!(
        "This kind of file's previewer stopped responding. Open it to see it."
    ));
    match lost {
        Lost::Hung => trouble,
        Lost::Ended => trouble.passing(),
    }
}

impl Drop for ShellHost {
    fn drop(&mut self) {
        if let Some(token) = self.state.token() {
            (self.native.unload)(token);
        }
        if self.place == Place::QuickLook {
            QUICK_LOOKS.set(QUICK_LOOKS.get() - 1);
        }
    }
}

impl Previewer for ShellHost {
    fn is_ready(&self, cx: &App) -> bool {
        self.seen().is_none_or(|under| under.is_ready(cx))
    }

    fn is_native(&self, _: &App) -> bool {
        true
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        self.seen().is_some_and(|under| under.page(page, cx))
    }

    fn searched(&self, cx: &App) -> Option<Searched> {
        self.seen()?.searched(cx)
    }

    fn find_with(&mut self, command: FindCommand, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(under) = self.seen() {
            under.find_with(command, window, cx);
        }
    }

    fn find_status(&self, cx: &App) -> Option<FindStatus> {
        self.seen()?.find_status(cx)
    }
}

impl Render for ShellHost {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let measure = canvas(
            move |bounds, window, cx| {
                this.update(cx, |this, cx| this.follow(bounds, window, cx));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let under = match &self.under {
            Under::Bytes(bytes) => bytes.view().into_any_element(),
            Under::Kind(waiting) => self.card(waiting.as_ref(), cx),
        };
        div()
            .id("preview-shell")
            .relative()
            .size_full()
            .child(measure)
            .child(under)
    }
}
