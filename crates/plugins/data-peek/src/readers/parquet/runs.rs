//! Small numbers in runs, as Parquet writes levels and places in a dictionary. A run has either one number that comes again
//! and again, or numbers with only the bits that they need.

use super::bits::{bits_at, groups_at};
use crate::data::blocks::Part;
use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// How many bits a number takes that is as great as this one.
#[must_use]
pub const fn width_of(most: u32) -> u32 {
    32 - most.leading_zeros()
}

/// Reads runs of numbers.
pub struct Runs {
    bytes: Part,
    width: u32,
    at: usize,
    left: usize,
    run: Run,
}

enum Run {
    /// The same number again and again.
    Same(u32),
    /// Different ones, of which the next one begins so many bits behind the beginning.
    Other(usize),
}

impl Runs {
    /// Begins with the first run. Each number has so many bits.
    pub fn new(bytes: Part, width: u32) -> Done<Self> {
        if width > 32 {
            return Err(broken());
        }
        Ok(Self {
            bytes,
            width,
            at: 0,
            left: 0,
            run: Run::Same(0),
        })
    }

    fn begin(&mut self) -> Done {
        let (number, end) = groups_at(&self.bytes, self.at)?;
        let count = usize::try_from(number >> 1).map_err(|_| broken())?;
        let width = self.width as usize;
        if number & 1 == 1 {
            // Different numbers come in groups of eight.
            self.left = count.checked_mul(8).ok_or_else(broken)?;
            self.run = Run::Other(end * 8);
            self.at = count
                .checked_mul(width)
                .and_then(|length| length.checked_add(end))
                .ok_or_else(broken)?;
        } else {
            self.run = Run::Same(small(bits_at(&self.bytes, end * 8, self.width)));
            self.left = count;
            self.at = end + width.div_ceil(8);
            if self.at > self.bytes.len() {
                return Err(broken());
            }
        }
        Ok(())
    }

    /// Puts the next so many numbers behind those in `to`.
    pub fn take(&mut self, count: usize, to: &mut Vec<u32>) -> Done {
        // Where all are the same, they take no bits and can be left out.
        if self.width == 0 {
            to.resize(to.len() + count, 0);
            return Ok(());
        }
        let mut wanted = count;
        while wanted > 0 {
            while self.left == 0 {
                self.begin()?;
            }
            let some = wanted.min(self.left);
            self.left -= some;
            wanted -= some;
            match &mut self.run {
                Run::Same(number) => to.resize(to.len() + some, *number),
                Run::Other(from) => {
                    let width = self.width as usize;
                    // Some programs leave out what only fills up the last group of eight, and nobody asks for that.
                    if *from + some * width > self.bytes.len() * 8 {
                        return Err(broken());
                    }
                    let bytes = &*self.bytes;
                    to.extend((0..some).map(|at| small(bits_at(bytes, *from + at * width, self.width))));
                    *from += some * width;
                }
            }
        }
        Ok(())
    }
}

/// A number of up to 32 bits.
fn small(bits: u64) -> u32 {
    u32::try_from(bits).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_has_one_number_or_different_ones() {
        // Five times 6, then 0 to 7 with three bits each, and twice 1.
        let bytes = [10, 6, 3, 0b1000_1000, 0b1100_0110, 0b1111_1010, 4, 1];
        let mut runs = Runs::new(bytes.to_vec().into(), 3).expect("it is narrow enough");
        let mut all = Vec::new();
        for count in [2, 4, 7, 2] {
            assert_eq!(runs.take(count, &mut all), Ok(()));
        }
        assert_eq!(all, [6, 6, 6, 6, 6, 0, 1, 2, 3, 4, 5, 6, 7, 1, 1]);
        assert!(runs.take(1, &mut all).is_err());
        assert_eq!([0, 1, 2, 3, 4, 255, 256].map(width_of), [0, 1, 2, 2, 3, 8, 9]);
    }

    #[test]
    fn what_goes_on_behind_the_end_is_broken() {
        for bytes in [
            &[10][..],
            &[3, 1],
            &[0xff],
            &[],
            &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1],
        ] {
            let mut runs = Runs::new(bytes.to_vec().into(), 3).expect("it is narrow enough");
            assert!(runs.take(8, &mut Vec::new()).is_err(), "{bytes:?}");
        }
        assert!(Runs::new(vec![1].into(), 33).is_err());
    }
}
