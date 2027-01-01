//! The sequences of a ZSTD block: how many literals come next, and what is repeated behind them.

use super::super::{add, repeat};
use super::bits::Back;
use super::states::{States, read_states};
use crate::data::broken::broken;
use glint_plugin::fault::Done;
use std::rc::Rc;

/// The tables of a block, which the next one can use again: for lengths of literals, for ways back, and for repeats.
pub(super) type Tables = [Rc<States>; 3];

/// How many more bits the numbers of each range have. The ranges follow one another without a gap.
const LITERALS: [u8; 36] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
];
const REPEATS: [u8; 53] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2,
    3, 3, 4, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
];

/// A number that is a base and some more bits.
#[derive(Clone, Copy, Default)]
struct Range {
    base: usize,
    bits: u8,
}

const fn ranges_of<const COUNT: usize>(first: usize, bits: [u8; COUNT]) -> [Range; COUNT] {
    let mut ranges = [Range { base: 0, bits: 0 }; COUNT];
    let (mut base, mut at) = (first, 0);
    while at < COUNT {
        ranges[at] = Range { base, bits: bits[at] };
        base += 1 << bits[at];
        at += 1;
    }
    ranges
}

static FOR_LITERALS: [Range; 36] = ranges_of(0, LITERALS);
static FOR_REPEATS: [Range; 53] = ranges_of(3, REPEATS);

/// What the format allows and presumes of a table.
struct Kind {
    most_log: u32,
    most_symbols: usize,
    log: u32,
    usual: &'static [i32],
}

const KINDS: [Kind; 3] = [
    Kind {
        most_log: 9,
        most_symbols: 36,
        log: 6,
        usual: &[
            4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 2, 1, 1, 1, 1, 1, -1, -1, -1,
            -1,
        ],
    },
    Kind {
        most_log: 8,
        most_symbols: 32,
        log: 5,
        usual: &[
            1, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1,
        ],
    },
    Kind {
        most_log: 9,
        most_symbols: 53,
        log: 6,
        usual: &[
            1, 4, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
            1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1,
        ],
    },
];

/// Reads the sequences of a `block` from the literals on, and puts out what they say. `backs` has the last three ways back,
/// the newest first. There can't be more than `most` bytes then.
pub(super) fn run_sequences(
    block: &[u8],
    literals: &[u8],
    backs: &mut [usize; 3],
    before: Option<Tables>,
    to: &mut Vec<u8>,
    most: usize,
) -> Done<Option<Tables>> {
    let (count, at) = read_count(block)?;
    if count == 0 {
        add(to, literals, 0, literals.len(), most)?;
        return Ok(before);
    }
    let (tables, at) = read_tables(block, at, before)?;
    let [for_literals, for_back, for_repeats] = &tables;
    let mut stream = Back::new(block.get(at..).ok_or_else(broken)?)?;
    let mut of_literals = stream.next(for_literals.log);
    let mut of_back = stream.next(for_back.log);
    let mut of_repeats = stream.next(for_repeats.log);
    let mut used = 0;
    for index in 0..count {
        let [plain, back, again] = [
            for_literals.at(of_literals),
            for_back.at(of_back),
            for_repeats.at(of_repeats),
        ];
        let way = (1 << back.symbol) + stream.next(back.symbol.into());
        let range = FOR_REPEATS.get(usize::from(again.symbol)).copied().unwrap_or_default();
        let length = range.base + stream.next(range.bits.into());
        let range = FOR_LITERALS.get(usize::from(plain.symbol)).copied().unwrap_or_default();
        let fresh = range.base + stream.next(range.bits.into());

        add(to, literals, used, fresh, most)?;
        used += fresh;
        repeat(to, way_back(way, fresh == 0, backs), length, most)?;

        if index + 1 < count {
            of_literals = usize::from(plain.base) + stream.next(plain.width.into());
            of_repeats = usize::from(again.base) + stream.next(again.width.into());
            of_back = usize::from(back.base) + stream.next(back.width.into());
        }
    }
    if !stream.is_over() {
        return Err(broken());
    }
    add(
        to,
        literals,
        used,
        literals.len().checked_sub(used).ok_or_else(broken)?,
        most,
    )?;
    Ok(Some(tables))
}

/// How far back it goes. The values 1 to 3 mean one of the last ways, or without literals before it the one after that.
fn way_back(value: usize, is_bare: bool, backs: &mut [usize; 3]) -> usize {
    let [first, second, third] = *backs;
    let back = match value.saturating_sub(1) + usize::from(is_bare) {
        _ if value > 3 => value - 3,
        0 => return first,
        1 => {
            *backs = [second, first, third];
            return second;
        }
        2 => third,
        // A way back of 0 leads nowhere, and is found to be broken.
        _ => first.saturating_sub(1),
    };
    *backs = [back, first, second];
    back
}

fn read_count(block: &[u8]) -> Done<(usize, usize)> {
    let byte = |at: usize| block.get(at).copied().map(usize::from).ok_or_else(broken);
    match byte(0)? {
        first @ 0..128 => Ok((first, 1)),
        255 => Ok((byte(1)? + byte(2)? * 256 + 0x7f00, 3)),
        first => Ok(((first - 128) * 256 + byte(1)?, 2)),
    }
}

fn read_tables(block: &[u8], start: usize, before: Option<Tables>) -> Done<(Tables, usize)> {
    let modes = *block.get(start).ok_or_else(broken)?;
    let mut end = start + 1;
    let mut before = before.map(<[Rc<States>; 3]>::into_iter);
    let mut next = |kind: &Kind, mode: u8| -> Done<Rc<States>> {
        let own = before.as_mut().and_then(Iterator::next);
        match mode & 3 {
            0 => Ok(Rc::new(States::of(kind.usual, kind.log))),
            1 => {
                let symbol = *block.get(end).ok_or_else(broken)?;
                end += 1;
                if usize::from(symbol) >= kind.most_symbols {
                    return Err(broken());
                }
                Ok(Rc::new(States::of_one(symbol)))
            }
            2 => {
                let (states, length) =
                    read_states(block.get(end..).ok_or_else(broken)?, kind.most_log, kind.most_symbols)?;
                end += length;
                Ok(states)
            }
            _ => own.ok_or_else(broken),
        }
    };
    let [literals, back, repeats] = &KINDS;
    let tables = [
        next(literals, modes >> 6)?,
        next(back, modes >> 4)?,
        next(repeats, modes >> 2)?,
    ];
    Ok((tables, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_ways_back_have_numbers() {
        let mut backs = [1, 4, 8];
        // The same again and again, each with what the three ways are then.
        for (value, is_bare, back, after) in [
            (1, false, 1, [1, 4, 8]),
            (2, false, 4, [4, 1, 8]),
            (3, false, 8, [8, 4, 1]),
            (13, false, 10, [10, 8, 4]),
            (1, true, 8, [8, 10, 4]),
            (2, true, 4, [4, 8, 10]),
            (3, true, 3, [3, 4, 8]),
        ] {
            assert_eq!(
                (way_back(value, is_bare, &mut backs), backs),
                (back, after),
                "{value}, {is_bare}"
            );
        }
    }

    #[test]
    fn the_ranges_follow_one_another() {
        assert_eq!((FOR_LITERALS[16].base, FOR_LITERALS[35].base), (16, 65_536));
        assert_eq!(
            (FOR_REPEATS[0].base, FOR_REPEATS[32].base, FOR_REPEATS[52].base),
            (3, 35, 65_539)
        );
    }
}
