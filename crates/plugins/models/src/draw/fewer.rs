//! Fewer and larger triangles that stand for all of a model, so that it follows the hand while it is turned.

use super::Shape;
use crate::memory::{extend, filled, push};
use crate::model::points::Points;
use crate::model::small;
use glint_num::{nearest_f32, nearest_f64};
use glint_plugin::fault::Done;
use glint_plugin::js;
use std::sync::Arc;

/// The shape of a model when all points are joined that lie in the same cell of a grid, in the middle of them. The grid has
/// `cells` along the longest side, which is `size` long.
pub fn fewer(whole: &Shape, size: f64, cells: f64) -> Done<Shape> {
    let (points, _) = whole.points.as_chunks::<3>();
    let mut grid = Points::default();
    let mut cell_of = filled(points.len(), 0_u32)?;
    let scale = cells / size;
    for (cell, point) in cell_of.iter_mut().zip(points) {
        *cell = grid.add(point.map(|along| js::round(f64::from(along) * scale)))?;
    }
    let (mut kept, mut numbers) = (Vec::new(), Vec::new());
    for (number, corners) in whole.triangles.as_chunks::<3>().0.iter().enumerate() {
        let [a, b, c] = corners.map(|corner| cell_of[corner as usize]);
        if a != b && b != c && a != c {
            extend(&mut kept, &[a, b, c])?;
            push(&mut numbers, small(number))?;
        }
    }
    Ok(Shape {
        points: Arc::new(middles(points, &cell_of, grid.count())?),
        triangles: Arc::new(kept),
        numbers: Some(numbers),
    })
}

/// The middle of the points of each cell.
fn middles(points: &[[f32; 3]], cell_of: &[u32], count: usize) -> Done<Vec<f32>> {
    let mut middles = filled(count * 3, 0.0_f32)?;
    let mut members = filled(count, 0_u32)?;
    for (point, cell) in points.iter().zip(cell_of) {
        let cell = *cell as usize;
        // In a model whose points are all in one place, there are no cells.
        let Some(members) = members.get_mut(cell) else { continue };
        *members += 1;
        let share = 1.0 / nearest_f64(*members);
        for (middle, along) in middles[cell * 3..cell * 3 + 3].iter_mut().zip(point) {
            let own = f64::from(*middle);
            *middle = nearest_f32(own + (f64::from(*along) - own) * share);
        }
    }
    Ok(middles)
}
