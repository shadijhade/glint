//! The tables by which ZSTD's streams are read (FSE). Each state has a symbol, and the next bits lead to the next one.

use super::bits::bits_at;
use crate::data::broken::broken;
use glint_plugin::fault::Done;
use std::rc::Rc;

/// A state: its symbol, and the next one, which is a `base` and what the next bits say, which are so many as in `width`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct State {
    pub(super) symbol: u8,
    pub(super) width: u8,
    pub(super) base: u16,
}

/// All states of a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct States {
    /// How many bits the first state takes.
    pub(super) log: u32,
    all: Vec<State>,
}

impl States {
    /// The table in which only one symbol stands.
    pub(super) fn of_one(symbol: u8) -> Self {
        Self {
            log: 0,
            all: vec![State {
                symbol,
                width: 0,
                base: 0,
            }],
        }
    }

    /// The table for symbols with these shares, which fill it. One with -1 is so rare that it has a single state, which needs
    /// all bits.
    pub(super) fn of(shares: &[i32], log: u32) -> Self {
        let size = 1_usize << log;
        let mut symbols = vec![0_u8; size];
        let mut end = size;
        for (symbol, share) in (0_u8..).zip(shares) {
            if *share < 0 {
                end -= 1;
                symbols[end] = symbol;
            }
        }
        // The format spreads the states of a symbol over the table with this step.
        let step = (size >> 1) + (size >> 3) + 3;
        let mut at = 0;
        for (symbol, share) in (0_u8..).zip(shares) {
            for _ in 0..*share {
                symbols[at] = symbol;
                at = (at + step) % size;
                while at >= end && end > 0 {
                    at = (at + step) % size;
                }
            }
        }
        let mut next: Vec<u32> = shares.iter().map(|share| share.unsigned_abs()).collect();
        let states = symbols.iter().map(|symbol| {
            let place = next[usize::from(*symbol)];
            next[usize::from(*symbol)] += 1;
            let width = (log + 1).saturating_sub(32 - place.leading_zeros());
            State {
                symbol: *symbol,
                width: u8::try_from(width).unwrap_or(0),
                base: u16::try_from((place << width) - (1 << log)).unwrap_or(0),
            }
        });
        Self {
            log,
            all: states.collect(),
        }
    }

    /// The state with this number.
    pub(super) fn at(&self, state: usize) -> State {
        self.all.get(state).copied().unwrap_or_default()
    }
}

/// Reads the shares of the symbols, and gives their table and how many bytes they take.
pub(super) fn read_states(bytes: &[u8], most_log: u32, most_symbols: usize) -> Done<(Rc<States>, usize)> {
    let mut at = 0;
    let mut next = |count: u32| {
        let bits = bits_at(bytes, at, count);
        at += count as usize;
        (i32::try_from(bits).unwrap_or(0), at)
    };
    let log = next(4).0.unsigned_abs() + 5;
    if log > most_log {
        return Err(broken());
    }
    let mut shares: Vec<i32> = Vec::new();
    let mut left = 1_i32 << log;
    let mut end = 4;
    while left > 0 {
        // It takes as many bits as the greatest share that is left. The lowest values take one bit less.
        let width = 32 - (left + 1).leading_zeros();
        let short = (1 << width) - 2 - left;
        let mut value = next(width - 1).0;
        if value >= short {
            value += next(1).0 << (width - 1);
            if value >= 1 << (width - 1) {
                value -= short;
            }
        }
        let share = value - 1;
        shares.push(share);
        left -= share.abs();
        // Behind a share of 0, two bits say how many more there are, and if that is 3 so do the next two.
        let mut more = if share == 0 { 3 } else { 0 };
        while more == 3 && shares.len() <= most_symbols {
            more = next(2).0;
            shares.extend((0..more).map(|_| 0));
        }
        end = next(0).1;
        if shares.len() > most_symbols || end > bytes.len() * 8 {
            return Err(broken());
        }
    }
    if left < 0 {
        return Err(broken());
    }
    Ok((Rc::new(States::of(&shares, log)), end.div_ceil(8)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_leads_to_all_others_of_its_share() {
        let states = States::of(&[20, 11, -1], 5);
        let of = |symbol: u8| states.all.iter().filter(|state| state.symbol == symbol).count();
        assert_eq!([of(0), of(1), of(2)], [20, 11, 1]);
        // From the states of a symbol, each other one can be reached.
        for symbol in 0..3 {
            let all: usize = states
                .all
                .iter()
                .filter(|state| state.symbol == symbol)
                .map(|state| 1 << state.width)
                .sum();
            assert_eq!(all, 32);
        }
        assert_eq!(States::of_one(7).at(0).symbol, 7);
        assert!(read_states(&[0xff], 9, 30).is_err() && read_states(&[], 9, 30).is_err());
    }
}
