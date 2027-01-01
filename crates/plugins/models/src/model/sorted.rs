//! Sorts by numbers, and looks up in what is sorted.

use super::small;
use crate::memory::filled;
use glint_plugin::fault::Done;

/// Where each key begins among all `keys` in order, which are below `most`. The last number is how many there are.
pub fn begins_of(keys: &[u32], most: usize) -> Done<Vec<u32>> {
    let mut begins = filled(most + 1, 0_u32)?;
    for key in keys {
        begins[*key as usize + 1] += 1;
    }
    let mut sum = 0;
    for begin in &mut begins {
        sum += *begin;
        *begin = sum;
    }
    Ok(begins)
}

/// The numbers in `order`, or all from 0 on, by their `keys`, which are below `most`. Equal ones stay as they stand.
pub fn sorted_by(keys: &[u32], order: Option<&[u32]>, most: usize) -> Done<Vec<u32>> {
    let mut begins = begins_of(keys, most)?;
    let mut sorted = filled(keys.len(), 0_u32)?;
    for at in 0..keys.len() {
        let number = order.map_or_else(|| small(at), |order| order[at]);
        let begin = &mut begins[keys[number as usize] as usize];
        sorted[*begin as usize] = number;
        *begin += 1;
    }
    Ok(sorted)
}
