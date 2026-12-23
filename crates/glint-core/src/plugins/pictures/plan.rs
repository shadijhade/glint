//! How large a picture is while something is done with it. One that is seen small is read small, and all its steps are
//! done with that, so that a slider moves a photo of 50 megapixels as it moves a small one.

use super::Frame;
use glint_model::plugins::picture::{Size, Step};
use std::iter::once;

/// What a picture comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Own {
    /// How large it is by itself.
    pub(super) size: Size,
    /// Whether it is made of shapes, as a page of a PDF is: those are as sharp at any size.
    pub(super) is_shapes: bool,
}

/// What a picture is made for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Use {
    /// To be gone on with: every pixel is as it is when each step is done after the other.
    Kept,
    /// To be looked at in this frame.
    Seen(Frame),
    /// To be put over another one that is so many times as large as it is by itself.
    Put(f64),
}

/// How a picture is made.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Plan {
    /// How large what it comes from is read.
    pub(super) read: Size,
    /// The steps that are left to do then.
    pub(super) steps: Vec<Planned>,
}

/// A step of a [`Plan`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Planned {
    /// Which of the picture's steps it is.
    pub(super) at: usize,
    /// At which scale it is done. All that counts pixels is this many times what it says.
    pub(super) scale: f64,
    /// How large the picture is after it.
    pub(super) size: Size,
}

impl Plan {
    /// How the picture that comes from `own` with these `steps` is made for this `use_`.
    pub(super) fn of(own: Own, steps: &[Step], use_: Use) -> Self {
        // How large it is before each step, and after the last, if it is as large as its steps say.
        let sizes = once(own.size)
            .chain(steps.iter().scan(own.size, |size, step| {
                *size = step.size(*size);
                Some(*size)
            }))
            .collect::<Vec<_>>();
        let scales = scales(&sizes, steps, own.is_shapes, use_);
        let sizes = sizes.iter().zip(&scales).map(|(size, scale)| size.scaled(*scale));
        let sizes = sizes.collect::<Vec<_>>();
        // What only makes it smaller at first is a part of reading it. Shapes are read as large as they are to be.
        let is_read = |at: usize| {
            let (before, after) = (sizes[at], sizes[at + 1]);
            own.is_shapes && at == 0 || after.width <= before.width && after.height <= before.height
        };
        let mut leading = 0;
        while steps.get(leading).is_some_and(is_sizing) && is_read(leading) {
            leading += 1;
        }
        let planned = (leading..steps.len()).map(|at| Planned {
            at,
            scale: scales[at + 1],
            size: sizes[at + 1],
        });
        Self {
            read: sizes[leading],
            steps: planned.collect(),
        }
    }

    /// How many pixels it has when it has the most.
    pub(super) fn most_pixels(&self) -> u64 {
        let sizes = self.steps.iter().map(|step| step.size);
        sizes.chain(once(self.read)).map(Size::pixels).max().unwrap_or(0)
    }
}

/// Whether nothing but its size changes with this `step`.
const fn is_sizing(step: &Step) -> bool {
    matches!(step, Step::Fit(_) | Step::Resize(_))
}

/// The scale at which a picture is before each of its `steps`, and after the last. By itself it has these `sizes` there.
fn scales(sizes: &[Size], steps: &[Step], is_shapes: bool, use_: Use) -> Vec<f64> {
    let last = sizes.last().copied().unwrap_or(sizes[0]);
    // The steps that come to the same at any scale, or as good as that for whoever only looks at it.
    let (scale, free) = match use_ {
        Use::Kept => {
            let is_free = |step: &&Step| is_sizing(step) || matches!(step, Step::Turn(_) | Step::Flip(_));
            (1.0, steps.iter().take_while(is_free).count())
        }
        Use::Seen(Frame { size, density }) => (by(last, size, f64::min).min(density), steps.len()),
        Use::Put(scale) => (scale, steps.len()),
    };
    // Until it gets another size a picture has the pixels that it comes with, and only shapes have more than those. After
    // the last time there are as many as there were before, so a photo that was made smaller can have more than that says.
    let first = steps[..free].iter().position(is_sizing);
    let own = if is_shapes { f64::INFINITY } else { 1.0 };
    let mut scale = if first.is_some() { scale } else { scale.min(own) };
    let mut scales = vec![scale];
    for (at, step) in steps.iter().enumerate().rev() {
        if at < free && is_sizing(step) {
            // So much of it that no pixel of what comes after has to be made up. What was made small on the way stays so.
            let most = if first == Some(at) { own } else { 1.0 };
            scale = (scale * by(sizes[at], sizes[at + 1], f64::max)).min(most);
        }
        scales.push(scale);
    }
    scales.reverse();
    scales
}

/// How many times `from` the size `to` is. Each side says something, and `which` chooses.
fn by(from: Size, to: Size, which: fn(f64, f64) -> f64) -> f64 {
    let sides = |from: u32, to: u32| f64::from(to) / f64::from(from.max(1));
    which(sides(from.width, to.width), sides(from.height, to.height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::plugins::picture::Flip;

    const fn size(width: u32, height: u32) -> Size {
        Size { width, height }
    }

    /// A photo of 12 megapixels.
    const PHOTO: Own = Own {
        size: size(4000, 3000),
        is_shapes: false,
    };
    /// A page of paper.
    const PAPER: Own = Own {
        size: size(800, 1000),
        is_shapes: true,
    };
    /// What a picture is looked at in on a screen of this density.
    const fn frame(width: u32, height: u32, density: f64) -> Use {
        let size = size(width, height);
        Use::Seen(Frame { size, density })
    }

    const BRIGHTER: Step = Step::Adjust {
        brightness: 0.5,
        contrast: 0.0,
        saturation: 0.0,
    };

    /// How large it is read, and the steps that are left: which it is, at which scale, and what size it leaves.
    fn plan(own: Own, steps: &[Step], use_: Use) -> (Size, Vec<(usize, f64, Size)>) {
        let plan = Plan::of(own, steps, use_);
        let steps = plan.steps.iter().map(|step| (step.at, step.scale, step.size));
        (plan.read, steps.collect())
    }

    #[test]
    fn what_makes_a_picture_smaller_at_first_is_a_part_of_reading_it() {
        let fit = Step::Fit(size(200, 200));
        assert_eq!(plan(PHOTO, &[], Use::Kept), (size(4000, 3000), vec![]));
        assert_eq!(
            plan(PHOTO, std::slice::from_ref(&fit), Use::Kept),
            (size(200, 150), vec![])
        );
        assert_eq!(
            plan(
                PHOTO,
                &[Step::Fit(size(1000, 1000)), Step::Resize(size(100, 100))],
                Use::Kept
            ),
            (size(100, 100), vec![])
        );
        // Turned first, it is read as small as it gets.
        assert_eq!(
            plan(PHOTO, &[Step::Turn(1), fit.clone()], Use::Kept),
            (
                size(200, 150),
                vec![(0, 0.05, size(150, 200)), (1, 1.0, size(150, 200))]
            )
        );
        // Nothing is made up as it is read.
        let larger = Step::Resize(size(8000, 100));
        assert_eq!(
            plan(PHOTO, std::slice::from_ref(&larger), Use::Kept),
            (size(4000, 3000), vec![(0, 1.0, size(8000, 100))])
        );
        assert_eq!(plan(PAPER, &[larger], Use::Kept), (size(8000, 100), vec![]));
    }

    #[test]
    fn a_picture_that_is_kept_has_its_other_steps_done_as_they_are() {
        let fit = Step::Fit(size(200, 200));
        assert_eq!(
            plan(PHOTO, &[BRIGHTER, fit.clone()], Use::Kept),
            (
                size(4000, 3000),
                vec![(0, 1.0, size(4000, 3000)), (1, 1.0, size(200, 150))]
            )
        );
        assert_eq!(
            plan(PHOTO, &[fit, BRIGHTER], Use::Kept),
            (size(200, 150), vec![(1, 1.0, size(200, 150))])
        );
    }

    #[test]
    fn a_picture_that_is_only_looked_at_is_done_small() {
        let place = frame(400, 400, 1.0);
        assert_eq!(plan(PHOTO, &[], place), (size(400, 300), vec![]));
        assert_eq!(
            plan(PHOTO, &[BRIGHTER, Step::Flip(Flip::Sideways)], place),
            (size(400, 300), vec![(0, 0.1, size(400, 300)), (1, 0.1, size(400, 300))])
        );
        // The part that is left is a quarter of it, and fills the place.
        let crop = Step::Crop {
            x: 1000,
            y: 0,
            size: size(1000, 1000),
        };
        assert_eq!(
            plan(PHOTO, std::slice::from_ref(&crop), place),
            (size(1600, 1200), vec![(0, 0.4, size(400, 400))])
        );
        assert_eq!(
            plan(PHOTO, &[crop, Step::Resize(size(50, 50))], place),
            (size(200, 150), vec![(0, 0.05, size(50, 50)), (1, 1.0, size(50, 50))])
        );
    }

    #[test]
    fn a_picture_is_as_sharp_as_the_screen_where_there_is_more_of_it() {
        let place = frame(8000, 8000, 2.0);
        assert_eq!(plan(PHOTO, &[], place), (size(4000, 3000), vec![]));
        assert_eq!(plan(PAPER, &[], place), (size(1600, 2000), vec![]));
        let small = [Step::Fit(size(400, 400)), BRIGHTER];
        assert_eq!(
            plan(PAPER, &small, frame(640, 640, 2.0)),
            (size(512, 640), vec![(1, 1.6, size(512, 640))])
        );
        assert_eq!(
            plan(PHOTO, &small, place),
            (size(800, 600), vec![(1, 2.0, size(800, 600))])
        );
    }

    /// As a picture made of large squares is made.
    #[test]
    fn what_was_made_small_on_its_way_stays_as_coarse() {
        let steps = [Step::Fit(size(40, 40)), Step::Resize(size(400, 300))];
        let place = frame(8000, 8000, 2.0);
        assert_eq!(
            plan(PHOTO, &steps, place),
            (size(40, 30), vec![(1, 2.0, size(800, 600))])
        );
        assert_eq!(
            plan(PHOTO, &steps, Use::Kept),
            (size(40, 30), vec![(1, 1.0, size(400, 300))])
        );
        assert_eq!(
            plan(PAPER, &steps, place),
            (size(32, 40), vec![(1, 2.0, size(800, 600))])
        );
    }

    #[test]
    fn a_picture_that_is_put_over_another_is_as_small_as_that() {
        let steps = [Step::Fit(size(400, 400))];
        assert_eq!(plan(PHOTO, &steps, Use::Put(0.5)), (size(200, 150), vec![]));
        assert_eq!(plan(PHOTO, &steps, Use::Put(2.0)), (size(800, 600), vec![]));
        // One of pixels is no larger than it is by itself, and one of shapes is.
        assert_eq!(plan(PHOTO, &[], Use::Put(2.0)), (size(4000, 3000), vec![]));
        assert_eq!(plan(PAPER, &[], Use::Put(2.0)), (size(1600, 2000), vec![]));
    }

    #[test]
    fn the_most_pixels_that_a_picture_has_on_its_way_are_known_before() {
        let on = Step::On(size(5000, 5000), [255; 3]);
        let steps = [on, Step::Fit(size(100, 100))];
        assert_eq!(Plan::of(PHOTO, &steps, Use::Kept).most_pixels(), 25_000_000);
        assert_eq!(Plan::of(PHOTO, &steps[1..], Use::Kept).most_pixels(), 100 * 75);
    }
}
