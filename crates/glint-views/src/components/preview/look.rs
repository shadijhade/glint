//! The box that shows one item large over the window, in a dialog of the kit's dialog layer: Quick Look's, and Time
//! Machine's for a file as it was.
//!
//! Its keys (the `QuickLook` ones of [`crate::actions`]) are its own only while the box itself has the keyboard, as it
//! has when it opens. In a view or a text box inside it a key is what it is there: the arrows move in a tree or in the
//! text, and a space is typed. Escape hands the keyboard back to the box, clearing the text box it leaves; from the box
//! itself it closes it.

use super::frame::{EntryEvent, EntryView, Place};
use super::handover::Handover;
use super::toolbar::ZoomCommand;
use crate::kit::prelude::*;
use crate::{actions, t, theme};
use glint_model::entries::FileEntry;
use gpui_kit::Action;
use std::cell::Cell;
use std::rc::Rc;

/// The most the dialog measures in the usual state, and the margin it keeps to the window's edges, in rem.
const MAX_WIDTH: f32 = 80.;
const MAX_HEIGHT: f32 = 56.;
const MARGIN: f32 = 2.;
/// The margin when it is maximized, in rem; nothing else limits it then.
const MAXIMIZED_MARGIN: f32 = 0.625;

/// What a [`Look`] tells its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookEvent {
    /// An arrow key: the item this many places further in the list, if there is a list.
    Step(isize),
    /// It was closed, with a key or its button.
    Closed,
}

impl EventEmitter<LookEvent> for Look {}

/// One item's preview, large.
pub struct Look {
    id: &'static str,
    preview: Entity<Handover>,
    focus: FocusHandle,
    /// Read by the dialog's builder, which runs again whenever the window draws.
    maximized: Rc<Cell<bool>>,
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
            focus: cx.focus_handle(),
            maximized: Rc::default(),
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
    #[cfg(test)]
    #[must_use]
    pub fn at_rest(&self, cx: &App) -> bool {
        self.preview.read(cx).at_rest(cx)
    }

    /// Whether it is maximized.
    #[cfg(test)]
    #[must_use]
    pub fn is_maximized(&self) -> bool {
        self.maximized.get()
    }

    /// Shows `entry` in place of the item before it, once its preview is ready.
    pub fn show(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.preview.update(cx, |preview, cx| preview.show(entry, window, cx));
    }

    fn toggle_maximize(&mut self, cx: &mut Context<Self>) {
        let maximized = !self.maximized.get();
        self.maximized.set(maximized);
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
        let (maximized, focus) = {
            let look = look.read(cx);
            (look.maximized.clone(), look.focus.clone())
        };
        window.open_dialog(cx, move |dialog, window, cx| {
            let (width, height) = extent(window.viewport_size(), maximized.get(), f32::from(theme::rem_size(cx)));
            match from(window, cx) {
                Some(from) => dialog.opens_from(from),
                None => dialog,
            }
            .w(px(width))
            .h(px(height))
            .centered()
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

/// The dialog's width and height in a window of `viewport`, in pixels, with `rem` pixels to the rem.
fn extent(viewport: Size<Pixels>, maximized: bool, rem: f32) -> (f32, f32) {
    let margin = if maximized { MAXIMIZED_MARGIN } else { MARGIN } * rem;
    let side = |room: Pixels, most: f32| {
        let room = (f32::from(room) - margin * 2.).max(0.);
        if maximized { room } else { room.min(most * rem) }
    };
    (side(viewport.width, MAX_WIDTH), side(viewport.height, MAX_HEIGHT))
}

/// What a key of the box's does.
impl Look {
    /// Does `act` while the box itself has the keyboard. In a view or a text box inside it the key is that one's, and
    /// goes on to it.
    fn own<A: Action>(
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &A, window, cx| {
            if this.focus.is_focused(window) {
                act(this, window, cx);
            } else {
                cx.propagate();
            }
        })
    }

    /// Escape: closes the box, or hands it the keyboard back. What it is taken from hears the key too, and clears a
    /// filter typed in it.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window) {
            Self::close(window, cx);
        } else {
            window.focus(&self.focus, cx);
            cx.propagate();
        }
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) {
        let view = self.view(cx).clone();
        view.update(cx, |view, cx| view.page(page, cx));
    }

    /// Keys that nothing inside took. The zoom's are typed in a text box, so they are the box's own; Page Down and Page
    /// Up scroll the preview from a filter box too.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window)
            && let Some(command) = ZoomCommand::of(&event.keystroke)
        {
            let view = self.view(cx).clone();
            if view.update(cx, |view, cx| view.zoom_with(command, cx)) {
                cx.stop_propagation();
            }
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "pagedown" => self.page(Page::Down, cx),
            "pageup" => self.page(Page::Up, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Look {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let name = self.view(cx).read(cx).entry().name.clone();
        div()
            .id(self.id)
            .role(Role::Dialog)
            .aria_label(t!("Quick Look: {name}", name = name))
            .test_support()
            // It is a preview too: the key for a preview's menu works from the box as well as from inside the view.
            .key_context("QuickLook Preview")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .rounded(theme::size::RADIUS_XL)
            .bg(t.card)
            .text_start()
            .on_action(cx.listener(|this, _: &actions::QuickLookBack, window, cx| this.back(window, cx)))
            .on_action(Self::own::<actions::CloseQuickLook>(
                |_, window, cx| Self::close(window, cx),
                cx,
            ))
            .on_action(Self::own::<actions::QuickLookNext>(
                |_, _, cx| cx.emit(LookEvent::Step(1)),
                cx,
            ))
            .on_action(Self::own::<actions::QuickLookPrevious>(
                |_, _, cx| cx.emit(LookEvent::Step(-1)),
                cx,
            ))
            .on_action(cx.listener(|this, _: &actions::ShowItemMenu, window, cx| {
                let view = this.view(cx).clone();
                view.update(cx, |view, cx| view.open_menu_by_key(window, cx));
            }))
            .on_action(Self::own::<actions::QuickLookScrollDown>(
                |this, _, cx| this.page(Page::Down, cx),
                cx,
            ))
            .on_action(Self::own::<actions::QuickLookScrollUp>(
                |this, _, cx| this.page(Page::Up, cx),
                cx,
            ))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.preview.clone())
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
}
