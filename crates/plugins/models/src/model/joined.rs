//! Finds rows of numbers that are the same, so that a format writes each only once.

use super::small;
use crate::memory::{filled, push};
use glint_plugin::fault::Done;

/// What stands in some columns of a table: so many numbers in each row.
#[derive(Debug, Clone, Copy)]
pub enum Columns<'a> {
    /// One whole number in each row.
    Of(&'a [u32]),
    /// Two numbers in each row. Those with the same bits are the same.
    Pairs(&'a [f32]),
}

/// The rows of a table, each with a number that only those have which are the same.
#[derive(Debug, Clone, Default)]
pub struct Joined {
    /// For each row the number of what it has. They are given in the order in which something new comes.
    pub numbers: Vec<u32>,
    /// For each of these numbers the first row that has it.
    pub firsts: Vec<u32>,
}

/// Numbers the first `count` rows of a table. Two have the same number if they are the same in all `columns`.
pub fn join_rows(columns: &[Columns<'_>], count: usize) -> Done<Joined> {
    let mut slots = filled((count + count / 2 + 2).next_power_of_two(), 0_u32)?;
    let mask = slots.len() - 1;
    let mut numbers = filled(count, 0_u32)?;
    let mut firsts: Vec<u32> = Vec::new();
    for (row, number) in numbers.iter_mut().enumerate() {
        let mut slot = hash_of(columns, row) & mask;
        loop {
            let there = slots[slot] as usize;
            if there == 0 {
                push(&mut firsts, small(row))?;
                slots[slot] = small(firsts.len());
                break;
            }
            if is_same(columns, firsts[there - 1] as usize, row) {
                break;
            }
            slot = (slot + 1) & mask;
        }
        *number = slots[slot] - 1;
    }
    Ok(Joined { numbers, firsts })
}

fn hash_of(columns: &[Columns<'_>], row: usize) -> usize {
    let mixed = |hash: u32, value: u32| {
        let hash = (hash ^ value).wrapping_mul(0x9e37_79b1);
        hash ^ (hash >> 15)
    };
    let hash = columns.iter().fold(0, |hash, columns| match columns {
        Columns::Of(values) => mixed(hash, values[row]),
        Columns::Pairs(values) => mixed(mixed(hash, values[row * 2].to_bits()), values[row * 2 + 1].to_bits()),
    });
    hash as usize
}

fn is_same(columns: &[Columns<'_>], one: usize, other: usize) -> bool {
    columns.iter().all(|columns| match columns {
        Columns::Of(values) => values[one] == values[other],
        Columns::Pairs(values) => {
            values[one * 2].to_bits() == values[other * 2].to_bits()
                && values[one * 2 + 1].to_bits() == values[other * 2 + 1].to_bits()
        }
    })
}
