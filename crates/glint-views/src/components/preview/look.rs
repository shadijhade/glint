//! The box that shows one item large over the window, in a dialog of the kit's dialog layer: Quick Look's, and Time
//! Machine's for a file as it was.
//!
//! Its keys (the `QuickLook` ones of [`crate::actions`]) are its own only while the box itself has the keyboard, as it
//! has when it opens. In a view or a text box inside it a key is what it is there: the arrows move in a tree or in the
//! text, and a space is typed. Escape hands the keyboard back to the box, clearing the text box it leaves; from the box
//! itself it closes it.
//!
//! Space closes the box as it is let go of. The Space that opened the box does so too, unless it was a quick tap: held,
//! it shows the item for only as long.
//!
//! Quick Look's goes through a list. Its owner says where in it the item is ([`Look::set_position`]), and hears which
//! item is asked for next and what is to be done to the one shown ([`LookEvent`]). Time Machine listens to neither: its
//! item is a copy of a file as it was.
//!
//! A recording has little to show, and its list is what one goes on with while it plays: the box is a card over the
//! list then, no higher than what is in it, and what is around it isn't dimmed.

use super::choose::Body;
use super::frame::{EntryEvent, EntryView, HEADER, Place, Position, header_action};
use super::handover::Handover;
use super::player::{Kind, SEEK_SMALL};
use super::toolbar::ZoomCommand;
use crate::kit::DialogView;
use crate::kit::prelude::*;
use crate::{actions, i18n, t, theme};
use glint_model::entries::FileEntry;
use gpui_kit::Action;
use std::time::{Duration, Instant};

/// The most the dialog measures in the usual state, and the margin it keeps to the window's edges, in rem.
const MAX_WIDTH: f32 = 80.;
const MAX_HEIGHT: f32 = 56.;
const MARGIN: f32 = 2.;
/// The margin when it is maximized, in rem; nothing else limits it then.
const MAXIMIZED_MARGIN: f32 = 0.625;
/// The most a recording's card takes across, in rem, and about how high it is with its details folded.
const CARD_WIDTH: f32 = 44.;
const CARD_HEIGHT: f32 = 16.5;

/// The width under which the header has no room for everything in one line, in rem.
const NARROW: f32 = 40.;
/// The width of the buttons to the items beside this one, over the start of the header, as [`space`] counts.
pub(super) const STEPS: f32 = 16.;

/// A Space that opened the box and is down for this long is held, and no tap. Its repeats don't tell: another key ends them,
/// and right after a tap the next key may be down before Space is up.
const PEEK: Duration = Duration::from_millis(600);

/// Which item of the list a key or a button of the box's asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Previous,
    Next,
    First,
    Last,
}

/// What a [`Look`] tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookEvent {
    /// Another item of the list is asked for, if there is a list.
    Step(Step),
    /// Delete: the item is to go to the Recycle Bin.
    Delete,
    /// Alt and a digit: the item is to get the label at this place, or to lose it. None, for Alt+0, takes off whichever
    /// it has.
    Label(Option<usize>),
    /// Ctrl+C: the item is to be copied, as nothing in its preview is selected.
    Copy,
    /// Ctrl+Z: the last of these changes is to be taken back.
    Undo,
    /// It was closed, with a key or its button.
    Closed,
}

impl EventEmitter<LookEvent> for Look {}

impl LookEvent {
    /// What `keystroke` asks to be done to the item. These keys are in no table ([`crate::actions`]): bound outside the
    /// file list, Delete, Ctrl+C and Ctrl+Z would be taken from the text boxes.
    fn of(keystroke: &Keystroke) -> Option<Self> {
        let modifiers = keystroke.modifiers;
        match keystroke.key.as_str() {
            "delete" if !modifiers.modified() => Some(Self::Delete),
            "c" if modifiers == Modifiers::control() => Some(Self::Copy),
            "z" if modifiers == Modifiers::control() => Some(Self::Undo),
            digit if modifiers == Modifiers::alt() => {
                let nth: usize = digit.parse().ok()?;
                Some(Self::Label(nth.checked_sub(1)))
            }
            _ => None,
        }
    }
}

/// One item's preview, large.
pub struct Look {
    id: &'static str,
    preview: Entity<Handover>,
    /// Where the item is in the list the box goes through, if it goes through one.
    position: Option<Position>,
    focus: FocusHandle,
    /// The keyboard's place on the buttons to the items before and after.
    previous: FocusHandle,
    next: FocusHandle,
    maximized: bool,
    /// From when on letting go of Space closes the box (the executor's clock). None for a Space that isn't the box's: one
    /// pressed in something inside it, or with Ctrl, Shift or Alt.
    closes_from: Option<Instant>,
    _subscriptions: [Subscription; 2],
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
                EntryEvent::Close => Self::close(window, cx),
                EntryEvent::ToggleMaximize => this.toggle_maximize(cx),
            },
        );
        Look {
            id,
            preview,
            position: None,
            focus: cx.focus_handle(),
            previous: cx.focus_handle().tab_stop(true),
            next: cx.focus_handle().tab_stop(true),
            maximized: false,
            closes_from: Some(cx.background_executor().now() + PEEK),
            _subscriptions: [focus_lost, header],
        }
    }

    /// The preview in it.
    pub fn view<'a>(&self, cx: &'a App) -> &'a Entity<EntryView> {
        self.preview.read(cx).view()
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
        !self.maximized && self.view(cx).read(cx).body() == Body::Player(Kind::Audio)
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
        // A button that has nowhere further to go hands the keyboard back, or the arrows would be dead there.
        if let Some(position) = position
            && ((position.is_first() && self.previous.is_focused(window))
                || (position.is_last() && self.next.is_focused(window)))
        {
            window.focus(&self.focus, cx);
        }
    }

    fn toggle_maximize(&mut self, cx: &mut Context<Self>) {
        let maximized = !self.maximized;
        self.maximized = maximized;
        self.preview
            .update(cx, |preview, cx| preview.set_maximized(maximized, cx));
        cx.notify();
    }

    fn close(window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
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
            let (card, maximized) = {
                let look = look.read(cx);
                (look.is_card(cx), look.maximized)
            };
            let (viewport, rem) = (window.viewport_size(), f32::from(theme::rem_size(cx)));
            let dialog = match from(window, cx) {
                Some(from) => dialog.opens_from(from),
                None => dialog,
            };
            if card {
                let (width, foot) = card_place(viewport, rem);
                dialog.w(px(width)).stands_on(px(foot)).dims(false)
            } else {
                let (width, height) = extent(viewport, maximized, rem);
                dialog.w(px(width)).h(px(height)).centered()
            }
            .close_button(false)
            .p_0()
            // Escape and Enter are the box's, not the dialog layer's.
            .keyboard(false)
            .child(content.clone())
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

/// Whether the box has too little room in `window` for a header of one line.
pub(super) fn is_narrow(window: &Window, maximized: bool, cx: &App) -> bool {
    let rem = f32::from(theme::rem_size(cx));
    // A card has the room for that wherever the large box has it.
    extent(window.viewport_size(), maximized, rem).0 < NARROW * rem
}

/// The dialog's width and height in a window of `viewport`, in pixels, with `rem` pixels to the rem.
fn extent(viewport: Size<Pixels>, maximized: bool, rem: f32) -> (f32, f32) {
    let margin = if maximized { MAXIMIZED_MARGIN } else { MARGIN } * rem;
    let side = |room: Pixels, most: f32| {
        let room = (f32::from(room) - margin * 2.).max(0.);
        if maximized { room } else { room.min(most * rem) }
    };
    (side(viewport.width, MAX_WIDTH), side(viewport.height, MAX_HEIGHT))
}

/// A card's width in a window of `viewport`, and where its foot is from the top, in pixels. It is in the middle with its
/// details folded. They open upwards over their line, which stays where it was pressed.
fn card_place(viewport: Size<Pixels>, rem: f32) -> (f32, f32) {
    let width = extent(viewport, false, rem).0.min(CARD_WIDTH * rem);
    (width, f32::midpoint(f32::from(viewport.height), CARD_HEIGHT * rem))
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
        if !self.focus.is_focused(window) {
            window.focus(&self.focus, cx);
            cx.propagate();
            return;
        }
        let view = self.view(cx).clone();
        if !view.update(cx, |view, cx| view.close_find(window, cx)) {
            Self::close(window, cx);
        }
    }

    /// A key that asks for another item of the list.
    fn steps<A: Action>(step: Step, cx: &Context<Self>) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        Self::own(move |_, _, cx| cx.emit(LookEvent::Step(step)), cx)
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
    /// left where text does.
    fn seek(&mut self, to_the_right: bool, cx: &mut Context<Self>) {
        let on = to_the_right != i18n::is_rtl();
        let view = self.view(cx).clone();
        view.update(cx, |view, cx| {
            view.seek_by(if on { SEEK_SMALL } else { -SEEK_SMALL }, cx)
        });
    }

    /// Keys that nothing inside took. Those that a text box has a use for, such as Space and Delete, are the box's own;
    /// Page Down and Page Up scroll the preview from its buttons too.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let own = self.has_keys(window, cx);
        if event.keystroke.key == "space" {
            let closes = own && !event.keystroke.modifiers.modified();
            // A repeat is no press of its own.
            if !event.is_held {
                self.closes_from = closes.then(|| cx.background_executor().now());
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
        if own && let Some(command) = ZoomCommand::of(&event.keystroke) {
            let view = self.view(cx).clone();
            if view.update(cx, |view, cx| view.zoom_with(command, cx)) {
                cx.stop_propagation();
            }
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
        if event.keystroke.key != "space" {
            return;
        }
        let from = self.closes_from.take();
        if from.is_some_and(|from| from <= cx.background_executor().now()) && self.has_keys(window, cx) {
            Self::close(window, cx);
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
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(LookEvent::Step(step))))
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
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
            .rounded(theme::size::RADIUS_XL)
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
            .children(self.position.map(|position| self.step_buttons(position, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    #[test]
    fn the_dialog_keeps_a_margin_and_grows_with_the_text_up_to_its_most() {
        let window = |width, height| size(px(width), px(height));
        assert_eq!(extent(window(1000., 700.), false, 16.), (936., 636.));
        assert_eq!(extent(window(3000., 2000.), false, 16.), (1280., 896.));
        assert_eq!(extent(window(3000., 2000.), false, 20.), (1600., 1120.));
        assert_eq!(extent(window(3000., 2000.), true, 16.), (2980., 1980.));
        assert_eq!(extent(window(20., 10.), false, 16.), (0., 0.), "no room at all");
    }

    #[test]
    fn a_card_is_in_the_middle_and_no_wider_than_the_large_box() {
        let window = |width, height| size(px(width), px(height));
        assert_eq!(card_place(window(3000., 2000.), 16.), (704., 1132.));
        assert_eq!(card_place(window(3000., 2000.), 20.), (880., 1165.));
        assert_eq!(card_place(window(500., 400.), 16.), (436., 332.));
    }
}
