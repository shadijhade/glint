//! Pointing at a part of the window to change it: the part under the pointer is outlined and named, with how well words are
//! read on it, and a press on it shows what there is to choose about it.
//!
//! What is taken hold of in the window is made of the same few pieces: a layer that knows where it begins ([`begins_at`]),
//! a [`dot`] to drag, and what follows the pointer while it does ([`holds`]).

use super::knobs::Group;
use super::paint::Paint;
use crate::kit::parts::{self, Part};
use crate::kit::prelude::*;
use crate::theme::{Ground, Grounded, Region};
use crate::{i18n, state, t, theme};
use glint_model::format::format_decimal;
use glint_model::style::Fill;
use glint_model::style::craft::Sight;
use glint_model::style::craft::read::{self, Need};
use std::cell::Cell;
use std::rc::Rc;

/// The person pressed this part.
pub(crate) struct Pointed(pub(crate) Part);

/// What is under the pointer while a part is being chosen.
#[derive(Default)]
pub(crate) struct Pointing {
    under: Option<(Part, Bounds<Pixels>)>,
    /// Where this begins in the window, which the parts are measured in.
    from: Rc<Cell<Point<Pixels>>>,
}

impl EventEmitter<Pointed> for Pointing {}

/// What a part of the window is filled with, and whose words are on it.
fn ground_of(part: Part, cx: &App) -> (Paint, Region) {
    let part = match part {
        Part::Tabs if state::settings(cx).style.tabs.are_over_files() => Part::Window,
        _ => part,
    };
    match part {
        Part::Window => (Paint::Window, Region::Window),
        Part::Title | Part::Tabs | Part::Address | Part::Mark => (Paint::Title, Region::Title),
        Part::Sidebar => (Paint::Sidebar, Region::Rail),
        Part::Header => (Paint::Head, Region::Cover),
        Part::Files => (Paint::Sheet, Region::Sheet),
        Part::Toolbar => (Paint::Toolbar, Region::Bar),
        Part::Preview => (Paint::Preview, Region::Preview),
    }
}

impl Pointing {
    /// A piece of the part with words on it, and by how many times the two differ.
    fn swatch(part: Part, name: &SharedString, cx: &App) -> AnyElement {
        let (paint, region) = ground_of(part, cx);
        let (ground, dress) = (paint.now(cx), theme::dress_in(theme::is_dark(cx), cx));
        let ink = theme::as_color(dress.of(region).foreground);
        let ratio = read::ratio(Fill::plain(ink), ground, Sight::default());
        let (said, is_met) = (format_decimal(ratio, 1), Need::Words.is_met(ratio));
        let (what, ratio) = (t!("Text"), said.clone());
        let label = if is_met {
            t!(
                "{what} on {part}: {ratio} to 1",
                what = what,
                part = name,
                ratio = ratio
            )
        } else {
            t!(
                "{what} on {part}: {ratio} to 1, hard to read",
                what = what,
                part = name,
                ratio = ratio
            )
        };
        let piece = div()
            .px(space(1.))
            .rounded(theme::size::RADIUS_SM)
            .ground(Ground::from(ground), theme::size::RADIUS_SM.now())
            .text_color(theme::of_color(ink))
            .child("Aa");
        row_start()
            .id("look-pointed-read")
            .role(Role::Label)
            .aria_label(label)
            .test_support()
            .gap(space(1.))
            .child(piece)
            .child(said)
            .children((!is_met).then(|| icon(IconName::TriangleAlert).size_3()))
            .into_any_element()
    }

    /// The name of the part and how well it is read, on a chip in the outline's corner, inside it where there is no room
    /// over it.
    fn chip(part: Part, place: Bounds<Pixels>, t: &theme::Tokens, cx: &App) -> Div {
        let fits_over = place.top() > px(34.);
        let name = Group::of_part(part).title();
        let swatch = Self::swatch(part, &name, cx);
        let chip = row_start()
            .absolute()
            .gap(space(2.))
            .px(space(2.))
            .py(space(0.75))
            .rounded(theme::size::RADIUS)
            .bg(t.primary)
            .text_color(t.primary_foreground)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .child(name)
            .child(swatch);
        let chip = if fits_over {
            chip.top(px(-28.))
        } else {
            chip.top(px(6.))
        };
        let aside = if fits_over { px(-2.) } else { px(6.) };
        if i18n::is_rtl() {
            chip.right(aside)
        } else {
            chip.left(aside)
        }
    }

    /// The outline of what is under the pointer.
    fn outline(&self, t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
        let (part, place) = self.under?;
        let from = self.from.get();
        let place = Bounds::new(place.origin - from, place.size);
        let outline = div()
            .absolute()
            .left(place.left() + px(1.))
            .top(place.top() + px(1.))
            .w((place.size.width - px(2.)).max(px(0.)))
            .h((place.size.height - px(2.)).max(px(0.)))
            .rounded(theme::size::RADIUS)
            .border_2()
            .border_color(t.primary)
            .bg(t.primary.opacity(0.08))
            .child(Self::chip(part, place, t, cx));
        Some(outline.into_any_element())
    }

    fn moved(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let under = parts::under(at, window);
        if self.under != under {
            self.under = under;
            cx.notify();
        }
    }
}

/// Notes in `from` where the box this is put in begins.
pub(crate) fn begins_at(from: &Rc<Cell<Point<Pixels>>>) -> impl IntoElement + use<> {
    let from = from.clone();
    canvas(move |bounds, _, _| from.set(bounds.origin), |_, (), _, _| {})
        .absolute()
        .inset_0()
}

/// How large a [`dot`] is.
pub(crate) const DOT: f32 = 14.;

/// A dot over the window that something is dragged by, which is called `name`.
pub(crate) fn dot(id: impl Into<ElementId>, name: SharedString, cursor: CursorStyle, cx: &App) -> Stateful<Div> {
    let t = theme::tokens(cx);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name)
        .absolute()
        .size(px(DOT))
        .rounded_full()
        .bg(t.background)
        .border_2()
        .border_color(t.primary)
        .shadow(theme::elevation::raised(cx))
        .occlude()
        .cursor(cursor)
}

/// While something `is_held`, tells the view how it is `dragged`, by every move in the window and before anything under the
/// pointer hears of that, and when the pointer `lets_go`.
pub(crate) fn holds<V: 'static>(
    is_held: bool,
    dragged: fn(&mut V, &MouseMoveEvent, &mut Context<V>),
    lets_go: fn(&mut V, &mut Window, &mut Context<V>),
    cx: &Context<V>,
) -> impl IntoElement + use<V> {
    let this = cx.weak_entity();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            if !is_held {
                return;
            }
            let up = this.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let moved = this.update(cx, |this, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        dragged(this, event, cx);
                    } else {
                        // A button let go outside the window never said so.
                        lets_go(this, window, cx);
                    }
                });
                moved.ok();
                cx.stop_propagation();
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    up.update(cx, |this, cx| lets_go(this, window, cx)).ok();
                }
            });
        },
    )
    .absolute()
    .size_full()
}

impl Render for Pointing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        div()
            .id("look-pointing")
            .role(Role::Group)
            .aria_label(t!("Press a part of the window to change it"))
            .test_support()
            .size_full()
            .occlude()
            .cursor(CursorStyle::Crosshair)
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.moved(event.position, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.moved(event.position, window, cx);
                    if let Some((part, _)) = this.under {
                        cx.emit(Pointed(part));
                    }
                    cx.stop_propagation();
                }),
            )
            .child(begins_at(&self.from))
            .children(self.outline(&t, cx))
    }
}
