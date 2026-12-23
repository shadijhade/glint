//! Pointing at a part of the window to change it: the part under the pointer is outlined and named, and a press on it shows
//! what there is to choose about it.

use super::knobs::Group;
use crate::kit::parts::{self, Part};
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use std::cell::Cell;
use std::rc::Rc;

/// The person pressed this part.
pub(super) struct Pointed(pub(super) Part);

/// What is under the pointer while a part is being chosen.
#[derive(Default)]
pub(super) struct Pointing {
    under: Option<(Part, Bounds<Pixels>)>,
    /// Where this begins in the window, which the parts are measured in.
    from: Rc<Cell<Point<Pixels>>>,
}

impl EventEmitter<Pointed> for Pointing {}

impl Pointing {
    /// The name of the part, on a chip in the outline's corner, inside it where there is no room over it.
    fn chip(part: Part, place: Bounds<Pixels>, t: &theme::Tokens) -> Div {
        let fits_over = place.top() > px(34.);
        let chip = div()
            .absolute()
            .px(space(2.))
            .py(space(0.75))
            .rounded(theme::size::RADIUS)
            .bg(t.primary)
            .text_color(t.primary_foreground)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .child(Group::of_part(part).title());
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
    fn outline(&self, t: &theme::Tokens) -> Option<AnyElement> {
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
            .child(Self::chip(part, place, t));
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
pub(super) fn begins_at(from: &Rc<Cell<Point<Pixels>>>) -> impl IntoElement + use<> {
    let from = from.clone();
    canvas(move |bounds, _, _| from.set(bounds.origin), |_, (), _, _| {})
        .absolute()
        .inset_0()
}

impl Render for Pointing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        div()
            .id("studio-pointing")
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
            .children(self.outline(&t))
    }
}
