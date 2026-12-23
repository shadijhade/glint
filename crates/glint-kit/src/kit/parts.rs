//! The parts of the window, and where each was drawn last: what the Studio's pointer finds, to change what is under it.
//!
//! A part notes its place with a [`probe`] in it, which draws nothing and lets the pointer through.

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Pixels, Point, Window, WindowId, canvas, px};
use std::cell::RefCell;

/// A part of the window that looks can be chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The window itself, behind everything.
    Window,
    /// The bar at its top.
    Title,
    /// The box of the address in it.
    Address,
    /// Glint's mark at the start of it.
    Mark,
    /// The sidebar.
    Sidebar,
    /// The tabs over the files.
    Tabs,
    /// The head over the files.
    Header,
    /// The files.
    Files,
    /// The toolbar.
    Toolbar,
    /// The preview pane.
    Preview,
}

thread_local! {
    /// Where the parts of each window are.
    static PLACES: RefCell<Vec<(WindowId, Part, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
}

/// Starts a frame of `window`: a part that isn't drawn in it is nowhere.
pub fn begin(window: &Window) {
    let id = window.window_handle().window_id();
    PLACES.with_borrow_mut(|places| places.retain(|(of, ..)| *of != id));
}

/// Notes the place of the box it is put in as that of `part`.
#[must_use]
pub fn probe(part: Part) -> impl IntoElement {
    let note = move |place: Bounds<Pixels>, window: &mut Window, _: &mut App| {
        let id = window.window_handle().window_id();
        PLACES.with_borrow_mut(|places| places.push((id, part, place)));
    };
    canvas(note, |_, (), _, _| ()).absolute().inset_0()
}

/// The smallest part of `window` that is at `at`, and where it is. The window itself is everywhere.
#[must_use]
pub fn under(at: Point<Pixels>, window: &Window) -> Option<(Part, Bounds<Pixels>)> {
    let id = window.window_handle().window_id();
    let area = |place: &Bounds<Pixels>| f32::from(place.size.width) * f32::from(place.size.height);
    PLACES.with_borrow(|places| {
        places
            .iter()
            .filter(|(of, _, place)| *of == id && place.contains(&at) && place.size.width > px(0.))
            .min_by(|(.., one), (.., other)| area(one).total_cmp(&area(other)))
            .map(|(_, part, place)| (*part, *place))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Context, Render, TestAppContext, div, point};

    /// A window with a head in its files.
    struct Parts;

    impl Render for Parts {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            begin(window);
            let head = div().relative().h(px(40.)).w(px(200.)).child(probe(Part::Header));
            let files = div().relative().size(px(200.)).child(probe(Part::Files)).child(head);
            div().relative().size_full().child(probe(Part::Window)).child(files)
        }
    }

    #[gpui_kit::test]
    fn the_smallest_part_under_the_pointer_is_the_one_meant(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        let window = cx.add_window(|_, _| Parts);
        cx.run_until_parked();
        let at = |cx: &mut TestAppContext, x: f32, y: f32| {
            window
                .update(cx, |_, window, _| {
                    under(point(px(x), px(y)), window).map(|(part, _)| part)
                })
                .ok()
                .flatten()
        };
        assert_eq!(at(cx, 10., 10.), Some(Part::Header));
        assert_eq!(at(cx, 10., 100.), Some(Part::Files));
        assert_eq!(at(cx, 400., 100.), Some(Part::Window));
        assert_eq!(at(cx, -5., 100.), None);
    }
}
