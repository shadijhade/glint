//! A plugin's pictures as large as the window has room for, over the page about it.

use crate::dialogs;
use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::plugins::page::picture::Shown;
use crate::{i18n, t, theme};
use gpui_kit::KeyDownEvent;

/// Shows the picture at `at` of `pictures`, which are those of the page.
pub(super) fn open(pictures: Vec<Entity<Shown>>, at: usize, window: &mut Window, cx: &mut App) {
    let room = window.viewport_size().width * 0.92;
    let around = space(AROUND * 2.).to_pixels(window.rem_size());
    let widest = pictures
        .iter()
        .filter_map(|picture| picture.read(cx).width_by_itself(window, cx));
    let width = widest.fold(px(320.), Pixels::max) + around;
    let view = cx.new(|cx| {
        let shown = Shown::larger(&pictures[at], cx);
        Large {
            pictures,
            at,
            shown,
            focus: cx.focus_handle().tab_stop(true),
        }
    });
    let focus = view.read(cx).focus.clone();
    dialogs::show_whole(window, cx, width.min(room), view);
    window.defer(cx, move |window, cx| window.focus(&focus, cx));
}

/// The room around a picture, in spacing units.
const AROUND: f32 = 5.;

/// The dialog.
struct Large {
    /// Those of the page, which the ones here are made from.
    pictures: Vec<Entity<Shown>>,
    /// Which of them is shown.
    at: usize,
    shown: Entity<Shown>,
    focus: FocusHandle,
}

impl Large {
    fn turn_to(&mut self, to: usize, cx: &mut Context<Self>) {
        if let Some(picture) = self.pictures.get(to).filter(|_| to != self.at) {
            self.shown = Shown::larger(picture, cx);
            self.at = to;
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let onward = if i18n::is_rtl() { "left" } else { "right" };
        let to = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            key if key == onward => Some(self.at + 1),
            "left" | "right" => self.at.checked_sub(1),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(to) = to {
            self.turn_to(to, cx);
        }
    }
}

impl Render for Large {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let turn = cx.listener(|this, to: &usize, _, cx| this.turn_to(*to, cx));
        let ids = ["market-large-before", "market-large-next"];
        col()
            .id("market-large")
            .role(Role::Group)
            .aria_label(spoken(self.shown.read(cx).alt().clone()))
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .w_full()
            .gap(space(3.))
            .p(space(AROUND))
            // Clear of the close button.
            .pt(space(11.))
            .child(self.shown.clone())
            .children(pager(ids, self.at, self.pictures.len(), turn, &t))
    }
}

/// Which of `count` pictures is in sight, between the ways to the one before it and to the next. `turn` is told which one
/// to go to.
pub(super) fn pager(
    [before, next]: [&'static str; 2],
    at: usize,
    count: usize,
    turn: impl Fn(&usize, &mut Window, &mut App) + 'static,
    t: &theme::Tokens,
) -> Option<Div> {
    if count < 2 {
        return None;
    }
    let turn = std::rc::Rc::new(turn);
    let button = |id: &'static str, name: SharedString, sign: IconName, to: Option<usize>| {
        let turn = turn.clone();
        Button::new(id)
            .ghost()
            .xsmall()
            .icon(sign)
            .tooltip(name.clone())
            .accessibility_label(name)
            .disabled(to.is_none())
            .on_click(move |_, window, cx| {
                if let Some(to) = to {
                    turn(&to, window, cx);
                }
            })
    };
    let where_it_is = div()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(t!("{n} of {total}", n = at + 1, total = count));
    let after = Some(at + 1).filter(|after| *after < count);
    let pager = align_row(2.)
        .justify_center()
        .child(button(before, t!("Previous picture"), back_icon(), at.checked_sub(1)))
        .child(where_it_is)
        .child(button(next, t!("Next picture"), forward_icon(), after));
    Some(pager)
}
