//! Takes out the points that nothing lies between, as files can have more of them than they use.

use super::small;
use crate::memory::filled;
use glint_plugin::fault::Done;

/// Keeps only the `points` that `triangles` have, and gives these the numbers that those have then.
pub fn keep_used(points: &mut Vec<f32>, triangles: &mut [u32]) -> Done {
    // First 1 for each point with a triangle, then its new number.
    let mut numbers = filled(points.len() / 3, 0_u32)?;
    for point in triangles.iter() {
        numbers[*point as usize] = 1;
    }
    if !numbers.contains(&0) {
        return Ok(());
    }
    let mut count = 0;
    for (point, number) in numbers.iter_mut().enumerate() {
        if *number == 0 {
            continue;
        }
        points.copy_within(point * 3..point * 3 + 3, count * 3);
        *number = small(count);
        count += 1;
    }
    points.truncate(count * 3);
    points.shrink_to_fit();
    for point in triangles {
        *point = numbers[*point as usize];
    }
    Ok(())
}
