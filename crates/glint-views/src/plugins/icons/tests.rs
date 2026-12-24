//! Tests of the plugins' own icons: what there is to draw before one is made, once it is, and after it has changed.

use super::*;
use crate::plugins::fake::{fake, lock};
use crate::plugins::look_again;
use crate::testing;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::rc::Rc;

/// What there was to draw at a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    Coming,
    Missing,
    /// An icon with so many pixels across, all of this color, as the screen has it (blue, green, red, alpha).
    There(i32, [u8; 4]),
}

const RED: [u8; 4] = [0, 0, 255, 255];
const BLUE: [u8; 4] = [255, 0, 0, 255];

/// Draws the icons of the plugins called "has one" and "has none", and writes down what there was of them at each frame.
struct Probe(Rc<RefCell<Vec<[Seen; 2]>>>);

impl Render for Probe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let seen = ["has one", "has none"].map(|id| match own_icon(id, rems(1.), window, cx) {
            OwnIcon::Coming => Seen::Coming,
            OwnIcon::Missing => Seen::Missing,
            OwnIcon::There(icon) => {
                let pixel = icon.as_bytes(0).and_then(|bytes| bytes.first_chunk().copied());
                Seen::There(icon.size(0).width.0, pixel.expect("it has pixels"))
            }
        });
        self.0.borrow_mut().push(seen);
        div()
    }
}

/// An icon that is a square of one color.
fn square(color: &str) -> Vec<u8> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="{color}"/></svg>"#
    );
    svg.into_bytes()
}

#[gpui_kit::test]
fn an_icon_is_made_as_large_as_it_is_drawn_and_anew_once_there_is_another(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let plugins = fake(&[]);
    lock(&plugins.icons).insert("has one".into(), square("red"));
    cx.update(|cx| plugins.install(cx));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (mut visual, probe) = testing::open_window(cx, |_, cx| cx.new(|_| Probe(seen.clone())));
    let last = || *seen.borrow().last().expect("it was drawn");
    let draw = |visual: &mut VisualTestContext| {
        probe.update(visual, |_, cx| cx.notify());
        testing::frames(visual);
    };
    let wide = visual.update(|window, _| pixels(rems(1.), window).cast_signed());

    testing::settle(&mut visual, "both files are read", |_| last()[1] == Seen::Missing);
    testing::settle(&mut visual, "the icon is made", |_| last()[0] != Seen::Coming);
    assert_eq!(seen.borrow()[0], [Seen::Coming, Seen::Coming]);
    assert_eq!(last(), [Seen::There(wide, RED), Seen::Missing]);

    // Its file isn't looked at for each frame.
    lock(&plugins.icons).insert("has one".into(), square("blue"));
    draw(&mut visual);
    assert_eq!(last(), [Seen::There(wide, RED), Seen::Missing]);
    let before = seen.borrow().len();
    visual.update(|_, cx| look_again(cx));
    draw(&mut visual);
    testing::settle(&mut visual, "the other icon is made", |_| {
        last()[0] == Seen::There(wide, BLUE)
    });
    let meanwhile = &seen.borrow()[before..];
    assert!(
        meanwhile
            .iter()
            .all(|[one, none]| *one != Seen::Coming && *none == Seen::Missing),
        "nothing goes away until then: {meanwhile:?}"
    );
}
