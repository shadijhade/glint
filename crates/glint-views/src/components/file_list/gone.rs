//! What went from the list, drawn on its way out. The lines after it close up over it (`settle.rs`), and by then it is
//! in no row: it is painted from what it painted in the frame before. So every line notes what it paints
//! ([`Painted`]), and a layer under the lines paints the ones that went ([`layer`]). The grid's tiles do the same.

use super::settle::Gone;
use crate::kit::prelude::*;
use gpui_kit::{Canvas, ContentMask, PaintPosition, PaintSnapshot, PaintTransform, canvas};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// What each line painted in the frame on screen.
#[derive(Clone, Default)]
pub(crate) struct Painted(Rc<RefCell<Prints>>);

#[derive(Default)]
struct Prints {
    /// Where the content of the list began in the window, scrolled as it was.
    content: Point<Pixels>,
    /// The lines in view, from the top.
    lines: Vec<Print>,
}

/// What a line painted, and where: the box it was laid out in, and the transform it was painted under.
struct Print {
    line: usize,
    place: Bounds<Pixels>,
    under: PaintTransform,
    painted: Range<PaintPosition>,
}

/// A line that went, as it was painted last.
pub(crate) struct Image {
    painted: PaintSnapshot,
    place: Bounds<Pixels>,
    under: PaintTransform,
    content: Point<Pixels>,
}

impl Painted {
    /// The lines that were drawn last.
    pub(crate) fn lines(&self) -> Range<usize> {
        let prints = self.0.borrow();
        let first = prints.lines.first().map_or(0, |print| print.line);
        first..prints.lines.last().map_or(first, |print| print.line + 1)
    }

    /// `drawn`, what is on line `line`, filling a box the caller gives a size, with what it paints noted.
    pub(crate) fn noted(&self, line: usize, mut drawn: AnyElement) -> Canvas<AnyElement> {
        let prints = self.0.clone();
        canvas(
            move |place, window, cx| {
                drawn.prepaint_as_root(place.origin, place.size.into(), window, cx);
                drawn
            },
            move |place, mut drawn, window, cx| {
                let from = window.paint_position();
                drawn.paint(window, cx);
                prints.borrow_mut().lines.push(Print {
                    line,
                    place,
                    under: window.paint_transform().unwrap_or_default(),
                    painted: from..window.paint_position(),
                });
            },
        )
    }

    /// What line `line` painted in the frame on screen, when it was drawn there.
    pub(super) fn image(&self, line: usize, window: &Window) -> Option<Image> {
        let prints = self.0.borrow();
        let print = prints.lines.iter().find(|print| print.line == line)?;
        let painted = window.snapshot_painted(print.painted.clone())?;
        (!painted.is_empty()).then_some(Image {
            painted,
            place: print.place,
            under: print.under,
            content: prints.content,
        })
    }
}

/// The layer under the lines of a list that `scroll` scrolls, as large as the list. It paints the lines that went
/// (`gone`) while the others close up over them: `way` says where one is drawn, given the box it was in, and what
/// shows of it there. The lines painted after it are the ones `painted` has from here on.
pub(crate) fn layer(
    painted: &Painted,
    scroll: &UniformListScrollHandle,
    gone: Vec<Gone>,
    way: impl Fn(&Gone, Bounds<Pixels>) -> (Point<Pixels>, Bounds<Pixels>) + 'static,
) -> Canvas<()> {
    let (prints, scroll) = (painted.0.clone(), scroll.clone());
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let content = bounds.origin + scroll.0.borrow().base_handle.offset();
            for gone in &gone {
                if let Some(image) = gone.image.as_deref() {
                    let place = Bounds::new(image.place.origin + content - image.content, image.place.size);
                    let (at, shown) = way(gone, place);
                    image.paint(at, shown, window);
                }
            }
            let mut prints = prints.borrow_mut();
            prints.content = content;
            prints.lines.clear();
        },
    )
    .absolute()
    .size_full()
}

impl Image {
    /// Paints it with its corner at `at`, cut to `shown`.
    fn paint(&self, at: Point<Pixels>, shown: Bounds<Pixels>, window: &mut Window) {
        if shown.is_empty() {
            return;
        }
        // What it was painted under is in the image already.
        let undone = self.under.inverse().unwrap_or_default();
        let mut there = undone.then(PaintTransform::moved(at - self.place.origin));
        if there.is_identity() {
            // Only a transform cuts what is painted again, and one that changes nothing is left out: this one comes to
            // no pixel at all.
            there = PaintTransform::moved(point(px(0.01), px(0.)));
        }
        window.with_content_mask(Some(ContentMask { bounds: shown }), |window| {
            window.with_paint_transform(Some(there), |window| window.paint_snapshot(&self.painted, 1.));
        });
    }
}
