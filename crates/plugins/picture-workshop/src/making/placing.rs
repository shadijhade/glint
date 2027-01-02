//! How large a mark is on a picture, and where it goes.

use super::Size;
use glint_num::nearest_f64;
use glint_plugin::js;

one_of! {
    /// Where a mark goes.
    Where {
        /// The corner at the top and the left.
        TopLeft = "top left",
        /// The corner at the top and the right.
        TopRight = "top right",
        /// The corner at the bottom and the left.
        BottomLeft = "bottom left",
        /// The corner at the bottom and the right.
        BottomRight = "bottom right",
        /// The middle.
        Middle = "middle",
        /// Many of them, over all of the picture.
        AllOver = "all over",
    }
}

/// What the person has set. The numbers are percents.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placing {
    /// Where it goes.
    pub place: Where,
    /// How much of the picture's width or height the mark fills.
    pub part: f64,
    /// How far it is from the edge or from the next mark, in hundredths of the picture's shorter side.
    pub distance: f64,
    /// How solid it is.
    pub solid: f64,
}

/// The most marks on a picture. Glint does 200 steps with one at most, and that on the page is made smaller, too.
const MOST_MARKS: usize = 199;

/// The size of a mark on a picture: as large as `part` of it, in the shape that the mark has.
#[must_use]
pub fn size_on(picture: Size, mark: Size, part: f64) -> Size {
    let most = (picture.width / mark.width).min(picture.height / mark.height);
    mark.scaled(most * part / 100.0)
}

/// The top left corners of a mark of this size on a picture: one, or many of them in rows.
#[must_use]
pub fn corners_on(picture: Size, mark: Size, placing: Placing) -> Vec<(f64, f64)> {
    let gap = js::round(picture.shortest() * placing.distance / 100.0);
    let (right, bottom) = (picture.width - mark.width - gap, picture.height - mark.height - gap);
    let one = match placing.place {
        Where::TopLeft => (gap, gap),
        Where::TopRight => (right, gap),
        Where::BottomLeft => (gap, bottom),
        Where::BottomRight => (right, bottom),
        Where::Middle => (middled(picture.width, mark.width), middled(picture.height, mark.height)),
        Where::AllOver => return all_over(picture, mark, placing.distance),
    };
    vec![one]
}

/// The corners of marks in rows, with twice the `distance` between them, or with more where they would be too many.
fn all_over(picture: Size, mark: Size, distance: f64) -> Vec<(f64, f64)> {
    let shorter = picture.shortest();
    // A hundredth of a thin strip is less than a pixel, which is the least that changes something.
    let more = (100.0 / shorter).max(1.0);
    let mut part = distance;
    loop {
        let gap = js::round(shorter * part / 100.0) * 2.0;
        let rows = fitting(picture.height, mark.height, gap);
        let columns = fitting(picture.width, mark.width, gap);
        // Each second row has one less, and so its marks stand below the gaps of the row above.
        let fewer = columns.saturating_sub(1).max(1);
        let count = rows
            .div_ceil(2)
            .saturating_mul(columns)
            .saturating_add((rows / 2).saturating_mul(fewer));
        if count <= MOST_MARKS {
            let rows = in_a_row(picture.height, mark.height, gap, rows).into_iter().enumerate();
            let corners = rows.flat_map(|(row, y)| {
                let count = if row % 2 == 1 { fewer } else { columns };
                let row = in_a_row(picture.width, mark.width, gap, count);
                row.into_iter().map(move |x| (x, y))
            });
            return corners.collect();
        }
        part += more;
    }
}

/// How many things of this `length` fit into `room` in a row. One stands there in any case.
fn fitting(room: f64, length: f64, gap: f64) -> usize {
    glint_num::saturating_usize(((room + gap) / (length + gap)).floor()).max(1)
}

/// Where so many things of this `length` begin when they stand in a row in the middle of `room`.
fn in_a_row(room: f64, length: f64, gap: f64, count: usize) -> Vec<f64> {
    let step = length + gap;
    let begin = middled(room, nearest_f64(count) * step - gap);
    (0..count).map(|number| begin + nearest_f64(number) * step).collect()
}

fn middled(room: f64, length: f64) -> f64 {
    js::round((room - length) / 2.0)
}
