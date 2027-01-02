//! The box that shows one item large over the window, in a dialog of the kit's dialog layer: Quick Look's, and Time
//! Machine's for a file as it was.
//!
//! Its keys (the `QuickLook` ones of [`crate::actions`]) are its own only while the box itself has the keyboard, as it
//! has when it opens. In a view or a text box inside it a key is what it is there: the arrows move in a tree or in the
//! text, and a space is typed. Escape hands the keyboard back to the box, clearing the text box it leaves; from the box
//! itself it closes it.
//!
//! A plugin's page has the keyboard after a press anywhere on it, and that is no wish to stay on the file. So the arrows,
//! Home and End go through the list from there too, where nothing on the page has a use for them
//! ([`EntryView::passes_on`]).
//!
//! Space closes the box as it is let go of. The Space that opened the box does so too, unless it was a quick tap: held,
//! it shows the item for only as long. So do the keys that a person gave Quick Look in its place or beside it.
//!
//! Quick Look's goes through a list. Its owner says where in it the item is ([`Look::set_position`]), and hears which
//! item is asked for next and what is to be done to the one shown ([`LookEvent`]). Time Machine listens to neither: its
//! item is a copy of a file as it was. While a file in an archive is on screen, that the archive's preview went to, the
//! box goes through the files beside it there, and Backspace leads back to them.
//!
//! A recording has little to show, and its list is what one goes on with while it plays: the box is a card over the
//! list then, no higher than what is in it, and what is around it isn't dimmed. A picture and a video have the box in
//! their own shape.
//!
//! The box is dragged by its header, and by a picture or a video in it that has no other use for the press
//! ([`EntryEvent::Hold`]). It stays where it was put until it closes. `look/place.rs` says where it is.
//!
//! Quick Look's can have a window to itself instead of the dialog (`quick_look/window.rs`). It fills that
//! then, and is moved and maximized as the window is.

mod place;
mod shape;

use super::choose::Body;
use super::frame::{EntryEvent, EntryView, HEADER, Place, Position, header_action};
use super::handover::Handover;
use super::picture::ahead;
use super::player::{Kind, SEEK_SMALL};
use super::toolbar::ZoomCommand;
use crate::components::moved::following;
use crate::kit::DialogView;
use crate::kit::prelude::*;
use crate::{actions, core_bridge, i18n, shortcuts, t, theme};
use glint_model::entries::FileEntry;
use glint_win::window::{Hwnd, Show};
use gpui_kit::{Action, CursorStyle};
use place::{Laid, Placement};
pub(super) use shape::Shape;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The width of the buttons to the items beside this one, over the start of the header, as [`space`] counts.
pub(super) const STEPS: f32 = 16.;

/// A Space that opened the box and is down for this long is held, and no tap. Its repeats don't tell: another key ends them,
/// and right after a tap the next key may be down before Space is up.
const PEEK: Duration = Duration::from_millis(600);

/// The press that closes the box, as its key is let go of.
struct Press {
    /// None for the one that opened the box, which didn't hear it.
    key: Option<String>,
    /// From when on it closes the box (the executor's clock).
    from: Instant,
}

impl Press {
    /// Whether `key` is let go of at its end.
    fn is_of(&self, key: &str) -> bool {
        match &self.key {
            Some(pressed) => pressed == key,
            None => {
                key == "space"
                    || shortcuts::keys_of(&actions::QuickLook)
                        .iter()
                        .any(|keys| keys.key == key)
            }
        }
    }
}

/// Whether `keys` close the box, as they open it.
pub(super) fn closes(keys: &Keystroke) -> bool {
    keys.key == "space" && !keys.modifiers.modified() || shortcuts::runs(keys, &actions::QuickLook)
}

/// Whether `keys` copy what they are pressed on.
pub(super) fn copies(keys: &Keystroke) -> bool {
    LookEvent::of(keys) == Some(LookEvent::Copy)
}

/// Whether `keys` delete what they are pressed on.
pub(super) fn deletes(keys: &Keystroke) -> bool {
    LookEvent::of(keys) == Some(LookEvent::Delete)
}

/// Which item of the list a key or a button of the box's asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Previous,
    Next,
    First,
    Last,
}

impl Step {
    /// The one that `keys` ask for. An arrow to the side points the way the text runs: the next item is on the left in
    /// Arabic.
    pub(super) fn of(keys: &Keystroke) -> Option<Self> {
        if keys.modifiers.modified() {
            return None;
        }
        let (before, after) = if i18n::is_rtl() {
            ("right", "left")
        } else {
            ("left", "right")
        };
        Some(match keys.key.as_str() {
            "up" => Step::Previous,
            "down" => Step::Next,
            "home" => Step::First,
            "end" => Step::Last,
            key if key == before => Step::Previous,
            key if key == after => Step::Next,
            _ => return None,
        })
    }

    /// The row it leads to from `position`. None before the first one, and one that isn't there after the last.
    #[must_use]
    pub(super) fn from(self, position: Position) -> Option<usize> {
        match self {
            Step::Previous => position.at.checked_sub(1),
            Step::Next => Some(position.at + 1),
            Step::First => Some(0),
            Step::Last => position.of.checked_sub(1),
        }
    }
}

/// What a [`Look`] tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookEvent {
    /// Another item of the list is asked for, if there is a list.
    Step(Step),
    /// The item is to go to the Recycle Bin.
    Delete,
    /// The item is to get the label at this place, or to lose it. None takes off whichever it has.
    Label(Option<usize>),
    /// The item is to be copied, as nothing in its preview is selected.
    Copy,
    /// The last of these changes is to be taken back.
    Undo,
    /// It was closed, with a key or its button.
    Closed,
}

impl EventEmitter<LookEvent> for Look {}

impl LookEvent {
    /// What `keystroke` asks to be done to the item: what it does to one in the files. These keys aren't bound in the box
    /// too, where Delete, Ctrl+C and Ctrl+Z would be taken from the text boxes.
    fn of(keystroke: &Keystroke) -> Option<Self> {
        let action = shortcuts::in_files(keystroke)?;
        let action = action.as_any();
        if action.is::<actions::Delete>() {
            Some(Self::Delete)
        } else if action.is::<actions::Copy>() {
            Some(Self::Copy)
        } else if action.is::<actions::Undo>() {
            Some(Self::Undo)
        } else if action.is::<actions::ClearLabel>() {
            Some(Self::Label(None))
        } else {
            let label = action.downcast_ref::<actions::LabelSelection>()?;
            Some(Self::Label(Some(label.index)))
        }
    }
}

/// What the box is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Home {
    /// The dialog layer of a window with other things in it.
    Dialog,
    /// A window of its own. Only a test's has no handle.
    Own(Option<Hwnd>),
}

/// One item's preview, large.
pub struct Look {
    id: &'static str,
    home: Home,
    preview: Entity<Handover>,
    /// Where the item is in the list the box goes through, if it goes through one.
    position: Option<Position>,
    focus: FocusHandle,
    /// The keyboard's place on the buttons to the items before and after.
    previous: FocusHandle,
    next: FocusHandle,
    maximized: bool,
    /// Where it is in the window, and how large.
    place: Placement,
    /// What closes the box. None for a Space that isn't the box's: one pressed in something inside it, or with Ctrl, Shift
    /// or Alt.
    closes: Option<Press>,
    _subscriptions: [Subscription; 4],
}

impl Look {
    /// The box over `entry`, its element's id `id`.
    pub fn new(id: &'static str, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // What had the keyboard in it is gone (another view of the file was picked, a password opened it): the box has
        // it again, or no key would do anything.
        let focus_lost = cx.on_focus_lost(window, |this, window, cx| {
            let left = window.focus_lost_restore_target(cx);
            if left.is_some_and(|left| this.focus.contains(&left, window)) {
                window.focus(&this.focus, cx);
            }
        });
        let preview = cx.new(|cx| Handover::new(entry, Place::QuickLook, window, cx));
        let header = cx.subscribe_in(
            &preview,
            window,
            |this, _, event: &EntryEvent, window, cx| match event {
                EntryEvent::Close => this.close(window, cx),
                EntryEvent::ToggleMaximize => this.toggle_maximize(cx),
                EntryEvent::Hold(at) => this.hold(*at),
                EntryEvent::InStrip => this.place.keep_strip(),
            },
        );
        // It went on in an archive.
        let went_on = cx.observe_in(&preview, window, |this, _, window, cx| {
            this.leave_dead_button(window, cx);
        });
        let resized = cx.observe_window_bounds(window, |this, window, cx| {
            this.place.forget();
            if this.is_alone() {
                this.set_maximized(window.is_maximized(), cx);
            }
        });
        cx.on_release(|_, _| ahead::let_go()).detach();
        Look {
            id,
            home: Home::Dialog,
            preview,
            position: None,
            focus: cx.focus_handle(),
            previous: cx.focus_handle().tab_stop(true),
            next: cx.focus_handle().tab_stop(true),
            maximized: false,
            place: Placement::new(cx),
            closes: Some(Press {
                key: None,
                from: cx.background_executor().now() + PEEK,
            }),
            _subscriptions: [focus_lost, header, went_on, resized],
        }
    }

    /// Has `window` to itself from now on.
    pub(super) fn settle_in(&mut self, window: &Window) {
        self.home = Home::Own(core_bridge::hwnd_of(window));
    }

    /// Whether it has a window to itself.
    fn is_alone(&self) -> bool {
        matches!(self.home, Home::Own(_))
    }

    /// Takes the keyboard.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// The preview in it.
    pub fn view<'a>(&self, cx: &'a App) -> &'a Entity<EntryView> {
        self.preview.read(cx).view()
    }

    /// What is on screen of the archive that its item is, when that isn't the archive itself.
    #[must_use]
    pub fn inside(&self, cx: &App) -> Option<PathBuf> {
        self.preview.read(cx).inside(cx)
    }

    /// Whether `entry` is the item it was given last.
    #[must_use]
    pub fn is_showing(&self, entry: &FileEntry, cx: &App) -> bool {
        self.preview.read(cx).is_showing(entry, cx)
    }

    /// Whether its preview is all there.
    #[must_use]
    pub fn at_rest(&self, cx: &App) -> bool {
        self.preview.read(cx).at_rest(cx)
    }

    /// Whether it is maximized.
    #[cfg(test)]
    #[must_use]
    pub fn is_maximized(&self) -> bool {
        self.maximized
    }

    /// Whether it is a card over the list, for what it shows now.
    fn is_card(&self, cx: &App) -> bool {
        let view = self.view(cx).read(cx);
        !self.is_alone() && !self.maximized && view.body() == Body::Player(Kind::Audio) && !view.has_overlay()
    }

    /// Shows `entry` in place of the item before it, once its preview is ready.
    pub fn show(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.preview.update(cx, |preview, cx| preview.show(entry, window, cx));
    }

    /// Says where the item it was given last is in the list its owner goes through.
    pub fn set_position(&mut self, position: Option<Position>, window: &mut Window, cx: &mut Context<Self>) {
        // The item's preview may be new, and not know its place yet.
        self.preview
            .update(cx, |preview, cx| preview.set_position(position, cx));
        if self.position == position {
            return;
        }
        self.position = position;
        cx.notify();
        self.leave_dead_button(window, cx);
    }

    /// Where what is on screen is among those that the box goes through: the files beside it in its archive, or the
    /// items of its owner's list.
    fn among(&self, cx: &App) -> Option<Position> {
        let view = self.view(cx).read(cx);
        if view.is_inside() {
            view.position(cx)
        } else {
            self.position
        }
    }

    /// A button that has nowhere further to go hands the keyboard back, or the arrows would be dead there.
    fn leave_dead_button(&self, window: &mut Window, cx: &mut App) {
        if let Some(position) = self.among(cx)
            && ((position.is_first() && self.previous.is_focused(window))
                || (position.is_last() && self.next.is_focused(window)))
        {
            window.focus(&self.focus, cx);
        }
    }

    /// Another item is asked for: a file beside the one on screen in its archive, or one of the owner's list.
    fn go_on(&self, step: Step, cx: &mut Context<Self>) {
        if !self.preview.update(cx, |preview, cx| preview.step(step, cx)) {
            cx.emit(LookEvent::Step(step));
        }
    }

    fn toggle_maximize(&mut self, cx: &mut Context<Self>) {
        match self.home {
            Home::Dialog => self.set_maximized(!self.maximized, cx),
            // It hears of it once the window is ([`Look::new`]).
            Home::Own(window) => {
                let to = if self.maximized {
                    Show::Restored
                } else {
                    Show::Maximized
                };
                core_bridge::post_to_ui(move || window.into_iter().for_each(|window| window.show(to)));
            }
        }
    }

    fn set_maximized(&mut self, maximized: bool, cx: &mut Context<Self>) {
        if self.maximized == maximized {
            return;
        }
        self.maximized = maximized;
        self.place.forget();
        self.preview
            .update(cx, |preview, cx| preview.set_maximized(maximized, cx));
        cx.notify();
    }

    /// Closes the dialog. A window of its own is its owner's to close, who hears of it.
    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_alone() {
            window.close_dialog(cx);
        }
        cx.emit(LookEvent::Closed);
    }

    /// Opens the dialog `content` fills, which is `look` or the view that holds it, out of the place `from` names (the
    /// row or tile of what it shows).
    pub fn open<V: Render>(
        look: &Entity<Self>,
        content: Entity<V>,
        from: impl Fn(&Window, &App) -> Option<Bounds<Pixels>> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        DialogView::set(look, cx);
        let focus = look.read(cx).focus.clone();
        let look = look.clone();
        // It runs again whenever the window draws, so the box goes by what is shown in it then.
        window.open_dialog(cx, move |dialog, window, cx| {
            let Laid { size, foot, by } = look.update(cx, |look, cx| look.lay_out(window, cx));
            let dialog = match from(window, cx) {
                Some(from) => dialog.opens_from(from),
                None => dialog,
            };
            let content = content.clone();
            match foot {
                Some(foot) => dialog.stands_on(foot).dims(false).child(content),
                // What is in a dialog may be higher than the dialog, which scrolls then. Out of the flow the box is only as
                // high as that, and what it shows scrolls inside it.
                None => dialog
                    .h(size.height)
                    .centered()
                    .child(div().absolute().size_full().child(content)),
            }
            .w(size.width)
            .moved_by(by)
            .close_button(false)
            .p_0()
            // Escape and Enter are the box's, not the dialog layer's.
            .keyboard(false)
        });
        // The dialog layer takes the focus when it opens; the box takes it from there, so its keys arrive.
        window.defer(cx, move |window, cx| window.focus(&focus, cx));
    }
}

/// What plays in the open box pauses.
pub fn pause(cx: &mut App) {
    if let Some(look) = DialogView::<Look>::get(cx) {
        let preview = look.read(cx).preview.clone();
        preview.update(cx, |preview, cx| preview.suspend(cx));
    }
}

/// What a key of the box's does.
impl Look {
    /// Whether the keys are the box's: it has the keyboard itself, or a view that leaves them to it.
    fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.focus.is_focused(window) || self.view(cx).read(cx).leaves_keys(window, cx)
    }

    /// Does `act` while the keys are the box's. In a view or a text box inside it the key is that one's, and goes on to
    /// it.
    fn own<A: Action>(
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &A, window, cx| {
            if this.has_keys(window, cx) {
                act(this, window, cx);
            } else {
                cx.propagate();
            }
        })
    }

    /// Escape: takes the find bar away or else closes the box, or hands it the keyboard back. What it is taken from hears
    /// the key too, and clears a filter typed in it or closes.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // On a file in an archive the keys are the box's too.
        let on_file = self.view(cx).read(cx).is_on_file(window, cx);
        if !self.focus.is_focused(window) && !on_file {
            window.focus(&self.focus, cx);
            cx.propagate();
            return;
        }
        let view = self.view(cx).clone();
        if !view.update(cx, |view, cx| view.close_find(window, cx)) {
            self.close(window, cx);
        }
    }

    /// A key that asks for another item of the list.
    fn steps<A: Action>(step: Step, cx: &Context<Self>) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        Self::own(move |this, _, cx| this.step_by_key(step, cx), cx)
    }

    fn step_by_key(&mut self, step: Step, cx: &mut Context<Self>) {
        self.place.step(false);
        self.go_on(step, cx);
    }

    /// Enter: opens the item, as its button does.
    fn open_item(&mut self, cx: &mut Context<Self>) {
        let view = self.view(cx).clone();
        view.update(cx, |view, cx| view.open(cx));
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) {
        let view = self.view(cx).clone();
        view.update(cx, |view, cx| view.page(page, cx));
    }

    /// Ctrl and an arrow: on in what plays, or back, by as much as the arrows do in the player itself. Time goes to the
    /// left where text does. Where nothing plays the key goes on to what has the keyboard, as a plugin's picture that it
    /// moves aside.
    fn seek(&mut self, to_the_right: bool, cx: &mut Context<Self>) {
        let on = to_the_right != i18n::is_rtl();
        let view = self.view(cx).clone();
        let plays = view.update(cx, |view, cx| {
            view.seek_by(if on { SEEK_SMALL } else { -SEEK_SMALL }, cx)
        });
        if !plays {
            cx.propagate();
        }
    }

    /// Keys that nothing inside took. Those that a text box has a use for, such as Space and Delete, are the box's own;
    /// Page Down and Page Up scroll the preview from its buttons too, and the arrows, Home and End go on from a plugin's
    /// page.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let own = self.has_keys(window, cx);
        let closes = closes(&event.keystroke);
        if closes || event.keystroke.key == "space" {
            let closes = own && closes;
            // A repeat is no press of its own.
            if !event.is_held {
                self.closes = closes.then(|| Press {
                    key: Some(event.keystroke.key.clone()),
                    from: cx.background_executor().now(),
                });
            }
            if closes {
                cx.stop_propagation();
            }
            return;
        }
        // A view inside that has the keyboard takes Ctrl+C itself while something is selected in it.
        let asked = LookEvent::of(&event.keystroke).filter(|asked| own || *asked == LookEvent::Copy);
        if let Some(asked) = asked {
            let view = self.view(cx).clone();
            // One press is one change, however long the key is held.
            if !event.is_held {
                // What is selected in the preview is marked there after Escape too, and is what Ctrl+C is for then.
                let copies = asked == LookEvent::Copy;
                if !copies || !view.update(cx, |view, cx| view.copy_selected(window, cx)) {
                    cx.emit(asked);
                }
            }
            cx.stop_propagation();
            return;
        }
        if own && event.keystroke.key == "backspace" && !event.keystroke.modifiers.modified() {
            if self.preview.update(cx, |preview, cx| preview.go_back(window, cx)) {
                cx.stop_propagation();
            }
            return;
        }
        if own && !event.is_held && event.keystroke.key == "i" && !event.keystroke.modifiers.modified() {
            let view = self.view(cx).clone();
            if view.update(cx, EntryView::toggle_overlay) {
                cx.stop_propagation();
                return;
            }
        }
        if own && let Some(command) = ZoomCommand::of(&event.keystroke) {
            let view = self.view(cx).clone();
            if view.update(cx, |view, cx| view.zoom_with(command, cx)) {
                cx.stop_propagation();
            }
            return;
        }
        if let Some(step) = Step::of(&event.keystroke)
            && self.view(cx).read(cx).passes_on(&event.keystroke, window, cx)
        {
            self.step_by_key(step, cx);
            cx.stop_propagation();
            return;
        }
        if let Some(page) = Page::of(&event.keystroke) {
            self.page(page, cx);
            cx.stop_propagation();
        }
    }

    /// Space was let go of. The box closes now and not at the press, or the key's repeats would come to the list, which
    /// opens it again with each. No action is bound to Space here: an action isn't told that its key is held or let go of.
    fn on_key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let press = self.closes.take_if(|press| press.is_of(&event.keystroke.key));
        if press.is_some_and(|press| press.from <= cx.background_executor().now()) && self.has_keys(window, cx) {
            self.close(window, cx);
        }
    }
}

impl Look {
    /// The buttons to the items beside this one, over the start of the header, which leaves them the room. They are the
    /// box's own, so they stay under the pointer, with the keyboard on them, while one preview takes the place of
    /// another.
    fn step_buttons(&self, position: Position, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = |id, glyph, name, hint, step, focus: &FocusHandle| {
            header_action(Place::QuickLook.prefix(), id, glyph, name, hint)
                .track_focus(focus)
                .on_click(cx.listener(move |this, press: &ClickEvent, _, cx| {
                    let under_pointer = !press.is_keyboard() && !this.maximized && !this.is_card(cx);
                    this.place.step(under_pointer);
                    this.go_on(step, cx);
                }))
        };
        let previous = button(
            "previous",
            back_icon(),
            t!("Previous item"),
            // For translators: the arrow key that points as the button does: Right in a right-to-left language.
            t!("Previous item (Left)"),
            Step::Previous,
            &self.previous,
        );
        let next = button(
            "next",
            forward_icon(),
            t!("Next item"),
            // For translators: the arrow key that points as the button does: Left in a right-to-left language.
            t!("Next item (Right)"),
            Step::Next,
            &self.next,
        );
        row_start()
            .absolute()
            .top_0()
            .map(|row| if i18n::is_rtl() { row.right_0() } else { row.left_0() })
            .h(space(HEADER))
            .w(space(STEPS))
            .ps(1.)
            // A press on them is none on the header under them, which takes a double-click.
            .occlude()
            .child(previous.disabled(position.is_first()))
            .child(next.disabled(position.is_last()))
    }
}

impl Render for Look {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let alone = self.is_alone();
        if alone {
            self.fill(window, cx);
        }
        let t = theme::tokens(cx);
        let dragged = self.place.is_dragged().then_some(CursorStyle::Arrow);
        let name = self.view(cx).read(cx).entry().name.clone();
        let (left, right) = if i18n::is_rtl() {
            (Step::Next, Step::Previous)
        } else {
            (Step::Previous, Step::Next)
        };
        div()
            .id(self.id)
            .role(Role::Dialog)
            .aria_label(t!("Quick Look: {name}", name = name))
            .test_support()
            // It is a preview too: the key for a preview's menu works from the box as well as from inside the view.
            .key_context("QuickLook Preview")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .when(!alone, |look| look.rounded(theme::size::RADIUS_XL))
            .bg(t.popover)
            .text_start()
            .on_action(cx.listener(|this, _: &actions::QuickLookBack, window, cx| this.back(window, cx)))
            .on_action(Self::own::<actions::OpenItem>(|this, _, cx| this.open_item(cx), cx))
            .on_action(Self::steps::<actions::QuickLookLeft>(left, cx))
            .on_action(Self::steps::<actions::QuickLookRight>(right, cx))
            .on_action(Self::steps::<actions::QuickLookPrevious>(Step::Previous, cx))
            .on_action(Self::steps::<actions::QuickLookNext>(Step::Next, cx))
            .on_action(Self::steps::<actions::QuickLookFirst>(Step::First, cx))
            .on_action(Self::steps::<actions::QuickLookLast>(Step::Last, cx))
            .on_action(cx.listener(|this, _: &actions::ShowItemMenu, window, cx| {
                let view = this.view(cx).clone();
                view.update(cx, |view, cx| view.open_menu_by_key(window, cx));
            }))
            .on_action(cx.listener(|this, _: &actions::FindInPreview, window, cx| {
                let view = this.view(cx).clone();
                view.update(cx, |view, cx| view.find(window, cx));
            }))
            .on_action(cx.listener(|this, _: &actions::GoToLine, window, cx| {
                let view = this.view(cx).clone();
                view.update(cx, |view, cx| view.go_to_line(window, cx));
            }))
            .on_action(Self::own::<actions::QuickLookScrollDown>(
                |this, _, cx| this.page(Page::Down, cx),
                cx,
            ))
            .on_action(Self::own::<actions::QuickLookScrollUp>(
                |this, _, cx| this.page(Page::Up, cx),
                cx,
            ))
            .on_action(cx.listener(|this, _: &actions::QuickLookSeekLeft, _, cx| this.seek(false, cx)))
            .on_action(cx.listener(|this, _: &actions::QuickLookSeekRight, _, cx| this.seek(true, cx)))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_key_up(cx.listener(Self::on_key_up))
            // Tab goes as the header reads: from the box to its own buttons, which are drawn over the preview, and then
            // into the preview.
            .child(div().size_full().tab_group().tab_index(1).child(self.preview.clone()))
            .children(self.among(cx).map(|position| self.step_buttons(position, cx)))
            .child(self.place.measured(cx.entity_id()))
            .child(following(dragged, Self::drag, Self::let_go, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::Step;
    use crate::testing;
    use gpui_kit::Keystroke;

    fn of(keys: &'static str) -> Option<Step> {
        Step::of(&Keystroke::parse(keys).expect("keys"))
    }

    #[test]
    fn a_key_asks_for_the_item_that_it_points_at() {
        let _guard = testing::lock();
        let usual = ["left", "right", "up", "down", "home", "end"].map(of);
        testing::set_rtl(true);
        let mirrored = ["right", "left", "up", "down", "home", "end"].map(of);
        testing::set_rtl(false);
        let (previous, next) = (Some(Step::Previous), Some(Step::Next));
        let steps = [previous, next, previous, next, Some(Step::First), Some(Step::Last)];
        assert_eq!((usual, mirrored), (steps, steps));
        let others = ["ctrl-right", "shift-home", "alt-up", "pagedown", "space", "a"].map(of);
        assert_eq!(others, [None; 6]);
    }
}
