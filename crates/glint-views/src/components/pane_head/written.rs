//! How far the words of a head go: what is behind them gives way there, and nowhere else.

use crate::art::{Lettering, Lines};
use crate::kit::prelude::*;
use glint_model::style::HeadAlign;
use gpui_kit::EntityId;
use std::cell::Cell;
use std::rc::Rc;

/// Where the words of a head were when it was last drawn.
#[derive(Default)]
pub(super) struct Written {
    /// The box of the name and of what is under it.
    name: Cell<Bounds<Pixels>>,
    lettering: Cell<Option<Lettering>>,
    lines: Cell<Option<Lines>>,
}

impl Written {
    /// Where they were on what is behind the head. `None` until it has been drawn.
    pub(super) fn lettering(&self) -> Option<Lettering> {
        self.lettering.get()
    }

    /// Where the lines of the name and of the facts were on the head. `None` until it has been drawn.
    pub(super) fn lines(&self) -> Option<Lines> {
        self.lines.get()
    }

    /// A layer over the name that takes note of where it is.
    pub(super) fn over_name(self: &Rc<Self>) -> impl IntoElement + use<> {
        let written = self.clone();
        canvas(move |name, _, _| written.name.set(name), |_, (), _, _| {})
            .absolute()
            .inset_0()
    }

    /// A layer over all of the head, which comes after its name and takes note of how far that goes there: `align` says from
    /// where, and `title` how large the name's letters are and how high its line is. When it goes further or less far than
    /// before the view `id` is drawn again.
    pub(super) fn over_head(
        self: &Rc<Self>,
        align: HeadAlign,
        title: (Rems, Rems),
        id: EntityId,
    ) -> impl IntoElement + use<> {
        let written = self.clone();
        let note = move |head: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            let (name, rem) = (written.name.get(), window.rem_size());
            let now = Some(lettering(align, name, head));
            let lines = Some(Lines::of(name, head, (title.0.to_pixels(rem), title.1.to_pixels(rem))));
            let (before, before_that) = (written.lettering.replace(now), written.lines.replace(lines));
            if before != now || before_that != lines {
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
        };
        canvas(note, |_, (), _, _| {}).absolute().inset_0()
    }
}

/// Where the words in `name` are in the `head` they are on.
fn lettering(align: HeadAlign, name: Bounds<Pixels>, head: Bounds<Pixels>) -> Lettering {
    let far = match align {
        HeadAlign::Center => (name.right() - head.center().x).max(head.center().x - name.left()),
        HeadAlign::Start if crate::i18n::is_rtl() => head.right() - name.left(),
        HeadAlign::Start => name.right() - head.left(),
    };
    Lettering::over(align, far / head.size.width.max(px(1.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_behind_a_head_gives_way_as_far_as_its_words_go() {
        let _guard = crate::testing::lock();
        let head = Bounds::new(point(px(200.), px(50.)), size(px(1000.), px(140.)));
        let name = |from: f32, wide: f32| Bounds::new(point(px(200. + from), px(90.)), size(px(wide), px(60.)));
        let over = |align, from, wide| lettering(align, name(from, wide), head);
        assert_eq!(
            over(HeadAlign::Start, 100., 150.),
            Lettering::over(HeadAlign::Start, 0.25)
        );
        assert_eq!(
            over(HeadAlign::Center, 400., 200.),
            Lettering::over(HeadAlign::Center, 0.1)
        );
        // It is told in steps, and one that goes on and on ends somewhere.
        assert_eq!(over(HeadAlign::Start, 100., 146.), over(HeadAlign::Start, 100., 150.));
        assert_ne!(over(HeadAlign::Start, 100., 150.), over(HeadAlign::Start, 100., 300.));
        assert_eq!(over(HeadAlign::Start, 100., 700.), over(HeadAlign::Start, 100., 900.));
        crate::testing::set_rtl(true);
        let from_the_right = over(HeadAlign::Start, 750., 150.);
        crate::testing::set_rtl(false);
        assert_eq!(from_the_right, Lettering::over(HeadAlign::Start, 0.25));
    }
}
