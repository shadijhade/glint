//! A set of up to sixteen things, one bit each: what [`Want`](super::Want) and [`SumsWant`](super::SumsWant) are
//! made of.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Bits(u16);

impl Bits {
    /// The set of the one thing numbered `bit`.
    pub(super) fn of(bit: u16) -> Bits {
        Bits(1 << bit)
    }

    /// Whether the thing numbered `bit` is in the set.
    pub(super) fn has(self, bit: u16) -> bool {
        self.0 & Bits::of(bit).0 != 0
    }

    /// The set with the thing numbered `bit` in it (`on`) or out of it.
    pub(super) fn set(self, bit: u16, on: bool) -> Bits {
        if on {
            self.union(Bits::of(bit))
        } else {
            self.minus(Bits::of(bit))
        }
    }

    /// Everything in either set.
    pub(super) fn union(self, other: Bits) -> Bits {
        Bits(self.0 | other.0)
    }

    /// What is in this set and not in `other`.
    pub(super) fn minus(self, other: Bits) -> Bits {
        Bits(self.0 & !other.0)
    }

    pub(super) fn is_empty(self) -> bool {
        self.0 == 0
    }
}
