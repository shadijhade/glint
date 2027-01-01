//! Where a part of a model stands: turned, made larger or smaller, and moved.

use super::Vector;

/// Twelve numbers: what x, y and z of a point add to its new place, and how far it is moved.
///
/// ```text
/// x' = x * m[0] + y * m[3] + z * m[6] + m[9]
/// ```
pub type Matrix = [f64; 12];

/// What changes nothing.
pub const AS_IT_IS: Matrix = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// What `first` and then `second` do.
#[must_use]
pub fn both(first: &Matrix, second: &Matrix) -> Matrix {
    std::array::from_fn(|at| {
        let (row, column) = (at - at % 3, at % 3);
        let sum =
            first[row] * second[column] + first[row + 1] * second[3 + column] + first[row + 2] * second[6 + column];
        if row == 9 { sum + second[9 + column] } else { sum }
    })
}

/// Whether it swaps left and right. Then the triangles go around the other way, and have to be turned.
#[must_use]
pub fn is_mirrored(m: &Matrix) -> bool {
    m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6]) + m[2] * (m[3] * m[7] - m[4] * m[6]) < 0.0
}

/// Where the point at `x`, `y` and `z` is then.
#[must_use]
pub fn moved([x, y, z]: Vector, m: &Matrix) -> Vector {
    [
        x * m[0] + y * m[3] + z * m[6] + m[9],
        x * m[1] + y * m[4] + z * m[7] + m[10],
        x * m[2] + y * m[5] + z * m[8] + m[11],
    ]
}

/// What turns the way that a surface faces, for one that the matrix `m` moves. Where a side is made longer, a slope on it
/// gets flatter, so that isn't `m` itself. How long the way is then doesn't matter.
#[must_use]
pub fn facing(m: &Matrix) -> Matrix {
    let side = if is_mirrored(m) { -1.0 } else { 1.0 };
    [
        side * (m[4] * m[8] - m[5] * m[7]),
        side * (m[5] * m[6] - m[3] * m[8]),
        side * (m[3] * m[7] - m[4] * m[6]),
        side * (m[2] * m[7] - m[1] * m[8]),
        side * (m[0] * m[8] - m[2] * m[6]),
        side * (m[1] * m[6] - m[0] * m[7]),
        side * (m[1] * m[5] - m[2] * m[4]),
        side * (m[2] * m[3] - m[0] * m[5]),
        side * (m[0] * m[4] - m[1] * m[3]),
        0.0,
        0.0,
        0.0,
    ]
}

/// The mean of several matrices, each with its weight.
#[must_use]
pub fn mixed(each: &[(Matrix, f64)]) -> Matrix {
    let all = each.iter().fold(0.0, |sum, (_, weight)| sum + weight);
    // Without any weight, or with one that is no number, it is the sum.
    let all = if all == 0.0 || all.is_nan() { 1.0 } else { all };
    std::array::from_fn(|at| each.iter().fold(0.0, |sum, (matrix, weight)| sum + matrix[at] * weight) / all)
}
