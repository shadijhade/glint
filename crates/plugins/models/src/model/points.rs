//! Gives points their numbers, and those that are equal the same one. An STL has each corner of each triangle by itself:
//! only once equal ones are joined, it is known which triangles lie next to each other.

use super::small;
use crate::memory::{extend, filled};
use glint_num::nearest_f32;
use glint_plugin::fault::Done;

/// The number of a point that lies nowhere, as one of its coordinates is no number.
pub const NOWHERE: u32 = u32::MAX;

/// What is nearer to 0 than this is 0. A program that makes a round shape gets 1e-16 where it comes back to its begin, and
/// the shape would be open there.
const NEARLY_ZERO: f64 = 1e-9;

/// What the bits of each coordinate are multiplied with, and then all of them, so that near points land far apart.
const MIX: [u32; 4] = [0x9e37_79b1, 0x85eb_ca77, 0xc2b2_ae3d, 0x2c1b_3c6d];

/// How many slots a part begins with.
const FIRST_SLOTS: usize = 1 << 8;

/// The points of a model, while it is put together.
#[derive(Debug, Clone)]
pub struct Points {
    /// Three coordinates for each point. None of them is -0, or no number.
    pub places: Vec<f32>,
    /// The number of a point and 1, in the slot that its hash gives or the next one that is free. 0 is free.
    slots: Vec<u32>,
    /// The points before this one belong to other parts.
    first: usize,
}

impl Default for Points {
    fn default() -> Self {
        Self {
            places: Vec::new(),
            slots: vec![0; FIRST_SLOTS],
            first: 0,
        }
    }
}

impl Points {
    /// How many there are.
    #[must_use]
    pub fn count(&self) -> usize {
        self.places.len() / 3
    }

    /// The number of the point at these coordinates, which is a new one if there was none.
    pub fn add(&mut self, place: [f64; 3]) -> Done<u32> {
        let exact = place.map(|along| {
            if along.abs() < NEARLY_ZERO {
                0.0
            } else {
                nearest_f32(along)
            }
        });
        if !exact.iter().all(|along| along.is_finite()) {
            return Ok(NOWHERE);
        }
        let mask = self.slots.len() - 1;
        let mut slot = hash_of(exact) & mask;
        loop {
            let there = self.slots[slot] as usize;
            if there == 0 {
                break;
            }
            let at = there * 3 - 3;
            if is_same(&self.places[at..at + 3], exact) {
                return Ok(small(there - 1));
            }
            slot = (slot + 1) & mask;
        }
        let number = self.count();
        self.slots[slot] = small(number + 1);
        extend(&mut self.places, &exact)?;
        if (number + 1 - self.first) * 2 > self.slots.len() {
            self.make_room()?;
        }
        Ok(small(number))
    }

    /// From here on, a point is a new one though there is one of another part where it is.
    pub fn begin_part(&mut self) {
        self.first = self.count();
        self.slots.clear();
        self.slots.resize(FIRST_SLOTS, 0);
    }

    fn make_room(&mut self) -> Done {
        let mut slots = filled(self.slots.len() * 2, 0_u32)?;
        let mask = slots.len() - 1;
        for number in self.first..self.count() {
            let at = number * 3;
            let mut slot = hash_of([self.places[at], self.places[at + 1], self.places[at + 2]]) & mask;
            while slots[slot] != 0 {
                slot = (slot + 1) & mask;
            }
            slots[slot] = small(number + 1);
        }
        self.slots = slots;
        Ok(())
    }
}

/// Whether the coordinates in `places` are the `exact` ones. There is only one 0, so the bits say it.
fn is_same(places: &[f32], exact: [f32; 3]) -> bool {
    places.iter().map(|along| along.to_bits()).eq(exact.map(f32::to_bits))
}

fn hash_of(place: [f32; 3]) -> usize {
    let [x, y, z] = place.map(f32::to_bits);
    let sum = x.wrapping_mul(MIX[0]) ^ y.wrapping_mul(MIX[1]) ^ z.wrapping_mul(MIX[2]);
    // The low bits of round numbers are all 0, and only the high ones tell them apart.
    let hash = (sum ^ (sum >> 15)).wrapping_mul(MIX[3]);
    (hash ^ (hash >> 13)) as usize
}
