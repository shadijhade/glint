//! A file Glint can't show itself, as Windows' own previewer for its type shows it: Word, Excel and PowerPoint
//! documents, fonts… (with `platform::preview_host` behind it).
//!
//! The handler draws into an owned pop-up window kept over this box (GPUI's own window is a DirectComposition
//! window, where child windows are invisible). The host shows one preview at a time, and Quick Look's wins over the
//! pane's.

use super::cover::is_covered;
use super::find::{FindCommand, FindStatus, Searched};
use super::frame::Place;
use super::previewer::{AnyPreviewer, Previewer};
use super::sources::{Native, UnblockFn, sources};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::platform::preview_host::{Event, Options, Token};
use crate::{state, t, theme};
use glint_model::entries::FileEntry;
use gpui_kit::{Bounds, FutureExt as _, Subscription, Task, canvas};
use std::cell::Cell;
use std::path::PathBuf;
use std::time::Duration;

/// A box smaller than this isn't worth a preview (`r.width < 8`).
const TOO_SMALL: f32 = 8.;
/// How long the host has to answer. It stops a previewer that hangs itself, so this is for a disk that doesn't answer.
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
    pub paths: Vec<String>,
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
pub fn unblocked(paths: &[String], cx: &mut App) {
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
    /// No previewer, with why (empty when the type simply has none).
    Unavailable(SharedString),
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

/// Windows' previewer for one file, over a box, with `fallback` underneath.
pub struct ShellHost {
    path: PathBuf,
    place: Place,
    quiet: bool,
    fallback: AnyPreviewer,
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
    _subscriptions: [Subscription; 2],
}

impl ShellHost {
    /// A host for `entry` in `place`. `fallback` is drawn in the box until the previewer covers it, and instead of it
    /// when there is none. `quiet` leaves the host's reason unsaid.
    pub fn new(entry: &FileEntry, place: Place, quiet: bool, fallback: AnyPreviewer, cx: &mut Context<Self>) -> Self {
        if place == Place::QuickLook {
            QUICK_LOOKS.set(QUICK_LOOKS.get() + 1);
        }
        let sources = sources(cx);
        let unblocks = unblocks(cx);
        let unblocked = cx.subscribe(&unblocks, |this, _, event: &Unblocked, cx| {
            this.unblocked(&event.paths, cx);
        });
        let followed = fallback.notifies(cx);
        ShellHost {
            path: entry.path.clone(),
            place,
            quiet,
            fallback,
            native: sources.native,
            unblock: sources.unblock,
            state: State::Waiting,
            hidden: false,
            options: None,
            taken: 0,
            bounds: Cell::new(None),
            events: Keep::default(),
            _subscriptions: [unblocked, followed],
        }
    }

    /// What is under Windows' previewer, where it can be seen.
    fn seen(&self) -> Option<&AnyPreviewer> {
        (!matches!(self.state, State::Ready(_))).then_some(&self.fallback)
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
            Event::Unavailable { reason } => State::Unavailable(reason),
            Event::Downloaded => State::Downloaded,
            Event::Released => State::Released,
            Event::Returned => State::Waiting,
        };
        cx.notify();
    }

    /// The preview `token` doesn't come, for `reason`. One that Quick Look took is asked for again once Quick Look is
    /// gone ([`Self::follow`]).
    fn lost(&mut self, token: Token, reason: SharedString, cx: &mut Context<Self>) {
        if self.state == State::Starting(token) && !self.overtaken() {
            (self.native.unload)(token);
            self.state = State::Unavailable(reason);
            cx.notify();
        }
    }

    /// Asks for the preview again on the next frame when this file was refused for its mark and is in `paths`.
    fn unblocked(&mut self, paths: &[String], cx: &mut Context<Self>) {
        if self.state == State::Downloaded
            && paths
                .iter()
                .any(|path| self.path.as_os_str().eq_ignore_ascii_case(path))
        {
            self.state = State::Waiting;
            cx.notify();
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
        let Ok((token, events)) = (self.native.show)(window, Some(bounds), &self.path, options) else {
            // The window has no handle (a headless one): there is no previewer, and nothing to say.
            self.state = State::Unavailable(SharedString::default());
            return;
        };
        self.state = State::Starting(token);
        self.events.hold(cx.spawn(async move |this, cx| {
            let answer = events.recv().with_timeout(PATIENCE, cx.background_executor()).await;
            let Ok(mut next) = answer else {
                let reason = t!("This kind of file's previewer stopped responding. Open it to see it.");
                this.update(cx, |this, cx| this.lost(token, reason, cx)).ok();
                return;
            };
            while let Ok(event) = next {
                if this.update(cx, |this, cx| this.on_event(token, event, cx)).is_err() {
                    return;
                }
                next = events.recv().await;
            }
            this.update(cx, |this, cx| this.lost(token, SharedString::default(), cx))
                .ok();
        }));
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
            if let Some(token) = self.state.token()
                && !self.hidden
            {
                self.hidden = true;
                (self.native.hide)(token);
            }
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

    /// Why there is no preview, under the icon. A file refused for its mark has Unblock beside the words, or under
    /// them when the pane is too narrow for both.
    fn note(&self, reason: SharedString, unblock: bool, t: &theme::Tokens) -> impl IntoElement {
        // At least 12 rem for the words, so in a narrow pane the button wraps under them rather than squeezing
        // them to two or three words a line.
        let words = div()
            .id("preview-shell-note")
            .role(Role::Status)
            .aria_label(reason.clone())
            .test_support()
            .flex_1()
            .min_w(space(48.))
            .text_center()
            .child(reason);
        let button = unblock.then(|| {
            let (path, unblock) = (self.path.clone(), self.unblock.clone());
            Button::new(format!("{}-unblock", self.place.prefix()))
                .outline()
                .small()
                .icon(IconName::LockOpen)
                .label(t!("Unblock"))
                .accessibility_label(t!("Unblock"))
                .on_click(move |_, _, cx| unblock(&path, cx))
        });
        row_start()
            .w_full()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap(space(3.))
            .px(space(6.))
            .pb(space(6.))
            .text_size(theme::size::SM)
            .text_color(t.muted_foreground)
            .child(words)
            .children(button)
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
        let t = theme::tokens(cx).clone();
        let this = cx.entity();
        let measure = canvas(
            move |bounds, window, cx| {
                this.update(cx, |this, cx| this.follow(bounds, window, cx));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let note: Option<(SharedString, bool)> = match &self.state {
            _ if self.quiet => None,
            State::Unavailable(reason) if !reason.is_empty() => Some((reason.clone(), false)),
            State::Downloaded => Some((
                t!("Downloaded from the internet: like File Explorer, Glint doesn't preview these. Open it to see it."),
                true,
            )),
            _ => None,
        };
        col()
            .id("preview-shell")
            .relative()
            .size_full()
            .child(measure)
            .child(div().flex_1().min_h_0().child(self.fallback.view()))
            .children(note.map(|(reason, unblock)| self.note(reason, unblock, &t)))
    }
}
