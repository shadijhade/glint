//! The reckoning of a script: `Math.sin`, `Math.atan2`, `Math.cbrt` and the others as the engine has them that ran Glint's
//! plugins when they were scripts, bit for bit. So a seed of the Theme Studio makes what it made there, and a model looks
//! the same to the last pixel.
//!
//! That engine (V8 15.8 in Deno 2.9) hands the sine, cosine and tangent, their inverses, `exp`, `log` and `cbrt` to
//! LLVM's libc. For all of them but `atan` and `atan2` that gives the float nearest to the true value, and so do the
//! functions here, by their own way. A fast way reckons in whole numbers of 128 bits, from a table and a short
//! series, and knows how far off it can be: where that settles the nearest float, it is the answer, which it is for
//! all but a call in some hundred thousand (and for no `acos` next to 1 or -1). Where it does not, the number is
//! reckoned by its series in limbs, to two of them and then to four, until the float is certain. The angles of `asin`
//! and `acos` begin with the platform's own function as a guess, which one step makes certain or the limbs replace,
//! so the answer does not hang on the guess.
//!
//! `atan` and `atan2` follow the method of LLVM libc's quick pass, which is under Apache-2.0 with LLVM exception
//! (`libc/src/math/generic/atan.cpp`, `atan2.cpp` and `atan_utils.h` as LLVM 21 has them, with the pairs of floats of
//! `libc/src/__support/FPUtil/double_double.h`), written anew here, with the constants computed here. That pass
//! reckons in pairs of floats, from a table of 65 angles and a short series, and the engine leaves it at that, so
//! about one angle in twenty million is the float beside the nearest one. Every step shows in the last bit, so the
//! steps here are the same ones in the same order, and this misses where the engine misses. The notice for it is in
//! `THIRD_PARTY_LICENSES.md`.
//!
//! The engine also departs from the nearest float with tiny arguments of `sin`, `tan` and `atan`, and with points of
//! `atan2` next to an axis, and this does as it does. `Math.hypot` is the engine's own sum. `Math.pow` and `Math.tanh`
//! are the C runtime's there and here.

use std::cmp::Ordering;
use std::sync::LazyLock;

/// How many limbs the longest numbers have.
const MOST: usize = 4;

/// 2 / pi behind the point: 1536 bits of it, the first limb first.
const TWO_OVER_PI: [u64; 24] = [
    0xA2F9_836E_4E44_1529,
    0xFC27_57D1_F534_DDC0,
    0xDB62_9599_3C43_9041,
    0xFE51_63AB_DEBB_C561,
    0xB724_6E3A_424D_D2E0,
    0x0649_2EEA_09D1_921C,
    0xFE1D_EB1C_B129_A73E,
    0xE882_35F5_2EBB_4484,
    0xE99C_7026_B45F_7E41,
    0x3991_D639_8353_39F4,
    0x9C84_5F8B_BDF9_283B,
    0x1FF8_97FF_DE05_980F,
    0xEF2F_118B_5A0A_6D1F,
    0x6D36_7ECF_27CB_09B7,
    0x4F46_3F66_9E5F_EA2D,
    0x7527_BAC7_EBE5_F17B,
    0x3D07_39F7_8A52_92EA,
    0x6BFB_5FB1_1F8D_5D08,
    0x5603_3046_FC7B_6BAB,
    0xF0CF_BC20_9AF4_361D,
    0xA9E3_9161_5EE6_1B08,
    0x6599_855F_14A0_6840,
    0x8DFF_D880_4D73_2731,
    0x0606_1556_CA73_A8C9,
];

/// pi / 2 as a [`Fix`] of all limbs.
const HALF_PI: [u64; MOST] = [
    0x0105_DF53_1D89_CD91,
    0x9481_2704_4533_E63A,
    0x6263_3145_C06E_0E68,
    0x6487_ED51_10B4_611A,
];

/// The natural logarithm of 2 as a [`Fix`] of all limbs.
const LN_2: [u64; MOST] = [
    0x6283_45D6_E2EA_BE8A,
    0xD03C_D0C9_9CA6_2D8B,
    0xF278_ECE6_00FC_BDAB,
    0x2C5C_85FD_F473_DE6A,
];

/// 1 / ln 2 with two bits before the point, the lowest limb first.
const ONE_OVER_LN_2: [u64; 6] = [
    0x126C_97BA_E0B5_F059,
    0xEF0E_21FB_AA8B_B66B,
    0x4592_8B36_68D0_9923,
    0x75AB_BD54_6EB4_AD2C,
    0xDF43_FF68_348E_9F44,
    0x5C55_1D94_AE0B_F85D,
];

/// pi / 2 as the nearest float.
const QUARTER_TURN: f64 = f64::from_bits(0x3FF9_21FB_5444_2D18);
/// pi as the nearest float.
const HALF_TURN: f64 = f64::from_bits(0x4009_21FB_5444_2D18);
/// What pi / 2 is more than its nearest float.
const QUARTER_TURN_REST: f64 = f64::from_bits(0x3C91_A626_3314_5C07);
/// What pi is more than its nearest float.
const HALF_TURN_REST: f64 = f64::from_bits(0x3CA1_A626_3314_5C07);
/// The cube root of 2 as the nearest float.
const CUBE_ROOT_OF_2: f64 = f64::from_bits(0x3FF4_28A2_F98D_728B);
/// The cube root of 4 as the nearest float.
const CUBE_ROOT_OF_4: f64 = f64::from_bits(0x3FF9_65FE_A53D_6E3D);
/// 2 to the power of -54.
const SLIVER: f64 = f64::from_bits(0x3C90_0000_0000_0000);

/// 1 / k! for k up to 60, each a [`Fix`] of all limbs.
static INVERSE_FACTORIALS: LazyLock<[[u64; MOST]; 61]> = LazyLock::new(|| {
    let mut all = [[0; MOST]; 61];
    let mut last = Fix::<MOST>::one();
    for (count, entry) in (0_u64..).zip(all.iter_mut()) {
        if count > 1 {
            last = last.over(count);
        }
        *entry = last.0;
    }
    all
});

/// The lower and the upper half of a wide number.
#[expect(clippy::cast_possible_truncation, reason = "each half is cut to its own 64 bits")]
const fn halves(wide: u128) -> (u64, u64) {
    (wide as u64, (wide >> 64) as u64)
}

/// A whole number as the nearest float.
#[expect(clippy::cast_precision_loss, reason = "the nearest float is what is asked for")]
const fn float_of(whole: u64) -> f64 {
    whole as f64
}

/// A float from 0 up to 2^63 as a whole number: what is behind its point is dropped.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the float is above 0 and below 2^63"
)]
const fn whole_of(float: f64) -> u64 {
    float as u64
}

/// 2 to a power that a float with a leading one can have.
fn two_to(power: i32) -> f64 {
    debug_assert!((-1022..=1023).contains(&power), "no such power of two: {power}");
    f64::from_bits(u64::from((power + 1023).cast_unsigned()) << 52)
}

/// A float above 0 as whole digits × 2^power.
fn parts(size: f64) -> (u64, i32) {
    let bits = size.to_bits();
    let field = i32::try_from((bits >> 52) & 0x7FF).unwrap_or(0);
    let digits = bits & 0x000F_FFFF_FFFF_FFFF;
    if field == 0 {
        (digits, -1074)
    } else {
        (digits | (1 << 52), field - 1075)
    }
}

/// Whether two floats are the same number (and no `NaN`).
#[expect(clippy::float_cmp, reason = "the very same number is asked for")]
fn same(one: f64, other: f64) -> bool {
    one == other
}

/// `limbs` (the lowest first) moved `bits` places down. What falls off the end is dropped.
fn shift_down(limbs: &mut [u64], bits: u32) {
    let whole = usize::try_from(bits / 64).unwrap_or(usize::MAX);
    let part = bits % 64;
    for at in 0..limbs.len() {
        let low = limbs.get(at.saturating_add(whole)).copied().unwrap_or(0);
        let high = limbs
            .get(at.saturating_add(whole).saturating_add(1))
            .copied()
            .unwrap_or(0);
        limbs[at] = if part == 0 {
            low
        } else {
            (low >> part) | (high << (64 - part))
        };
    }
}

/// `limbs` (the lowest first) moved `bits` places up. What falls off the end is dropped.
fn shift_up(limbs: &mut [u64], bits: u32) {
    let whole = usize::try_from(bits / 64).unwrap_or(usize::MAX);
    let part = bits % 64;
    for at in (0..limbs.len()).rev() {
        let high = at.checked_sub(whole).map_or(0, |from| limbs[from]);
        let low = at.checked_sub(whole.saturating_add(1)).map_or(0, |from| limbs[from]);
        limbs[at] = if part == 0 {
            high
        } else {
            (high << part) | (low >> (64 - part))
        };
    }
}

/// How many zero bits `limbs` (the lowest first) begin with at their upper end.
fn zeros_above(limbs: &[u64]) -> u32 {
    let mut zeros = 0;
    for limb in limbs.iter().rev() {
        if *limb != 0 {
            return zeros + limb.leading_zeros();
        }
        zeros += 64;
    }
    zeros
}

/// The places behind the point of a [`Fix`] of so many limbs.
const fn places(limbs: usize) -> i32 {
    match limbs {
        2 => 126,
        3 => 190,
        _ => 254,
    }
}

/// A number from 0 up to 4 in `N` limbs of 64 bits, the lowest first: two bits before the point, the rest behind
/// it. What a reckoning drops is less than one of its last place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fix<const N: usize>([u64; N]);

impl<const N: usize> Fix<N> {
    /// 0.
    const ZERO: Self = Self([0; N]);

    /// 1.
    fn one() -> Self {
        let mut limbs = [0; N];
        limbs[N - 1] = 1 << 62;
        Self(limbs)
    }

    /// A number of all limbs, cut to these.
    fn cut(long: &[u64; MOST]) -> Self {
        let mut limbs = [0; N];
        limbs.copy_from_slice(&long[MOST - N..]);
        Self(limbs)
    }

    /// `digits` × 2^`power`, as far as the limbs reach.
    fn of(digits: u64, power: i32) -> Self {
        let mut limbs = [0; N];
        limbs[0] = digits;
        let place = power + places(N);
        if place >= 0 {
            shift_up(&mut limbs, place.unsigned_abs());
        } else {
            shift_down(&mut limbs, place.unsigned_abs());
        }
        Self(limbs)
    }

    /// Whether it is 0.
    fn is_zero(self) -> bool {
        self.0.iter().all(|limb| *limb == 0)
    }

    /// Which of two is larger.
    fn order(self, other: Self) -> Ordering {
        self.0.iter().rev().cmp(other.0.iter().rev())
    }

    /// The sum of two, which is below 4.
    fn plus(self, other: Self) -> Self {
        let mut limbs = self.0;
        let mut carry = false;
        for (limb, more) in limbs.iter_mut().zip(other.0) {
            (*limb, carry) = limb.carrying_add(more, carry);
        }
        Self(limbs)
    }

    /// This less `other`, which is not larger.
    fn minus(self, other: Self) -> Self {
        let mut limbs = self.0;
        let mut borrow = false;
        for (limb, less) in limbs.iter_mut().zip(other.0) {
            (*limb, borrow) = limb.borrowing_sub(less, borrow);
        }
        Self(limbs)
    }

    /// The product of two, which is below 4.
    fn times(self, other: Self) -> Self {
        let mut wide = [0_u64; 2 * MOST];
        for (at, one) in self.0.into_iter().enumerate() {
            let mut carry = 0;
            for (to, two) in other.0.into_iter().enumerate() {
                (wide[at + to], carry) = one.carrying_mul_add(two, wide[at + to], carry);
            }
            wide[at + N] = carry;
        }
        // The product has four bits before the point: the upper half of it, two places up.
        let mut limbs = [0; N];
        for (at, limb) in limbs.iter_mut().enumerate() {
            *limb = (wide[at + N] << 2) | (wide[at + N - 1] >> 62);
        }
        Self(limbs)
    }

    /// This divided by a whole number.
    fn over(self, by: u64) -> Self {
        let mut limbs = self.0;
        let mut rest = 0;
        for limb in limbs.iter_mut().rev() {
            let wide = (u128::from(rest) << 64) | u128::from(*limb);
            *limb = halves(wide / u128::from(by)).0;
            rest = halves(wide % u128::from(by)).0;
        }
        Self(limbs)
    }

    /// This halved `bits` times.
    fn down(self, bits: u32) -> Self {
        let mut limbs = self.0;
        shift_down(&mut limbs, bits);
        Self(limbs)
    }

    /// This doubled `bits` times, which is below 4.
    fn up(self, bits: u32) -> Self {
        let mut limbs = self.0;
        shift_up(&mut limbs, bits);
        Self(limbs)
    }

    /// Roughly this, as a float.
    fn rough(self) -> f64 {
        if self.is_zero() {
            return 0.0;
        }
        let zeros = zeros_above(&self.0);
        let top = self.up(zeros).0[N - 1];
        float_of(top) * two_to(1 - i32::try_from(zeros).unwrap_or(0)) * two_to(-63)
    }
}

/// A [`Fix`] with a sign.
#[derive(Debug, Clone, Copy)]
struct Signed<const N: usize> {
    /// Whether it is below 0.
    negative: bool,
    /// How far it is from 0.
    size: Fix<N>,
}

impl<const N: usize> Signed<N> {
    /// The sum of two.
    fn plus(self, other: Self) -> Self {
        if self.negative == other.negative {
            return Self {
                negative: self.negative,
                size: self.size.plus(other.size),
            };
        }
        match self.size.order(other.size) {
            Ordering::Less => Self {
                negative: other.negative,
                size: other.size.minus(self.size),
            },
            _ => Self {
                negative: self.negative,
                size: self.size.minus(other.size),
            },
        }
    }

    /// This less `other`.
    fn minus(self, other: Self) -> Self {
        self.plus(Self {
            negative: !other.negative,
            size: other.size,
        })
    }

    /// The product of two.
    fn times(self, other: Self) -> Self {
        Self {
            negative: self.negative != other.negative,
            size: self.size.times(other.size),
        }
    }

    /// Roughly this, as a float.
    fn rough(self) -> f64 {
        if self.negative {
            -self.size.rough()
        } else {
            self.size.rough()
        }
    }
}

/// A number as digits × 2^power with its sign, the digits from 1 up to 2: as exact at 2^-60 as at 1.
#[derive(Debug, Clone, Copy)]
struct Real<const N: usize> {
    /// Whether it is below 0.
    negative: bool,
    /// From 1 up to 2.
    digits: Fix<N>,
    /// The power of two that the digits are times.
    power: i32,
}

impl<const N: usize> Real<N> {
    /// `digits` × 2^`power` for digits from 1/2 up to 4.
    fn of(digits: Fix<N>, power: i32) -> Self {
        let top = digits.0[N - 1];
        let (digits, power) = if top >> 63 == 1 {
            (digits.down(1), power + 1)
        } else if top >> 62 == 1 {
            (digits, power)
        } else {
            (digits.up(1), power - 1)
        };
        Self {
            negative: false,
            digits,
            power,
        }
    }

    /// The same with the other sign, if `flipped`.
    fn flipped(self, flipped: bool) -> Self {
        Self {
            negative: self.negative != flipped,
            ..self
        }
    }

    /// The same as a number of fixed places, which it has when it is below 4.
    fn fixed(self) -> Signed<N> {
        let size = if self.power > 0 {
            self.digits.up(self.power.unsigned_abs())
        } else {
            self.digits.down(self.power.unsigned_abs())
        };
        Signed {
            negative: self.negative,
            size,
        }
    }

    /// Roughly this, as a float.
    fn rough(self) -> f64 {
        let size = self.digits.rough() * two_to(self.power.clamp(-1000, 1000));
        if self.negative { -size } else { size }
    }
}

/// The float nearest to a number, if what is known of the number settles that: all but `doubt` of its second limb
/// from the top. Without a doubt every limb counts.
fn nearest<const N: usize>(real: &Real<N>, doubt: Option<u64>) -> Option<f64> {
    let sign = u64::from(real.negative) << 63;
    // A float below 2^-1022 has fewer digits: as many as reach down to 2^-1074.
    let missing = (-1022 - real.power).max(0);
    if missing > 53 {
        return Some(f64::from_bits(sign));
    }
    let top = real.digits.0[N - 1];
    let below = real.digits.0[N - 2];
    let cut = 10 + missing.unsigned_abs();
    let kept = top >> cut;
    let rest = top & ((1 << cut) - 1);
    let half = 1 << (cut - 1);
    let up = if let Some(doubt) = doubt {
        if (rest == half && below <= doubt) || (rest == half - 1 && below >= u64::MAX - doubt) {
            return None;
        }
        rest >= half
    } else {
        let more = below != 0 || real.digits.0[..N - 2].iter().any(|limb| *limb != 0);
        rest > half || (rest == half && (more || kept & 1 == 1))
    };
    let field = if missing > 0 {
        0
    } else {
        u64::try_from(real.power + 1023).unwrap_or(0)
    };
    if field >= 0x7FF {
        return Some(f64::from_bits(sign | 0x7FF0_0000_0000_0000));
    }
    // The leading one of the digits adds itself to the field, and so does a carry out of them.
    let bits = if missing > 0 {
        kept
    } else {
        (field << 52) + (kept - (1 << 52))
    };
    Some(f64::from_bits(sign | (bits + u64::from(up))))
}

/// How many terms of a series are reckoned so that what is left out is below the last place.
const fn terms(limbs: usize, short: usize, long: usize) -> usize {
    if limbs <= 2 { short } else { long }
}

/// digits × 2^power (a number above 0) in quarter turns: how many whole ones there are, and what is left to the
/// nearest whole one as `(left, power)`, which is left × 2^power radians with `left` from 1 up to 2. `back` says
/// that the nearest whole one is the next one, and what is left lies before it.
fn quarters<const N: usize>(digits: u64, power: i32) -> (u64, Fix<N>, i32, bool) {
    let count = N + 3;
    // The bits of 2/pi that count: those above 2^2 give whole turns only.
    let first = usize::try_from((power - 2).max(0)).unwrap_or(0);
    let (limb, bit) = (first / 64, first % 64);
    let mut wide = [0_u64; MOST + 4];
    let mut carry = 0;
    for (at, place) in wide.iter_mut().enumerate().take(count) {
        let from = limb + count - 1 - at;
        let high = TWO_OVER_PI.get(from).copied().unwrap_or(0);
        let low = TWO_OVER_PI.get(from + 1).copied().unwrap_or(0);
        let window = if bit == 0 {
            high
        } else {
            (high << bit) | (low >> (64 - bit))
        };
        (*place, carry) = window.carrying_mul(digits, carry);
    }
    wide[count] = carry;
    if power < 2 {
        shift_down(&mut wide[..=count], (2 - power).unsigned_abs());
    }
    // Now the two bits before the point are the quarter, and the rest of `count` limbs is what is left of it.
    let part = &mut wide[..count];
    let mut quarter = part[count - 1] >> 62;
    part[count - 1] &= (1 << 62) - 1;
    let back = part[count - 1] >> 61 == 1;
    if back {
        quarter += 1;
        let mut carry = true;
        for limb in part.iter_mut() {
            (*limb, carry) = (!*limb).carrying_add(0, carry);
        }
        part[count - 1] &= (1 << 62) - 1;
    }
    if part.iter().all(|limb| *limb == 0) {
        return (quarter, Fix::one(), -i32::MAX / 2, back);
    }
    let zeros = zeros_above(part);
    shift_up(part, zeros - 1);
    let mut limbs = [0; N];
    limbs.copy_from_slice(&part[count - N..]);
    let left = Real::of(
        Fix(limbs).times(Fix::cut(&HALF_PI)),
        1 - i32::try_from(zeros).unwrap_or(0),
    );
    (quarter, left.digits, left.power, back)
}

/// The sine and the cosine of digits × 2^power, a number above 0.
fn turned<const N: usize>(digits: u64, power: i32) -> (Real<N>, Real<N>) {
    let rough = float_of(digits) * two_to(power.clamp(-1000, 900));
    let (quarter, left, down, back) = if rough < 0.75 {
        let zeros = digits.leading_zeros();
        let mut limbs = [0; N];
        limbs[N - 1] = (digits << zeros) >> 1;
        limbs[N - 2] = (digits << zeros) << 63;
        (0, Fix(limbs), 63 + power - i32::try_from(zeros).unwrap_or(0), false)
    } else {
        quarters::<N>(digits, power)
    };
    // The angle that is left is `left` × 2^`down`, at most pi / 4.
    let halvings = down.unsigned_abs().saturating_mul(2);
    let square = left.times(left).down(halvings);
    let table = &*INVERSE_FACTORIALS;
    let count = terms(N, 17, 28);
    let mut cosine = Fix::<N>::cut(&table[2 * count]);
    let mut share = Fix::<N>::cut(&table[2 * count + 1]);
    for term in (0..count).rev() {
        cosine = Fix::cut(&table[2 * term]).minus(square.times(cosine));
        share = Fix::cut(&table[2 * term + 1]).minus(square.times(share));
    }
    let sine = Real::of(left.times(share), down).flipped(back);
    let cosine = Real::of(cosine, 0);
    match quarter & 3 {
        0 => (sine, cosine),
        1 => (cosine, sine.flipped(true)),
        2 => (sine.flipped(true), cosine.flipped(true)),
        _ => (cosine.flipped(true), sine),
    }
}

/// e to the power of ±digits × 2^power, for a power below 2^11.
fn raised<const N: usize>(negative: bool, digits: u64, power: i32) -> Real<N> {
    // The power in halvings of 2: so many whole ones, and a part of one.
    let mut wide = [0_u64; 7];
    let mut carry = 0;
    for (limb, constant) in wide.iter_mut().zip(ONE_OVER_LN_2) {
        (*limb, carry) = constant.carrying_mul(digits, carry);
    }
    wide[6] = carry;
    shift_down(&mut wide, (382 - places(N) - power).unsigned_abs());
    let whole = i32::try_from((wide[N - 1] >> 62) | ((wide[N] & 0xFFFF) << 2)).unwrap_or(0);
    let mut limbs = [0; N];
    limbs.copy_from_slice(&wide[..N]);
    limbs[N - 1] &= (1 << 62) - 1;
    let mut part = Fix(limbs);
    let mut doublings = whole;
    if negative {
        doublings = -whole;
        if !part.is_zero() {
            part = Fix::one().minus(part);
            doublings -= 1;
        }
    }
    // e to a sixteenth of the part by its series, and that squared four times.
    let small = part.times(Fix::cut(&LN_2)).down(4);
    let table = &*INVERSE_FACTORIALS;
    let count = terms(N, 18, 33);
    let mut sum = Fix::<N>::cut(&table[count]);
    for term in (0..count).rev() {
        sum = Fix::cut(&table[term]).plus(small.times(sum));
    }
    for _ in 0..4 {
        sum = sum.times(sum);
    }
    Real::of(sum, doublings)
}

/// The upper half of the product of two whole numbers.
fn upper_of(one: u64, other: u64) -> u64 {
    halves(u128::from(one) * u128::from(other)).1
}

/// The upper half of the product of two numbers of two limbs each. It is less than three too small.
fn upper_product(one: u128, other: u128) -> u128 {
    let (one_low, one_high) = halves(one);
    let (other_low, other_high) = halves(other);
    let aside =
        ((u128::from(one_high) * u128::from(other_low)) >> 64) + ((u128::from(one_low) * u128::from(other_high)) >> 64);
    u128::from(one_high) * u128::from(other_high) + aside
}

/// The first 64 bits behind the point of a number up to 1 that has two bits before its point.
fn behind(fixed: u128) -> u64 {
    u64::try_from(fixed >> 62).unwrap_or(u64::MAX)
}

/// The number of two limbs.
const fn joined(high: u64, low: u64) -> u128 {
    ((high as u128) << 64) | low as u128
}

/// Roughly a number with two bits before the point, as a float: its upper limb.
fn rough_of(fixed: u128) -> f64 {
    float_of(halves(fixed).1) * two_to(-62)
}

/// A small difference between two numbers with two bits before the point, as a float. `None` when it is not small.
fn small(apart: i128) -> Option<f64> {
    let short = i64::try_from(apart >> 14).ok()?;
    let size = float_of(short.unsigned_abs()) * two_to(-112);
    Some(if short < 0 { -size } else { size })
}

/// A float above 0 as digits × 2^power, the digits 53 bits with a one first.
fn whole_parts(size: f64) -> (u64, i32) {
    let (digits, power) = parts(size);
    let zeros = digits.leading_zeros() - 11;
    (digits << zeros, power - zeros.cast_signed())
}

/// A number as the fast ways have it: nearly right, and it is known by how much it can be wrong.
#[derive(Debug, Clone, Copy)]
struct Near {
    /// Whether it is below 0.
    negative: bool,
    /// How far it is from 0, with two bits before the point, as a [`Fix`] of two limbs has them.
    size: u128,
    /// How many last places it can be off.
    doubt: u64,
    /// Whether these are last places of the number written from its first digit, and not from the point.
    by_its_size: bool,
    /// How many times the number is doubled besides.
    doublings: i32,
}

impl Near {
    /// The same with the other sign, if `flipped`.
    fn flipped(self, flipped: bool) -> Self {
        Self {
            negative: self.negative != flipped,
            ..self
        }
    }

    /// How many last places the number can be off once it is moved up until its first digit is the top bit. `None`
    /// for a number so small that this is not known.
    fn doubt_at_top(self) -> Option<u128> {
        let up = if self.by_its_size { 1 } else { self.size.leading_zeros() };
        (up <= 60).then_some(u128::from(self.doubt) << up.min(60))
    }

    /// The float nearest to the number that this is near, if that is certain.
    fn float(self) -> Option<f64> {
        if self.size == 0 {
            return None;
        }
        let zeros = self.size.leading_zeros();
        let digits = self.size << zeros;
        let power = 1 - zeros.cast_signed() + self.doublings;
        // 53 bits are kept. What is left of the number must be clear of the middle between two floats by more than
        // the doubt, and the doubt less than a quarter of a float's last place: then the float is the same for all
        // that the number can be, also where a power of two lies between.
        let doubt = self.doubt_at_top()?;
        let rest = digits & ((1 << 75) - 1);
        if rest.abs_diff(1 << 74) <= doubt || doubt >> 73 != 0 {
            return None;
        }
        if !(-1022..=1023).contains(&power) {
            return self.far(digits, power, doubt);
        }
        // The first digit adds itself to the power's field, and so does a carry out of the digits.
        let top = halves(digits).1;
        let field = u64::from((power + 1022).cast_unsigned());
        let bits = (field << 52) + (top >> 11) + ((top >> 10) & 1);
        Some(f64::from_bits(bits | (u64::from(self.negative) << 63)))
    }

    /// The same for a number too large for a float, or too small for one with all its digits.
    #[cold]
    fn far(self, digits: u128, power: i32, doubt: u128) -> Option<f64> {
        let real = Real {
            negative: self.negative,
            digits: Fix(halves(digits >> 1).into()),
            power,
        };
        nearest(&real, Some(u64::try_from(doubt).ok()?))
    }
}

/// The sine and the cosine of every 256th up to 201 of them (a little over pi / 4), two bits before the point.
static SWINGS: LazyLock<[(u128, u128); 202]> = LazyLock::new(|| {
    let mut all = [(0, 1 << 126); 202];
    for (nth, entry) in (0_u64..).zip(all.iter_mut()).skip(1) {
        let (sine, cosine) = turned::<MOST>(nth, -8);
        *entry = (shortened(sine.fixed().size), shortened(cosine.fixed().size));
    }
    all
});

/// A number of all limbs as the nearest one of two limbs.
fn shortened(long: Fix<MOST>) -> u128 {
    joined(long.0[MOST - 1], long.0[MOST - 2]) + u128::from(long.0[MOST - 3] >> 63)
}

/// How many last places the fast sine and cosine can be off from the point: 2^-75.
const SWING_DOUBT: u64 = 1 << 51;
/// How many last places the fast sine of a small angle can be off from its first digit: 2^-76 of itself.
const SLIGHT_DOUBT: u64 = 1 << 50;
/// pi / 2 with two bits before the point.
const HALF_PI_SHORT: u128 = joined(HALF_PI[MOST - 1], HALF_PI[MOST - 2]);

/// An angle as the fast way has taken it apart: the whole quarter turns, the 256th below what is left of them,
/// and what is left of that with what its sine and cosine need of it.
#[derive(Debug, Clone, Copy)]
struct Turn {
    /// How many quarter turns the angle is nearest to.
    quarter: u64,
    /// Whether the angle lies before that many quarter turns, and not after them.
    back: bool,
    /// Which 256th what is left begins with.
    index: usize,
    /// What is left of that 256th, two bits before the point.
    rest: u128,
    /// By how much of itself the sine of the rest is less than the rest, × 2^16 as 64 bits behind the point.
    less: u64,
    /// By how much the cosine of the rest is less than 1, × 2^16 as 64 bits behind the point.
    bend: u64,
}

impl Turn {
    /// digits × 2^power, a number from 2^-28, taken apart. Not within 2^-40 of a whole quarter turn: there the
    /// slow way is the one.
    fn of(digits: u64, power: i32) -> Option<Self> {
        // Below 201 / 256 the angle is what is left of it.
        let direct = power < -53 || (power == -53 && digits < 201 << 45);
        let (quarter, back, angle) = if direct {
            (
                0,
                false,
                u128::from(digits).checked_shl((126 + power).try_into().ok()?)?,
            )
        } else {
            // 190 bits behind the point of the angle in quarter turns, and the two before it: the bits of 2 / pi
            // that count begin where the product with them stops being whole turns.
            let from = usize::try_from(power - 2 + 64).ok()?;
            let limb = |nth: usize| {
                if nth == 0 {
                    0
                } else {
                    TWO_OVER_PI.get(nth - 1).copied().unwrap_or(0)
                }
            };
            let (first, bit) = (from / 64, from % 64);
            let window = |nth: usize| (limb(first + nth) << bit) | ((limb(first + nth + 1) >> 1) >> (63 - bit));
            let (low, carry) = window(2).carrying_mul(digits, 0);
            let (middle, carry) = window(1).carrying_mul(digits, carry);
            let top = window(0).wrapping_mul(digits).wrapping_add(carry);
            // Past the middle of a quarter turn the next one is nearer: what is left lies before it.
            let back = (top >> 61) & 1 == 1;
            let quarter = (top >> 62) + u64::from(back);
            let flip = if back { u64::MAX } else { 0 };
            let (low, carry) = (low ^ flip).carrying_add(0, back);
            let (middle, carry) = (middle ^ flip).carrying_add(0, carry);
            let upper = (top ^ flip).wrapping_add(u64::from(carry)) & (u64::MAX >> 2);
            let left = (u128::from(upper) << 66) | (u128::from(middle) << 2) | u128::from(low >> 62);
            if left >> 88 == 0 {
                return None;
            }
            (quarter, back, upper_product(left, HALF_PI_SHORT))
        };
        let index = usize::try_from(angle >> 118).ok()?;
        let rest = angle & ((1 << 118) - 1);
        // The square of the rest × 2^16, and the two series in it, each term 2^16 times the next.
        let square = {
            let short = halves(rest >> 54).0;
            upper_of(short, short)
        };
        let less =
            (u64::MAX / 6) - (upper_of(square, (u64::MAX / 120) - (upper_of(square, u64::MAX / 5040) >> 16)) >> 16);
        let bend = (1 << 63) - (upper_of(square, (u64::MAX / 24) - (upper_of(square, u64::MAX / 720) >> 16)) >> 16);
        Some(Self {
            quarter,
            back,
            index,
            rest,
            less: upper_of(square, less),
            bend: upper_of(square, bend),
        })
    }

    /// The sine of what is left of the quarter turns, or its cosine.
    fn part(&self, cosine: bool, negative: bool) -> Option<Near> {
        let (sine_here, cosine_here) = SWINGS.get(self.index).copied()?;
        let (main, side) = if cosine {
            (cosine_here, sine_here)
        } else {
            (sine_here, cosine_here)
        };
        // sin(a + r) = sin a + cos a × r × (1 - less) - sin a × bend, and
        // cos(a + r) = cos a - sin a × r × (1 - less) - cos a × bend.
        let across = upper_product(side, self.rest << 8) << 2;
        let turned = (across >> 8) - ((u128::from(behind(across)) * u128::from(self.less)) >> 26);
        let bent = (u128::from(behind(main)) * u128::from(self.bend)) >> 18;
        let slight = self.index == 0 && !cosine;
        Some(Near {
            negative,
            size: if cosine { main - turned } else { main + turned } - bent,
            doubt: if slight { SLIGHT_DOUBT } else { SWING_DOUBT },
            by_its_size: slight,
            doublings: 0,
        })
    }

    /// The sine of the angle.
    fn sine(&self) -> Option<Near> {
        let odd = self.quarter & 1 == 1;
        self.part(odd, (self.quarter & 2 == 2) != (self.back && !odd))
    }

    /// The cosine of the angle.
    fn cosine(&self) -> Option<Near> {
        let odd = self.quarter & 1 == 1;
        self.part(!odd, ((self.quarter + 1) & 2 == 2) != (self.back && odd))
    }
}

/// One number over another.
fn ratio(top: &Near, bottom: &Near) -> Option<Near> {
    if top.size == 0 || bottom.size == 0 {
        return None;
    }
    let (above, below) = (top.size.leading_zeros(), bottom.size.leading_zeros());
    let (over, under) = (top.size << above, bottom.size << below);
    // 2^190 over `under` from floats, which gives 52 bits of it, and one step that doubles them:
    // rough × (2 - under × rough).
    let rough = whole_of(two_to(126) / float_of(halves(under).1));
    let (low, high) = halves(under);
    let off = (1_u128 << 126)
        .wrapping_sub(u128::from(high) * u128::from(rough))
        .wrapping_sub((u128::from(low) * u128::from(rough)) >> 64)
        .cast_signed()
        >> 16;
    let turned = (u128::from(rough) << 64).wrapping_add_signed((i128::from(rough) * off) >> 46);
    let doubt = top.doubt_at_top()? + bottom.doubt_at_top()? + (1 << 24);
    Some(Near {
        negative: top.negative != bottom.negative,
        size: upper_product(over, turned),
        doubt: u64::try_from(doubt).ok()?,
        by_its_size: true,
        doublings: below.cast_signed() - above.cast_signed() + top.doublings - bottom.doublings,
    })
}

/// e to every 256th up to 177 of them (a little under the logarithm of 2), two bits before the point.
static GROWTHS: LazyLock<[u128; 178]> = LazyLock::new(|| {
    let mut all = [1 << 126; 178];
    for (nth, entry) in (0_u64..).zip(all.iter_mut()).skip(1) {
        *entry = shortened(raised::<MOST>(false, nth, -8).fixed().size);
    }
    all
});

/// How many last places the fast power of e can be off: 2^-74.
const GROWTH_DOUBT: u64 = 1 << 52;
/// 2^64 over 720, 120, 24 and 6: what the terms of e's series are divided by.
const GROWTH_PARTS: [u64; 4] = [u64::MAX / 720, u64::MAX / 120, u64::MAX / 24, u64::MAX / 6];
/// The logarithm of 2 with two bits before the point.
const LN_2_SHORT: u128 = joined(LN_2[MOST - 1], LN_2[MOST - 2]);

/// e to the power of ±digits × 2^power the fast way, for a power from 2^-54 up to 2^10.
fn grown(negative: bool, digits: u64, power: i32) -> Option<Near> {
    // The power in halvings of 2: so many whole ones, and 128 bits of what is left of one.
    let down = u32::try_from(-2 - power).ok().filter(|down| (1..128).contains(down))?;
    let (low, carry) = ONE_OVER_LN_2[4].carrying_mul(digits, 0);
    let (middle, top) = ONE_OVER_LN_2[5].carrying_mul(digits, carry);
    let above = joined(top, middle);
    let (whole, mut part) = if down < 64 {
        (above >> (64 + down), (above << (64 - down)) | u128::from(low >> down))
    } else {
        (0, above >> (down - 64))
    };
    let mut doublings = i32::try_from(whole).ok()?;
    if negative {
        if part == 0 {
            return None;
        }
        part = part.wrapping_neg();
        doublings = -doublings - 1;
    }
    let left = upper_product(part, LN_2_SHORT);
    let table = GROWTHS.get(usize::try_from(left >> 118).ok()?).copied()?;
    let rest = left & ((1 << 118) - 1);
    // e^r = 1 + r + r² × (1/2 + r/6 + r²/24 + ...), each term 2^8 times the next.
    let short = halves(rest >> 54).0;
    let mut series = u64::MAX / 5040;
    for part in GROWTH_PARTS {
        series = part + (upper_of(short, series) >> 8);
    }
    series = (1 << 63) + (upper_of(short, series) >> 8);
    let across = upper_product(table, rest << 8) << 2;
    let bent = (u128::from(halves(across >> 63).0) * u128::from(upper_of(short, series))) >> 17;
    Some(Near {
        negative: false,
        size: table + (across >> 8) + bent,
        doubt: GROWTH_DOUBT,
        by_its_size: false,
        doublings,
    })
}

/// For each 256th that a number from 1 up to 2 can begin with: a whole number of 512ths that is near 1 over such a
/// number, and the logarithm of 512 over it, two bits before the point.
static LOGS: LazyLock<[(u64, u128); 256]> = LazyLock::new(|| {
    // The logarithms of 512 over 512, 511, ... 256, each from the one before:
    // ln(q / (q - 1)) = 2 atanh(1 / (2q - 1)), by its series.
    let mut logs = [0_u128; 257];
    let mut sum = Fix::<MOST>::ZERO;
    for (under, log) in (0_u64..).zip(logs.iter_mut()).skip(1) {
        let slope = Fix::<MOST>::one().over(2 * (513 - under) - 1);
        let square = slope.times(slope);
        let (mut power, mut series) = (slope, slope);
        for odd in (3..32).step_by(2) {
            power = power.times(square);
            series = series.plus(power.over(odd));
        }
        sum = sum.plus(series.up(1));
        *log = shortened(sum);
    }
    logs[256] = LN_2_SHORT;
    let mut all = [(512, 0); 256];
    for (nth, entry) in (0_usize..).zip(all.iter_mut()).skip(1) {
        let over = 513 + 2 * nth;
        let near = ((1 << 19) + over) / (2 * over);
        *entry = (u64::try_from(near).unwrap_or(256), logs[512 - near]);
    }
    all
});

/// 2^64 over 8, 7, ... 3, and a half: what the terms of the logarithm's series are divided by.
const LOG_PARTS: [u64; 7] = [
    u64::MAX / 8,
    u64::MAX / 7,
    u64::MAX / 6,
    u64::MAX / 5,
    u64::MAX / 4,
    u64::MAX / 3,
    1 << 63,
];
/// How many last places the fast logarithm can be off from the point, where it is 2^10 times its digits: 2^-76.
const LOG_DOUBT: u64 = 1 << 40;
/// How many last places the fast logarithm of a number next to 1 can be off from its first digit: 2^-68 of itself.
const SLIGHT_LOG_DOUBT: u64 = 1 << 58;

/// The natural logarithm of a float above 0 the fast way.
fn logged(x: f64) -> Option<Near> {
    let (digits, power) = whole_parts(x);
    let doublings = power + 52;
    // x is 2^doublings × (512 / near) × (1 + z) with a small z, which is exact: its logarithm is the sum of three.
    let (near, log) = LOGS.get(usize::try_from((digits >> 44) & 0xFF).ok()?).copied()?;
    let product = digits * near;
    let below = product < 1 << 61;
    let off = product.abs_diff(1 << 61);
    let (straight, bent) = if off == 0 {
        (0, 0)
    } else {
        // ln(1 + z) = z - z² × (1/2 - z/3 + z²/4 - ...), with z written from its first digit.
        let lead = off.leading_zeros();
        let (short, down) = (off << lead, lead.checked_sub(3).filter(|down| *down >= 8)?);
        let mut series = u64::MAX / 9;
        for part in LOG_PARTS {
            let term = upper_of(short, series) >> down;
            series = if below { part + term } else { part - term };
        }
        let bent = (u128::from(upper_of(short, short)) * u128::from(series))
            .checked_shr(2 + 2 * down)
            .unwrap_or(0);
        (u128::from(off) << 65, bent)
    };
    let part = if below { straight + bent } else { straight - bent };
    let whole = i128::from(doublings) * (LN_2_SHORT >> 10).cast_signed() + (log >> 10).cast_signed();
    if whole == 0 {
        return Some(Near {
            negative: below,
            size: part,
            doubt: SLIGHT_LOG_DOUBT,
            by_its_size: true,
            doublings: 0,
        });
    }
    let sum = whole
        + if below {
            -(part >> 10).cast_signed()
        } else {
            (part >> 10).cast_signed()
        };
    Some(Near {
        negative: sum < 0,
        size: sum.unsigned_abs(),
        doubt: LOG_DOUBT,
        by_its_size: false,
        doublings: 10,
    })
}

/// A guessed angle with what the guess is off by.
#[derive(Debug, Clone, Copy)]
struct Step {
    /// The guess.
    guess: f64,
    /// What it is off by, nearly.
    more: f64,
    /// All but how much of that is known.
    doubt: f64,
}

impl Step {
    /// The step `aside / along` from a guess, where `aside` is known to all but `slack`. `None` for a step that is
    /// no small part of the guess.
    fn of(guess: f64, aside: f64, along: f64, slack: f64) -> Option<Self> {
        let step = aside / along;
        if step.is_nan() || step.abs() > guess * two_to(-30) {
            return None;
        }
        // What the straight line of the step leaves out is below its square over `along`, and the floats that
        // reckon it are off by far less than a 2^30th of it.
        let doubt = (slack + step * step) / along.min(1.0) + step.abs() * two_to(-30);
        Some(Self {
            guess,
            more: step,
            doubt,
        })
    }

    /// The float nearest to the angle, if that is certain.
    fn settled(self) -> Option<f64> {
        sure(stepped(self.guess, self.more, self.doubt))
    }
}

/// The float of a step, if no edge of it is in doubt.
fn sure((float, edge): (f64, Option<bool>)) -> Option<f64> {
    match edge {
        None => Some(float),
        Some(_) => None,
    }
}

/// The sine and the cosine of a guessed angle the fast way.
fn swung(guess: f64) -> Option<(Near, Near)> {
    if guess.is_nan() || guess < two_to(-28) || guess >= 4.0 {
        return None;
    }
    let (digits, power) = parts(guess);
    let turn = Turn::of(digits, power)?;
    Some((turn.sine()?, turn.cosine()?))
}

/// A float from 2^-55 up to 1 with two bits before the point.
fn fixed_of(size: f64) -> Option<u128> {
    let (digits, power) = parts(size);
    Some(u128::from(digits) << u32::try_from(126 + power).ok().filter(|up| *up < 75)?)
}

/// The angle whose sine is `high`, from 2^-26 up to 1, from a guess of it.
fn asin_step(high: f64) -> Option<Step> {
    let guess = high.asin();
    let (sine, cosine) = swung(guess)?;
    let along = rough_of(cosine.size);
    if along < two_to(-12) || sine.negative || cosine.negative {
        return None;
    }
    let aside = small(fixed_of(high)?.cast_signed() - sine.size.cast_signed())?;
    let slack = if sine.by_its_size {
        guess * two_to(-75)
    } else {
        two_to(-74)
    };
    Step::of(guess, aside, along, slack)
}

/// The angle whose cosine is `x`, between -1 and 1, from a guess of it.
fn acos_step(x: f64) -> Option<Step> {
    let guess = x.acos();
    let (sine, cosine) = swung(guess)?;
    let along = rough_of(sine.size);
    if along < two_to(-4) || sine.negative {
        return None;
    }
    let (have, aim) = (cosine.size.cast_signed(), fixed_of(x.abs())?.cast_signed());
    let aside = small(if cosine.negative { -have } else { have } - if x < 0.0 { -aim } else { aim })?;
    Step::of(guess, aside, along, two_to(-74))
}

/// The tangent of digits × 2^power the fast way.
fn tan_fast(negative: bool, digits: u64, power: i32) -> Option<f64> {
    let turn = Turn::of(digits, power)?;
    ratio(&turn.sine()?, &turn.cosine()?)?.flipped(negative).float()
}

/// `Math.hypot`: how far the point with these coordinates is from 0, as the engine sums it.
#[must_use]
pub fn hypot(parts: &[f64]) -> f64 {
    let mut largest = 0.0_f64;
    let mut is_unknown = false;
    for part in parts {
        if part.is_nan() {
            is_unknown = true;
        } else if part.abs() > largest {
            largest = part.abs();
        }
    }
    if largest.is_infinite() {
        return f64::INFINITY;
    }
    if is_unknown {
        return f64::NAN;
    }
    if largest == 0.0 {
        return 0.0;
    }
    let (mut sum, mut compensation) = (0.0, 0.0);
    for part in parts {
        let share = part.abs() / largest;
        let summand = share * share - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * largest
}

/// `Math.hypot` of two: how far the point (x, y) is from 0.
#[must_use]
pub fn hypot2(x: f64, y: f64) -> f64 {
    hypot(&[x, y])
}

/// `Math.sin`: the float nearest to the sine of an angle in radians.
#[must_use]
pub fn sin(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    if x.abs() < two_to(-26) {
        // The engine's way with an angle this small. It is the angle itself, unless the product is too small to be
        // held: then the last bit can go.
        return if x == 0.0 { x } else { x * -SLIVER + x };
    }
    let (digits, power) = parts(x.abs());
    Turn::of(digits, power)
        .and_then(|turn| turn.sine()?.flipped(x < 0.0).float())
        .unwrap_or_else(|| swing_slowly(false, x < 0.0, digits, power))
}

/// `Math.cos`: the float nearest to the cosine of an angle in radians.
#[must_use]
pub fn cos(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    if x.abs() < two_to(-27) {
        return 1.0;
    }
    let (digits, power) = parts(x.abs());
    Turn::of(digits, power)
        .and_then(|turn| turn.cosine()?.float())
        .unwrap_or_else(|| swing_slowly(true, false, digits, power))
}

/// The sine of digits × 2^power, or its cosine, by the series: to two limbs, and to all when those do not settle
/// it.
#[cold]
#[inline(never)]
fn swing_slowly(cosine: bool, negative: bool, digits: u64, power: i32) -> f64 {
    let pick = |(sine, other): (Real<2>, Real<2>)| if cosine { other } else { sine.flipped(negative) };
    nearest(&pick(turned::<2>(digits, power)), Some(1 << 12)).unwrap_or_else(|| {
        let (sine, other) = turned::<MOST>(digits, power);
        nearest(&if cosine { other } else { sine.flipped(negative) }, None).unwrap_or(f64::NAN)
    })
}

/// `Math.exp`: the float nearest to e to the power of `x`.
#[must_use]
pub fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x >= 710.0 {
        return f64::INFINITY;
    }
    if x <= -746.0 {
        return 0.0;
    }
    if x.abs() < SLIVER {
        return 1.0;
    }
    let (digits, power) = parts(x.abs());
    grown(x < 0.0, digits, power)
        .and_then(Near::float)
        .unwrap_or_else(|| raise_slowly(x < 0.0, digits, power))
}

/// e to the power of ±digits × 2^power by the series: to two limbs, and to all when those do not settle it.
#[cold]
#[inline(never)]
fn raise_slowly(negative: bool, digits: u64, power: i32) -> f64 {
    nearest(&raised::<2>(negative, digits, power), Some(1 << 14))
        .unwrap_or_else(|| nearest(&raised::<MOST>(negative, digits, power), None).unwrap_or(f64::NAN))
}

/// What `near + step` is as a float when `step` is known to all but `doubt`: the float nearest to the sum, and, when
/// the sum may lie beyond an edge of that float, whether that edge is the one above it.
fn stepped(near: f64, step: f64, doubt: f64) -> (f64, Option<bool>) {
    let next = near + step;
    let rest = (near - next) + step;
    let above = rest > 0.0;
    let gap = if above {
        next.next_up() - next
    } else {
        next - next.next_down()
    };
    (next, (rest.abs() + doubt >= gap / 2.0).then_some(above))
}

/// The number halfway between a float above 0 and the float next to it, above or below, as whole digits × 2^power.
fn edge(float: f64, above: bool) -> (u64, i32) {
    let (digits, power) = parts(float);
    let (other_digits, other_power) = parts(if above { float.next_up() } else { float.next_down() });
    let least = power.min(other_power);
    let sum = (digits << (power - least).unsigned_abs()) + (other_digits << (other_power - least).unsigned_abs());
    (sum, least - 1)
}

/// The float on the side of an edge on which a number lies: `float` or the one next to it.
fn beside(float: f64, above: bool, beyond: bool) -> f64 {
    match (above, beyond) {
        (true, true) => float.next_up(),
        (false, true) => float.next_down(),
        _ => float,
    }
}

/// The square root of a number from 1/2 up to 4.
fn root<const N: usize>(of: Fix<N>) -> Fix<N> {
    // One over the root, each time twice as many digits of it: z (3 - of z²) / 2.
    let (digits, power) = parts(1.0 / of.rough().sqrt());
    let mut inverse = Fix::<N>::of(digits, power);
    let three = Fix::<N>::of(3, 0);
    for _ in 0..N {
        inverse = inverse.times(three.minus(of.times(inverse.times(inverse)))).down(1);
    }
    of.times(inverse)
}

/// A point of the circle of 1, above the line of 0, whose angle is asked for.
enum Point {
    /// The point that is this high, on the right: (√(1 - up²), up).
    High(f64),
    /// The point that is this far across: (across, √(1 - across²)).
    Wide(f64),
}

impl Point {
    /// (across, up) to `N` limbs.
    fn at<const N: usize>(&self) -> (Signed<N>, Signed<N>) {
        let plain = |negative: bool, size: Fix<N>| Signed { negative, size };
        match *self {
            Self::High(up) => {
                let (digits, power) = parts(up);
                let up = Fix::of(digits, power);
                (plain(false, Self::other(up)), plain(false, up))
            }
            Self::Wide(across) => {
                let (digits, power) = parts(across.abs());
                let size = Fix::of(digits, power);
                (plain(across < 0.0, size), plain(false, Self::other(size)))
            }
        }
    }

    /// The other coordinate of a point of the circle of 1: √(1 - one²) = √((1 - one)(1 + one)).
    fn other<const N: usize>(one: Fix<N>) -> Fix<N> {
        let less = Fix::one().minus(one);
        // 1 - one as digits from 1 up to 2 that are halved so many times: an even number of times, for the root.
        let mut halvings = zeros_above(&less.0) - 1;
        let mut product = less.up(halvings).times(Fix::one().plus(one));
        if halvings % 2 == 1 {
            product = product.down(1);
            halvings -= 1;
        }
        root(product).down(halvings / 2)
    }

    /// Roughly the angle of the point: where the search for it begins.
    fn rough(&self) -> f64 {
        let (across, up) = self.at::<2>();
        let (wide, high) = (across.size.rough(), up.size.rough());
        let (least, most) = if high < wide { (high, wide) } else { (wide, high) };
        // The tangent of a quarter of the angle to the nearer axis, which the series takes well.
        let mut slope = least / most;
        slope /= 1.0 + (1.0 + slope * slope).sqrt();
        slope /= 1.0 + (1.0 + slope * slope).sqrt();
        let square = slope * slope;
        let mut sum = 0.0;
        for odd in [15.0, 13.0, 11.0, 9.0, 7.0, 5.0, 3.0, 1.0] {
            sum = 1.0 / odd - square * sum;
        }
        let small = 4.0 * slope * sum;
        let steep = if high > wide { QUARTER_TURN - small } else { small };
        if across.negative { HALF_TURN - steep } else { steep }
    }

    /// The float nearest to the angle of the point, by the series: a guess made better until a step from it is
    /// small, and then the side of the float's edge on which the angle lies, should the step not settle it.
    #[cold]
    #[inline(never)]
    fn turn(&self) -> f64 {
        let mut near = self.rough();
        for _ in 0..8 {
            let (across, up) = self.at::<2>();
            let (digits, power) = parts(near);
            let (sine, cosine) = turned::<2>(digits, power);
            let (sine, cosine) = (sine.fixed(), cosine.fixed());
            // The point turned back by `near`: what is left of its angle is small, and its tangent is aside / along.
            let aside = up.times(cosine).minus(across.times(sine));
            let along = across.times(cosine).plus(up.times(sine));
            let slope = aside.rough() / along.rough();
            let step = slope - slope * slope * slope / 3.0;
            if step.abs() > near * two_to(-30) {
                near += step;
                continue;
            }
            let (float, doubted) = stepped(near, step, two_to(-112) + step.abs() * two_to(-38));
            return doubted.map_or(float, |above| {
                let (digits, power) = edge(float, above);
                let (across, up) = self.at::<MOST>();
                let (sine, cosine) = turned::<MOST>(digits, power);
                let aside = up.times(cosine.fixed()).minus(across.times(sine.fixed()));
                beside(float, above, aside.negative != above)
            });
        }
        near
    }
}

/// `Math.asin`: the float nearest to the angle whose sine is `x`.
#[must_use]
pub fn asin(x: f64) -> f64 {
    let size = x.abs();
    if x.is_nan() || size > 1.0 {
        return f64::NAN;
    }
    if size < two_to(-26) {
        return x;
    }
    if same(size, 1.0) {
        return QUARTER_TURN.copysign(x);
    }
    asin_step(size)
        .and_then(Step::settled)
        .unwrap_or_else(|| Point::High(size).turn())
        .copysign(x)
}

/// `Math.acos`: the float nearest to the angle whose cosine is `x`.
#[must_use]
pub fn acos(x: f64) -> f64 {
    let size = x.abs();
    if x.is_nan() || size > 1.0 {
        return f64::NAN;
    }
    if size < two_to(-55) {
        return QUARTER_TURN;
    }
    if same(size, 1.0) {
        return if x > 0.0 { 0.0 } else { HALF_TURN };
    }
    acos_step(x)
        .and_then(Step::settled)
        .unwrap_or_else(|| Point::Wide(x).turn())
}

/// 1 / 3 as the nearest float.
const THIRD: f64 = f64::from_bits(0x3FD5_5555_5555_5555);
/// 1 / 5 as the nearest float.
const FIFTH: f64 = f64::from_bits(0x3FC9_9999_9999_999A);
/// 1 / 7 as the nearest float.
const SEVENTH: f64 = f64::from_bits(0x3FC2_4924_9249_2492);
/// 1 / 9 as the nearest float.
const NINTH: f64 = f64::from_bits(0x3FBC_71C7_1C71_C71C);
/// 1 / 64.
const SIXTY_FOURTH: f64 = f64::from_bits(0x3F90_0000_0000_0000);
/// 2^27 + 1: what a float is multiplied by to be cut in two.
const CUTTER: f64 = f64::from_bits(0x41A0_0000_0200_0000);
/// 2^64.
const FAR_UP: f64 = f64::from_bits(0x43F0_0000_0000_0000);
/// 2^-64.
const FAR_DOWN: f64 = f64::from_bits(0x3BF0_0000_0000_0000);

/// The angles whose tangents are the 64ths up to 1: of each the bits of its nearest float, and of the float nearest to
/// what that one leaves of it.
const SLOPE_ANGLES: [(u64, u64); 65] = [
    (0x0000_0000_0000_0000, 0x0000_0000_0000_0000),
    (0x3F8F_FF55_5BBB_729B, 0xBC22_20C3_9D4D_FF50),
    (0x3F9F_FD55_BBA9_7625, 0xBC35_EC43_1444_912C),
    (0x3FA7_FB81_8430_DA2A, 0xBC08_6EF8_F794_F105),
    (0x3FAF_F55B_B72C_FDEA, 0xBC3C_934D_86D2_3F1D),
    (0x3FB3_F59F_0E7C_559D, 0x3C5A_C4CE_285D_F847),
    (0x3FB7_EE18_2602_F10F, 0xBC5C_FB65_4C0C_3D98),
    (0x3FBB_E39E_BE6F_07C3, 0x3C5F_7B8F_29A0_5987),
    (0x3FBF_D5BA_9AAC_2F6E, 0xBC4C_D376_8676_0C17),
    (0x3FC1_E1FA_FB04_3727, 0xBC4B_4859_14DA_CF8C),
    (0x3FC3_D6EE_E8C6_626C, 0x3C66_1A3B_0CE9_281B),
    (0x3FC5_C981_1E3E_C26A, 0xBC50_54AB_2C01_0F3D),
    (0x3FC7_B97B_4BCE_5B02, 0x3C53_47B0_B4F8_81CA),
    (0x3FC9_A6A8_E96C_8626, 0x3C4C_F601_E7B4_348E),
    (0x3FCB_90D7_5292_60A2, 0x3C21_7B10_D2E0_E5AB),
    (0x3FCD_77D5_DF20_5736, 0x3C6C_648D_1534_597E),
    (0x3FCF_5B75_F92C_80DD, 0x3C68_AB6E_3CF7_AFBD),
    (0x3FD0_9DC5_97D8_6362, 0x3C76_2E47_390C_B865),
    (0x3FD1_8BF5_A30B_F178, 0x3C63_0CA4_748B_1BF9),
    (0x3FD2_7837_2057_EF46, 0xBC70_77CD_D36D_FC81),
    (0x3FD3_6277_3707_EBCC, 0xBC69_63A5_44B6_72D8),
    (0x3FD4_4AA4_36C2_AF0A, 0xBC75_D5E4_3C55_B3BA),
    (0x3FD5_30AD_9951_CD4A, 0xBC62_5664_8088_4082),
    (0x3FD6_1484_0309_CFE2, 0xBC7A_7257_1571_1F00),
    (0x3FD6_F619_41E4_DEF1, 0xBC7C_63AA_E6F6_E918),
    (0x3FD7_D560_4B63_B3F7, 0x3C76_9C88_5C2B_249A),
    (0x3FD8_B24D_394A_1B25, 0x3C7B_6D0B_A374_8FA8),
    (0x3FD9_8CD5_454D_6B18, 0x3C79_E6C9_88FD_0A77),
    (0x3FDA_64EE_C3CC_23FD, 0xBC72_4DEC_1B50_B7FF),
    (0x3FDB_3A91_1DA6_5C6C, 0x3C7A_E187_B1CA_5040),
    (0x3FDC_0DB4_C94E_C9F0, 0xBC7C_C1CE_7093_4C34),
    (0x3FDC_DE53_432C_1351, 0xBC7A_2CFA_4418_F1AD),
    (0x3FDD_AC67_0561_BB4F, 0x3C7A_2B7F_222F_65E2),
    (0x3FDE_77EB_7F17_5A34, 0x3C70_E53D_C1BF_3435),
    (0x3FDF_40DD_0B54_1418, 0xBC6A_3992_DC38_2A23),
    (0x3FE0_039C_73C1_A40C, 0xBC8B_32C9_49C9_D593),
    (0x3FE0_657E_94DB_30D0, 0xBC7D_5B49_5F63_49E6),
    (0x3FE0_C614_5B5B_43DA, 0x3C59_74FA_13B5_404F),
    (0x3FE1_255D_9BFB_D2A9, 0xBC52_BDAE_E1C0_EE35),
    (0x3FE1_835A_88BE_7C13, 0x3C8C_621C_EC00_C301),
    (0x3FE1_E00B_ABDE_FEB4, 0xBC59_28DF_287A_668F),
    (0x3FE2_3B71_E2CC_9E6A, 0x3C6C_421C_9F38_224E),
    (0x3FE2_958E_5930_8E31, 0xBC70_9E73_B0C6_C087),
    (0x3FE2_EE62_8406_CBCA, 0x3C8C_5D5E_9FF0_CF8D),
    (0x3FE3_45F0_1CCE_37BB, 0x3C81_0211_37C7_1102),
    (0x3FE3_9C39_1CD4_171A, 0xBC82_3043_31D8_BF46),
    (0x3FE3_F13F_B89E_96F4, 0x3C7E_CF8B_4926_44F0),
    (0x3FE4_4506_5B79_5B56, 0xBC7F_76D0_163F_79C8),
    (0x3FE4_978F_A326_9EE1, 0x3C72_419A_87F2_A458),
    (0x3FE4_E8DE_5BB6_EC04, 0x3C84_A33D_BEB3_796C),
    (0x3FE5_38F5_7B89_061F, 0xBC81_BB74_ABDA_520C),
    (0x3FE5_87D8_1F73_2FBB, 0xBC75_E5C9_D8C5_A950),
    (0x3FE5_D589_8716_9B18, 0x3C60_028E_4BC5_E7CA),
    (0x3FE6_220D_115D_7B8E, 0xBC62_B785_350E_E8C1),
    (0x3FE6_6D66_3923_E087, 0xBC76_EA6F_EBE8_BBBA),
    (0x3FE6_B798_920B_3D99, 0xBC8A_8038_6188_C50E),
    (0x3FE7_00A7_C578_4634, 0xBC78_C34D_25AA_DEF6),
    (0x3FE7_4897_8FBA_8E0F, 0x3C47_B2A6_1658_84A1),
    (0x3FE7_8F6B_BD5D_315E, 0x3C84_06A0_8980_3740),
    (0x3FE7_D528_289F_A093, 0x3C85_6082_1E2F_3AA9),
    (0x3FE8_19D0_B715_8A4D, 0xBC7B_F762_29D3_B917),
    (0x3FE8_5D69_576C_C2C5, 0x3C66_B66E_7FC8_B8C3),
    (0x3FE8_9FF5_FF57_F1F8, 0xBC85_5B9A_5E17_7A1B),
    (0x3FE8_E17A_A99C_C05E, 0xBC7E_C182_AB04_2F61),
    (0x3FE9_21FB_5444_2D18, 0x3C81_A626_3314_5C07),
];

/// A number in two floats: one near it, and what that one leaves of it.
#[derive(Debug, Clone, Copy)]
struct Pair {
    /// The float near the number.
    float: f64,
    /// What the float leaves of the number.
    rest: f64,
}

impl Pair {
    /// Nothing.
    const NONE: Self = Self { float: 0.0, rest: 0.0 };
    /// pi / 2.
    const QUARTER: Self = Self {
        float: QUARTER_TURN,
        rest: QUARTER_TURN_REST,
    };
    /// pi.
    const HALF: Self = Self {
        float: HALF_TURN,
        rest: HALF_TURN_REST,
    };

    /// The sum of two floats, all of it, where the first is not the smaller one in size.
    fn sum(more: f64, less: f64) -> Self {
        let float = more + less;
        Self {
            float,
            rest: less - (float - more),
        }
    }

    /// The product of two floats: all of it, unless that is too small to be held. Each float is cut in two that
    /// multiply without loss, and the four products are taken off the float of the whole one in the engine's order,
    /// which shows where something is lost.
    fn product(one: f64, other: f64) -> Self {
        let (one_high, one_low) = halved(one);
        let (other_high, other_low) = halved(other);
        let float = one * other;
        let first = one_high * other_high - float;
        let second = one_high * other_low + first;
        let third = one_low * other_high + second;
        Self {
            float,
            rest: one_low * other_low + third,
        }
    }

    /// The same number below 0, or above it.
    fn flipped(self) -> Self {
        Self {
            float: -self.float,
            rest: -self.rest,
        }
    }

    /// The sum of two numbers, of which the first is not the smaller one in size.
    fn plus(self, other: Self) -> Self {
        let sum = Self::sum(self.float, other.float);
        Self::sum(sum.float, sum.rest + (self.rest + other.rest))
    }

    /// This number over another: the float of the quotient, and what that leaves of this number, over the other.
    fn over(self, by: Self) -> Self {
        let inverse = 1.0 / by.float;
        let float = self.float * inverse;
        let taken = Self::product(by.float, -float);
        let taken_low = Self::product(by.rest, -float);
        let left = (self.float + taken.float) + taken.rest;
        let left_low = (self.rest + taken_low.float) + taken_low.rest;
        Self {
            float,
            rest: inverse * (left + left_low),
        }
    }
}

/// A float in two parts of half its digits each.
fn halved(float: f64) -> (f64, f64) {
    let spread = CUTTER * float;
    let high = spread + (float - spread);
    (high, float - high)
}

/// The angle of a slope of at most 1 / 128 in size: the slope less a third of its cube and so on to its ninth power.
/// The float of the slope stays as it is, and all else is the rest.
fn slight_angle(slope: Pair) -> Pair {
    let square = slope.float * slope.float;
    let low = square * FIFTH - THIRD;
    let high = square * NINTH - SEVENTH;
    let cube = square * slope.float;
    let fourth = square * square;
    let series = fourth * high + low;
    let own = (fourth - square) * slope.rest + slope.rest;
    Pair {
        float: slope.float,
        rest: cube * series + own,
    }
}

/// The angle whose tangent is `nth` 64ths: a whole number of them, up to 64.
fn known_angle(nth: f64) -> Pair {
    let place = usize::try_from(whole_of(nth)).unwrap_or(0);
    let (float, rest) = SLOPE_ANGLES.get(place).copied().unwrap_or((0, 0));
    Pair {
        float: f64::from_bits(float),
        rest: f64::from_bits(rest),
    }
}

/// The angle of a slope from 2^-26 up to 1: the angle of the nearest 64th, which is known, and the small one from
/// there to the slope.
fn flat_angle(slope: f64) -> f64 {
    let nth = (64.0 * slope).round_ties_even();
    let near = nth * SIXTY_FOURTH;
    // The slope between the two: (slope - near) / (1 + slope × near).
    let along = slope * near + 1.0;
    let product = Pair::product(slope, near);
    let bottom = Pair {
        float: along,
        rest: ((1.0 - along) + product.float) + product.rest,
    };
    let top = Pair {
        float: slope - near,
        rest: 0.0,
    };
    let more = slight_angle(top.over(bottom));
    let known = known_angle(nth);
    let sum = Pair::sum(known.float, more.float);
    sum.float + (sum.rest + (known.rest + more.rest))
}

/// The angle of a slope from 1 up to 2^53: a quarter turn less the angle of 1 over the slope, which is found as
/// that of a slope up to 1 is.
fn steep_angle(slope: f64) -> f64 {
    let nth = (64.0 * (1.0 / slope)).round_ties_even();
    let near = nth * SIXTY_FOURTH;
    // The slope between 1 over this one and the nearest 64th: (1 - slope × near) / (slope + near).
    let along = 1.0 - slope * near;
    let product = Pair::product(slope, near);
    let top = Pair {
        float: along,
        rest: ((1.0 - along) - product.float) - product.rest,
    };
    let more = slight_angle(top.over(Pair::sum(slope, near)));
    let known = known_angle(nth);
    let first = Pair::sum(QUARTER_TURN, -known.float);
    let second = Pair::sum(first.float, -more.float);
    second.float + ((second.rest + (first.rest - more.rest)) + (QUARTER_TURN_REST - known.rest))
}

/// `Math.atan`: the angle whose tangent is `x`, by the engine's steps, which nearly always end at the nearest float.
#[must_use]
pub fn atan(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let size = x.abs();
    if size < two_to(-26) {
        // The engine's way with a number this small, which is not always the nearest float.
        return if x == 0.0 { x } else { -SLIVER * x + x };
    }
    if size >= two_to(53) {
        return QUARTER_TURN.copysign(x);
    }
    let turn = if size < 1.0 {
        flat_angle(size)
    } else {
        steep_angle(size)
    };
    turn.copysign(x)
}

/// The power of two of a float above 0, as its bits hold it.
fn field(size: f64) -> u64 {
    size.to_bits() >> 52
}

/// The angle between the line of 0 and the point (most, least): both above 0, `least` not the larger one, neither
/// more than 2^54 times the other nor near the ends of what a float can be.
fn low_angle(least: f64, most: f64) -> Pair {
    let nth = (64.0 * least / most).round_ties_even();
    let near = nth * SIXTY_FOURTH;
    // The slope between that of the point and the nearest 64th: (least - most × near) / (most + least × near).
    let raised = Pair::product(least, near);
    let spread = Pair::product(most, near);
    let top = Pair::sum(least - spread.float, -spread.rest);
    let mut bottom = Pair::sum(most, raised.float);
    bottom.rest += raised.rest;
    known_angle(nth).plus(slight_angle(top.over(bottom)))
}

/// `Math.atan2`: the angle of the point (x, y), from -pi to pi, by the engine's steps, which nearly always end at the
/// nearest float.
#[must_use]
pub fn atan2(y: f64, x: f64) -> f64 {
    if y.is_nan() || x.is_nan() {
        return f64::NAN;
    }
    let (up, wide) = (y.abs(), x.abs());
    if up == 0.0 || wide == 0.0 || up.is_infinite() || wide.is_infinite() {
        let turn = if up == 0.0 || (wide.is_infinite() && up.is_finite()) {
            if x.is_sign_negative() { HALF_TURN } else { 0.0 }
        } else if up.is_infinite() && wide.is_infinite() {
            if x < 0.0 {
                3.0 * (HALF_TURN / 4.0)
            } else {
                HALF_TURN / 4.0
            }
        } else {
            QUARTER_TURN
        };
        return turn.copysign(y);
    }
    let (upright, left) = (wide < up, x < 0.0);
    let (mut least, mut most) = if upright { (wide, up) } else { (up, wide) };
    // A point with a coordinate near the ends of what a float can be is moved to where the steps lose nothing.
    let (tiny, huge) = (field(least) < 128, field(most) > 0x7FF - 128);
    if tiny {
        least *= FAR_UP;
        if !huge {
            most *= FAR_UP;
        }
    } else if huge {
        least *= FAR_DOWN;
        most *= FAR_DOWN;
    }
    let turn = if field(most) - field(least) > 54 {
        // The engine's way with a point this near an axis: the axis and the slope to it.
        let slope = least / most;
        match (upright, left) {
            (false, false) => slope,
            (false, true) => HALF_TURN + (HALF_TURN_REST - slope),
            (true, false) => QUARTER_TURN + (QUARTER_TURN_REST - slope),
            (true, true) => QUARTER_TURN + (QUARTER_TURN_REST + slope),
        }
    } else {
        let part = low_angle(least, most);
        let whole = match (upright, left) {
            (false, false) => Pair::NONE.plus(part),
            (false, true) => Pair::HALF.plus(part.flipped()),
            (true, false) => Pair::QUARTER.plus(part.flipped()),
            (true, true) => Pair::QUARTER.plus(part),
        };
        whole.float + whole.rest
    };
    // Below the line of 0 the engine takes the angle from 0, so that one too small to be held is 0 and not -0.
    if y < 0.0 { 0.0 - turn } else { turn }
}

/// `Math.tan`: the float nearest to the tangent of an angle in radians.
#[must_use]
pub fn tan(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    if x.abs() < two_to(-27) {
        // The engine's way with an angle this small, as the sine has it.
        return if x == 0.0 { x } else { x * SLIVER + x };
    }
    let (digits, power) = parts(x.abs());
    tan_fast(x < 0.0, digits, power).unwrap_or_else(|| tan_slowly(x < 0.0, digits, power))
}

/// Whether one number is further from 0 than another.
fn larger<const N: usize>(one: &Real<N>, other: &Real<N>) -> bool {
    match one.power.cmp(&other.power) {
        Ordering::Equal => one.digits.order(other.digits) == Ordering::Greater,
        order => order == Ordering::Greater,
    }
}

/// The tangent of ±digits × 2^power by the series: the sine over the cosine as floats, made better until a step
/// from it is small, and then the side of the float's edge on which the tangent lies, should the step not settle it.
#[cold]
#[inline(never)]
fn tan_slowly(negative: bool, digits: u64, power: i32) -> f64 {
    let (sine, cosine) = turned::<2>(digits, power);
    let negative = negative != (sine.negative != cosine.negative);
    let mut near = (sine.rough() / cosine.rough()).abs();
    for _ in 0..4 {
        // sine - near × cosine over near × cosine: by how much of itself `near` is off.
        let (near_digits, near_power) = parts(near);
        let product = Real::of(
            Fix::of(near_digits, -52).times(cosine.digits),
            near_power + 52 + cosine.power,
        );
        let shift = sine.power - product.power;
        if shift.abs() > 1 {
            break;
        }
        let ours = if shift == 1 {
            sine.digits.up(1)
        } else {
            sine.digits.down(shift.unsigned_abs())
        };
        let apart = Signed {
            negative: false,
            size: ours,
        }
        .minus(Signed {
            negative: false,
            size: product.digits,
        });
        let step = near * (apart.rough() / product.digits.rough());
        if step.abs() > near * two_to(-30) {
            near += step;
            continue;
        }
        let (float, doubted) = stepped(near, step, near * two_to(-110) + step.abs() * two_to(-38));
        let found = doubted.map_or(float, |above| {
            let (edge_digits, edge_power) = edge(float, above);
            let (sine, cosine) = turned::<MOST>(digits, power);
            let zeros = edge_digits.leading_zeros();
            let edge = Fix::of(edge_digits << zeros, -63);
            let product = Real::of(
                edge.times(cosine.digits),
                edge_power + 63 - zeros.cast_signed() + cosine.power,
            );
            beside(float, above, larger(&sine, &product) == above)
        });
        return if negative { -found } else { found };
    }
    f64::NAN
}

/// The natural logarithm of 2 as the nearest float.
const LN_2_FLOAT: f64 = f64::from_bits(0x3FE6_2E42_FEFA_39EF);

/// Roughly the natural logarithm of a float above 0 that is not 1: where the search for it begins.
fn rough_ln(x: f64) -> f64 {
    let (digits, power) = whole_parts(x);
    let mut doublings = power + 52;
    let mut rest = float_of(digits) * two_to(-52);
    if rest > 1.4 {
        rest *= 0.5;
        doublings += 1;
    }
    // ln rest = 2 atanh((rest - 1) / (rest + 1)), by its series.
    let slope = (rest - 1.0) / (rest + 1.0);
    let square = slope * slope;
    let mut sum = 0.0;
    for odd in [21.0, 19.0, 17.0, 15.0, 13.0, 11.0, 9.0, 7.0, 5.0, 3.0, 1.0] {
        sum = 1.0 / odd + square * sum;
    }
    f64::from(doublings) * LN_2_FLOAT + 2.0 * slope * sum
}

/// `Math.log`: the float nearest to the natural logarithm of `x`.
#[must_use]
pub fn ln(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_infinite() || same(x, 1.0) {
        return if x.is_infinite() { x } else { 0.0 };
    }
    logged(x).and_then(Near::float).unwrap_or_else(|| ln_slowly(x))
}

/// The natural logarithm of a float above 0 that is not 1, by the series of e's powers: a guess made better until
/// a step from it is small, and then the side of the float's edge on which the logarithm lies, should the step not
/// settle it.
#[cold]
#[inline(never)]
fn ln_slowly(x: f64) -> f64 {
    let (digits, power) = parts(x);
    let zeros = digits.leading_zeros();
    let ours = Real {
        negative: false,
        digits: Fix::<MOST>::of(digits << zeros, -63),
        power: power + 63 - zeros.cast_signed(),
    };
    let guess = rough_ln(x);
    let negative = guess < 0.0;
    let mut near = guess.abs();
    for _ in 0..8 {
        let (near_digits, near_power) = parts(near);
        let made = raised::<2>(negative, near_digits, near_power);
        // x over e^±near, less 1: the logarithm of that is what `near` is off by.
        let shift = ours.power - made.power;
        if shift.abs() > 1 {
            near += f64::from(shift) * LN_2_FLOAT * if negative { -1.0 } else { 1.0 };
            continue;
        }
        let size = Fix::<2>::of(digits << zeros, shift - 63);
        let apart = Signed { negative: false, size }.minus(Signed {
            negative: false,
            size: made.digits,
        });
        let ratio = apart.rough() / made.digits.rough();
        let more = ratio - ratio * ratio / 2.0 + ratio * ratio * ratio / 3.0;
        let step = if negative { -more } else { more };
        if step.abs() > near * two_to(-30) {
            near += step;
            continue;
        }
        let (float, doubted) = stepped(near, step, two_to(-108) + step.abs() * two_to(-38));
        let found = doubted.map_or(float, |above| {
            let (edge_digits, edge_power) = edge(float, above);
            let made = raised::<MOST>(negative, edge_digits, edge_power);
            beside(float, above, (larger(&ours, &made) != negative) == above)
        });
        return if negative { -found } else { found };
    }
    f64::NAN
}

/// `Math.cbrt`: the float nearest to the cube root of `x`.
#[must_use]
pub fn cbrt(x: f64) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return x;
    }
    let (digits, power) = whole_parts(x.abs());
    // x is `aim` × 8^`third` with `aim` from 1 up to 8, and its root the root of `aim` × 2^`third`.
    let (third, rest) = ((power + 52).div_euclid(3), (power + 52).rem_euclid(3));
    let part = float_of(digits) * two_to(-52);
    let (aim, start) = match rest {
        0 => (part, 1.0),
        1 => (2.0 * part, CUBE_ROOT_OF_2),
        _ => (4.0 * part, CUBE_ROOT_OF_4),
    };
    // Roughly the root: from a straight line, and twice made better (each time thrice the digits).
    let mut rough = (0.74 + 0.26 * part) * start;
    for _ in 0..2 {
        let cubed = rough * rough * rough;
        rough *= (cubed + 2.0 * aim) / (2.0 * cubed + aim);
    }
    // As a whole number of 53 bits it is the nearest one when `aim` lies between the cubes of its two edges, which
    // are half a one from it. `aim` less the cube is small, so the bits that both lose at the top do not count.
    let mut root = whole_of(rough * two_to(52));
    let aimed = u128::from(digits << rest.unsigned_abs()) << 104;
    for _ in 0..64 {
        let wide = u128::from(root);
        let over = aimed
            .wrapping_sub((wide * wide).wrapping_mul(wide))
            .cast_signed()
            .saturating_mul(8);
        let (edge, lean) = ((12 * wide * wide).cast_signed(), (6 * wide + 1).cast_signed());
        if over >= edge + lean {
            root += 1;
        } else if over <= lean - 2 - edge {
            root -= 1;
        } else {
            break;
        }
    }
    (float_of(root) * two_to(third - 52)).copysign(x)
}

/// `Math.tanh`: the hyperbolic tangent, which the engine leaves to the C runtime, as this does.
#[must_use]
pub fn tanh(x: f64) -> f64 {
    x.tanh()
}

/// `Math.pow` and `**`: `base` to the power `power`. The engine leaves it to the C runtime, as this does, but for
/// what ECMAScript says otherwise (an unknown power gives `NaN`, and so do 1 and -1 to an endless power) and for the
/// powers 2 and 1/2, which are a product and a square root.
#[must_use]
pub fn pow(base: f64, power: f64) -> f64 {
    if power.is_nan() || (power.is_infinite() && same(base.abs(), 1.0)) {
        return f64::NAN;
    }
    if same(power, 2.0) {
        return base * base;
    }
    if same(power, 0.5) {
        return if base == f64::NEG_INFINITY {
            f64::INFINITY
        } else {
            (base + 0.0).sqrt()
        };
    }
    base.powf(std::hint::black_box(power))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::js::to_uint32;

    /// Numbers that are the same each time: those of the Theme Studio's dice, which the list was made with.
    struct Dice(u32);

    fn dice(seed: f64) -> Dice {
        Dice(to_uint32(seed) ^ 0x9e37_79b9)
    }

    impl Dice {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x6d2b_79f5);
            let state = self.0;
            let mut mixed = (state ^ (state >> 15)).wrapping_mul(state | 1);
            mixed ^= mixed.wrapping_add((mixed ^ (mixed >> 7)).wrapping_mul(mixed | 0x3d));
            f64::from(mixed ^ (mixed >> 14)) / 4_294_967_296.0
        }

        fn between(&mut self, least: f64, most: f64) -> f64 {
            least + self.next() * (most - least)
        }
    }

    /// The input of a function of one number: from the dice, and by its number in its family.
    type One = fn(&mut Dice, u32) -> f64;
    /// The input of a function of two numbers.
    type Two = fn(&mut Dice, u32) -> (f64, f64);
    /// The input of a function of any count of numbers.
    type Some = fn(&mut Dice, u32) -> Vec<f64>;

    /// How many edges there are: every power of two with the digits at their ends.
    const EDGES: u32 = 16384;
    const SPECIAL: [f64; 15] = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        2.0,
        -2.0,
        3.0,
        -3.0,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::from_bits(1),
        f64::MAX,
        1.0 / 3.0,
    ];
    const AXES: [f64; 7] = [0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 1.0, -1.0];
    const POWERS: [f64; 12] = [0.35, 0.4, 1.5, 1.6, 2.4, 1.0 / 2.4, 3.0, 2.0, 0.5, -1.0, -2.0, 4.0];
    /// Slopes whose angle the engine gives as the float beside the nearest one.
    const MISSED_SLOPES: [u64; 24] = [
        0x4023_EA07_A881_1350,
        0x4038_8988_1D98_117C,
        0x4032_D3F4_6F45_9194,
        0xBF88_0574_5673_7000,
        0x4042_B023_8434_E2D4,
        0x4031_BB4B_FB98_3F2C,
        0xC027_613A_E172_D4C2,
        0xBFE5_454E_0E1C_2FC0,
        0x3FDB_7816_E1ED_254C,
        0xBFA3_6BF2_D934_E9B0,
        0xBFCA_F19D_4E7D_A52C,
        0x3FBE_3339_B259_BD60,
        0xBFA4_57D3_C6D4_3BC0,
        0xBF7D_ED13_65B0_FD80,
        0x3F7D_681B_BEDC_4000,
        0xBFA3_391C_E0DB_E570,
        0xBF7B_12CD_25AB_87FC,
        0xBFBA_1D29_9FC5_0A19,
        0xBF7F_ADA0_B7E3_29C8,
        0x3F7A_243D_C62E_1A50,
        0x3F7D_682E_B94F_5B80,
        0x3FA4_D750_5E85_4D6A,
        0xBF65_6D6A_8B80_46FC,
        0x3F81_9044_617A_9554,
    ];
    /// Points whose angle the engine gives as the float beside the nearest one: how high each is, and how far across.
    const MISSED_POINTS: [(u64, u64); 32] = [
        (0xBF93_96BC_49B8_67E0, 0x3FDE_CFB3_71BC_9374),
        (0xBF6B_28D3_5AD6_1000, 0x3FEE_A3CA_FA38_6DAA),
        (0xBFCE_9425_94A1_0FA8, 0x3FEA_8448_99C1_7A44),
        (0xBF97_503B_4BE8_9CA0, 0x3FEF_B4D4_BC01_4B84),
        (0x3F90_A4BA_E078_E7C0, 0x3FCE_EEBC_5965_D2A8),
        (0x3F81_CEA4_696D_0A80, 0x3FEF_901A_D6A5_9042),
        (0xBF66_A33C_05A9_1E00, 0x3FD5_EF9D_026F_B60C),
        (0x3F5A_227D_0EE5_8C00, 0x3FC3_3B95_3ED2_1898),
        (0xC061_2A90_154E_5F4F, 0x4027_E4D2_AADB_8500),
        (0xC054_80A2_FEF2_3227, 0x4023_20A4_F533_16E0),
        (0x4059_18CD_2BCB_43C2, 0xC04A_E0C3_0E0E_2FD8),
        (0x4037_4D18_5866_9160, 0x4061_9F83_E65A_32A4),
        (0x4006_CD21_5502_F080, 0x405D_EF55_E41B_1264),
        (0x4031_47FC_C74F_8560, 0x4062_6C47_2CE4_86AA),
        (0xC037_2944_983B_3828, 0x405B_3914_4DF4_1778),
        (0x405B_18C7_C620_633C, 0x405A_782A_9BF0_042C),
        (0xC0DD_0C41_00AF_5A3F, 0x4148_D114_4E71_5160),
        (0x3DEA_51E0_B60E_A352, 0x3E76_06D9_6048_723A),
        (0x3EE2_02D8_13C9_1626, 0x3F5B_92D9_C795_EF1C),
        (0x418E_7FE5_31B9_FBA0, 0x41F8_E944_DDDE_2C68),
        (0xBD84_557F_94B0_A7B4, 0xBDDB_7697_6A45_1FA8),
        (0x3FD3_D854_01D2_5666, 0x4028_D638_9127_AA00),
        (0x41AD_BE70_8AE6_4A04, 0xC216_91F4_CED6_F400),
        (0xC1E1_E336_976E_D150, 0x423A_2C18_C97F_97A0),
        (0x8000_0000_115A_86F2, 0x0000_000D_9C6E_C2EE),
        (0x03A5_6D31_492C_DBA2, 0x041A_0B59_97C8_56DF),
        (0x802B_F734_6C7E_217B, 0x00A0_A4BB_650D_4608),
        (0x81A3_3CCA_564E_3B51, 0x020F_F8A0_EB70_52BC),
        (0x0000_0000_0561_B325, 0x0000_0002_E62A_985B),
        (0x800E_9083_E051_FBF2, 0x0098_43A5_6987_AF67),
        (0x8000_0053_8C26_2426, 0x0000_9959_B28D_37E5),
        (0x8013_3D1D_46AB_C216, 0x0081_0AF0_90F4_F148),
    ];

    /// One more result into a hash: its upper half and its lower one, an unknown result always as the same bits.
    fn hashed(hash: u32, value: f64) -> u32 {
        let bits = if value.is_nan() {
            0x7FF8_0000_0000_0000
        } else {
            value.to_bits()
        };
        let (low, high) = halves(u128::from(bits) << 32);
        let low = u32::try_from(low >> 32).unwrap();
        let high = u32::try_from(high).unwrap();
        ((hash ^ high).wrapping_mul(0x0100_0193) ^ low).wrapping_mul(0x0100_0193)
    }

    /// A whole number from 0 up to `count`.
    fn below(throws: &mut Dice, count: u32) -> u32 {
        to_uint32(throws.next() * f64::from(count))
    }

    /// 32 bits.
    fn half(throws: &mut Dice) -> u32 {
        to_uint32(throws.next() * 4_294_967_296.0)
    }

    /// The float of these two halves.
    fn float(high: u32, low: u32) -> f64 {
        f64::from_bits((u64::from(high) << 32) | u64::from(low))
    }

    /// Any bits at all: every size, the endless and the unknown ones too.
    fn any(throws: &mut Dice) -> f64 {
        let high = half(throws);
        float(high, half(throws))
    }

    /// Either sign, any digits, and a power of two from `least` to `most`.
    fn scaled(throws: &mut Dice, least: i32, most: i32) -> f64 {
        let power = least + below(throws, (most - least + 1).cast_unsigned()).cast_signed();
        let high = half(throws);
        float(
            (high & 0x800F_FFFF) | ((power + 1023).cast_unsigned() << 20),
            half(throws),
        )
    }

    /// A float without its leading one: below 2^-1022.
    fn tiny(throws: &mut Dice) -> f64 {
        let high = half(throws);
        float(high & 0x800F_FFFF, half(throws))
    }

    /// Tiny ones and small ones in turn.
    fn faint(throws: &mut Dice, nth: u32) -> f64 {
        if nth % 2 == 1 {
            tiny(throws)
        } else {
            scaled(throws, -1022, -61)
        }
    }

    /// Every power of two there is with the digits at their ends, by number.
    fn edge(nth: u32) -> f64 {
        let (top, low) =
            [(0, 0), (0, 1), (0xF_FFFF, 0xFFFF_FFFF), (0x8_0000, 0)][usize::try_from((nth >> 1) & 3).unwrap()];
        float(((nth & 1) << 31) | (((nth >> 3) & 0x7FF) << 20) | top, low)
    }

    /// The edge that goes with the `nth` one in a pair.
    fn other(nth: u32) -> f64 {
        edge((nth * 37 + 11) % EDGES)
    }

    /// A whole number of quarter turns, or a float or two beside it.
    fn turns(throws: &mut Dice) -> f64 {
        let most = two_to(1 + below(throws, 30).cast_signed());
        let count = (throws.next() * most).floor() - most / 2.0;
        let bits = (count * QUARTER_TURN).to_bits();
        let nudge = below(throws, 5).cast_signed() - 2;
        let (low, high) = halves(u128::from(bits) << 32);
        let low = u32::try_from(low >> 32).unwrap().wrapping_add_signed(nudge);
        float(u32::try_from(high).unwrap(), low)
    }

    /// A number that is 1 or -1 but for a small part.
    fn near_one(throws: &mut Dice, least: i32) -> f64 {
        let off = scaled(throws, least, -8);
        if off < 0.0 { -1.0 - off } else { 1.0 - off }
    }

    /// One of these.
    fn pick(throws: &mut Dice, all: &[f64]) -> f64 {
        all[usize::try_from(below(throws, u32::try_from(all.len()).unwrap())).unwrap()]
    }

    /// The special number of this place.
    fn special(place: u32) -> f64 {
        SPECIAL[usize::try_from(place).unwrap() % SPECIAL.len()]
    }

    const ANGLES: [(&str, u32, One); 9] = [
        ("studio", 300_000, |throws, _| throws.between(-40.0, 40.0)),
        ("wide", 300_000, |throws, _| throws.between(-1e6, 1e6)),
        ("small", 120_000, |throws, _| scaled(throws, -60, -1)),
        ("large", 120_000, |throws, _| scaled(throws, 0, 1023)),
        ("faint", 60_000, faint),
        ("quarter turns", 30_000, |throws, _| turns(throws)),
        ("edges", EDGES, |_, nth| edge(nth)),
        ("any", 100_000, |throws, _| any(throws)),
        ("degrees", 360_001, |_, nth| {
            (f64::from(nth) - 180_000.0) / 100.0 * (HALF_TURN / 180.0)
        }),
    ];
    const SINES: [(&str, u32, One); 8] = [
        ("unit", 500_000, |throws, _| throws.between(-1.0, 1.0)),
        ("small", 150_000, |throws, _| scaled(throws, -60, -1)),
        ("faint", 50_000, faint),
        ("near one", 150_000, |throws, _| near_one(throws, -53)),
        ("around", 100_000, |throws, _| throws.between(-2.0, 2.0)),
        ("edges", EDGES, |_, nth| edge(nth)),
        ("any", 50_000, |throws, _| any(throws)),
        ("steps", 8193, |_, nth| (f64::from(nth) - 4096.0) / 4096.0),
    ];
    const SLOPES: [(&str, u32, One); 8] = [
        ("studio", 300_000, |throws, _| throws.between(-40.0, 40.0)),
        ("wide", 400_000, |throws, _| scaled(throws, -60, 60)),
        ("faint", 100_000, faint),
        ("huge", 100_000, |throws, _| scaled(throws, 61, 1023)),
        ("edges", EDGES, |_, nth| edge(nth)),
        ("any", 100_000, |throws, _| any(throws)),
        ("ratios", 400_400, |_, nth| {
            (f64::from(nth % 1001) - 500.0) / f64::from(1 + nth / 1001)
        }),
        ("misses", 24, |_, nth| {
            f64::from_bits(MISSED_SLOPES[usize::try_from(nth).unwrap()])
        }),
    ];
    const POINTS: [(&str, u32, Two); 11] = [
        ("square", 300_000, |throws, _| {
            (throws.between(-1.0, 1.0), throws.between(-1.0, 1.0))
        }),
        ("colors", 150_000, |throws, _| {
            (throws.between(-150.0, 150.0), throws.between(-150.0, 150.0))
        }),
        ("axes", 100_000, |throws, nth| {
            let free = scaled(throws, -30, 30);
            let axis = pick(throws, &AXES);
            if nth % 2 == 1 { (axis, free) } else { (free, axis) }
        }),
        ("scales", 200_000, |throws, _| {
            (scaled(throws, -300, 300), scaled(throws, -300, 300))
        }),
        ("ratios", 200_000, |throws, _| {
            let y = scaled(throws, -20, 20);
            let apart = below(throws, 121).cast_signed() - 60;
            let x = y * two_to(apart) * (1.0 + throws.next());
            (y, if throws.next() < 0.5 { -x } else { x })
        }),
        ("faint", 50_000, |throws, nth| {
            let y = tiny(throws);
            (
                y,
                if nth % 2 == 1 {
                    tiny(throws)
                } else {
                    scaled(throws, -1022, -960)
                },
            )
        }),
        ("edges", EDGES, |_, nth| (edge(nth), other(nth))),
        ("any", 50_000, |throws, _| (any(throws), any(throws))),
        ("pixels", 641_601, |_, nth| {
            (
                (f64::from(nth / 801) - 400.0) / 2.0,
                (f64::from(nth % 801) - 400.0) / 2.0,
            )
        }),
        ("ties", 6144, |_, nth| {
            let field = 1 + (nth / 12 * 167) % 1990;
            let wide = field + 52 + (nth >> 2) % 3;
            (
                float(((nth & 1) << 31) | (field << 20), 0),
                float(((nth & 2) << 30) | (wide << 20) | 0xF_FFFF, 0xFFFF_FFFF),
            )
        }),
        ("misses", 32, |_, nth| {
            let (up, across) = MISSED_POINTS[usize::try_from(nth).unwrap()];
            (f64::from_bits(up), f64::from_bits(across))
        }),
    ];
    const RAISED: [(&str, u32, One); 8] = [
        ("studio", 400_000, |throws, _| throws.between(-40.0, 40.0)),
        ("wide", 200_000, |throws, _| throws.between(-750.0, 720.0)),
        ("small", 150_000, |throws, _| scaled(throws, -60, -1)),
        ("faint", 50_000, faint),
        ("ends", 100_000, |throws, nth| match nth % 3 {
            0 => throws.between(-746.0, -744.0),
            1 => throws.between(709.5, 710.0),
            _ => throws.between(-708.5, -707.5),
        }),
        ("edges", EDGES, |_, nth| edge(nth)),
        ("any", 100_000, |throws, _| any(throws)),
        ("steps", 163_841, |_, nth| (f64::from(nth) - 81_920.0) / 2048.0),
    ];
    const LOGS: [(&str, u32, One); 8] = [
        ("unit", 250_000, |throws, _| throws.between(0.0, 1.0)),
        ("studio", 250_000, |throws, _| throws.between(0.0, 1e9)),
        ("scales", 250_000, |throws, _| scaled(throws, -1022, 1023).abs()),
        ("near one", 150_000, |throws, _| 1.0 - scaled(throws, -53, -5)),
        ("faint", 50_000, |throws, _| tiny(throws).abs()),
        ("edges", EDGES, |_, nth| edge(nth)),
        ("any", 50_000, |throws, _| any(throws)),
        ("steps", 262_144, |_, nth| f64::from(nth + 1) / 256.0),
    ];
    const ROOTS: [(&str, u32, One); 8] = [
        ("unit", 300_000, |throws, _| throws.between(0.0, 1.0)),
        ("colors", 300_000, |throws, _| throws.between(0.0, 1e4)),
        ("signed", 100_000, |throws, _| throws.between(-1e6, 1e6)),
        ("scales", 200_000, |throws, _| scaled(throws, -1022, 1023)),
        ("faint", 50_000, |throws, _| tiny(throws)),
        ("cubes", 50_000, |throws, _| {
            let root = throws.between(-1e5, 1e5).floor();
            root * root * root
        }),
        ("edges", EDGES, |_, nth| edge(nth)),
        ("any", 50_000, |throws, _| any(throws)),
    ];
    const BENDS: [(&str, u32, One); 6] = [
        ("studio", 400_000, |throws, _| throws.between(-3.0, 3.0)),
        ("wide", 200_000, |throws, _| throws.between(-40.0, 40.0)),
        ("small", 200_000, |throws, _| scaled(throws, -60, -1)),
        ("faint", 100_000, faint),
        ("edges", EDGES, |_, nth| edge(nth)),
        ("any", 100_000, |throws, _| any(throws)),
    ];
    const POWERED: [(&str, u32, Two); 8] = [
        ("studio", 400_000, |throws, _| {
            (throws.between(0.0, 1.0), pick(throws, &POWERS))
        }),
        ("powers", 200_000, |throws, _| {
            (throws.between(0.0, 2.0), throws.between(-8.0, 8.0))
        }),
        ("scales", 150_000, |throws, _| {
            (scaled(throws, -8, 8).abs(), scaled(throws, -3, 5))
        }),
        ("below", 100_000, |throws, nth| {
            let base = throws.between(-10.0, 0.0);
            (
                base,
                if nth % 2 == 1 {
                    throws.between(-9.0, 10.0).floor()
                } else {
                    throws.between(-3.0, 3.0)
                },
            )
        }),
        ("large", 100_000, |throws, _| {
            (scaled(throws, -1022, 1023).abs(), scaled(throws, -10, 10))
        }),
        ("special", 225, |_, nth| (special(nth / 15), special(nth))),
        ("edges", EDGES, |_, nth| (edge(nth), other(nth))),
        ("any", 50_000, |throws, _| (any(throws), any(throws))),
    ];
    const FAR: [(&str, u32, Some); 11] = [
        ("pair", 300_000, |throws, _| {
            vec![throws.between(-1.0, 1.0), throws.between(-1.0, 1.0)]
        }),
        ("colors", 200_000, |throws, _| {
            vec![throws.between(0.0, 1e4), throws.between(0.0, 1e4)]
        }),
        ("three", 200_000, |throws, _| {
            (0..3).map(|_| throws.between(-100.0, 100.0)).collect()
        }),
        ("four", 100_000, |throws, _| {
            (0..4).map(|_| scaled(throws, -30, 30)).collect()
        }),
        ("one", 50_000, |throws, _| vec![any(throws)]),
        ("scales", 100_000, |throws, _| {
            vec![scaled(throws, -1022, 1023), scaled(throws, -1022, 1023)]
        }),
        ("faint", 30_000, |throws, _| (0..3).map(|_| tiny(throws)).collect()),
        ("special", 3375, |_, nth| {
            vec![special(nth / 225), special(nth / 15), special(nth)]
        }),
        ("edges", EDGES, |_, nth| vec![edge(nth), other(nth)]),
        ("any", 50_000, |throws, nth| {
            (0..3 - nth % 2).map(|_| any(throws)).collect()
        }),
        ("none", 1, |_, _| Vec::new()),
    ];

    /// The hash of what `made` gives for `count` inputs, as the line of the golden has it.
    fn line(name: &str, family: &str, count: u32, mut made: impl FnMut(&mut Dice, u32) -> f64) -> String {
        let mut throws = dice(7.0);
        let hash = (0..count).fold(0x811C_9DC5, |hash, nth| hashed(hash, made(&mut throws, nth)));
        format!("{name} {family}: {hash}")
    }

    /// Whether these lines are the ones that the golden has for this function.
    fn agree(name: &str, lines: &[String]) {
        let gold = include_str!("gold/math.txt").trim_end().replace("\r\n", "\n");
        let gold: Vec<&str> = gold
            .lines()
            .filter(|line| line.starts_with(&format!("{name} ")))
            .collect();
        for (made, gold) in lines.iter().zip(&gold) {
            assert_eq!(made, gold);
        }
        assert_eq!(lines.len(), gold.len());
    }

    /// A function of one number against the golden.
    fn one(name: &str, made: fn(f64) -> f64, families: &[(&str, u32, One)]) {
        let lines: Vec<String> = families
            .iter()
            .map(|(family, count, input)| line(name, family, *count, |throws, nth| made(input(throws, nth))))
            .collect();
        agree(name, &lines);
    }

    /// A function of two numbers against the golden.
    fn two(name: &str, made: fn(f64, f64) -> f64, families: &[(&str, u32, Two)]) {
        let lines: Vec<String> = families
            .iter()
            .map(|(family, count, input)| {
                line(name, family, *count, |throws, nth| {
                    let (first, second) = input(throws, nth);
                    made(first, second)
                })
            })
            .collect();
        agree(name, &lines);
    }

    #[test]
    fn a_sine_is_the_one_of_a_script() {
        one("sin", sin, &ANGLES);
    }

    #[test]
    fn a_cosine_is_the_one_of_a_script() {
        one("cos", cos, &ANGLES);
    }

    #[test]
    fn a_tangent_is_the_one_of_a_script() {
        one("tan", tan, &ANGLES);
    }

    #[test]
    fn the_angle_of_a_sine_is_the_one_of_a_script() {
        one("asin", asin, &SINES);
    }

    #[test]
    fn the_angle_of_a_cosine_is_the_one_of_a_script() {
        one("acos", acos, &SINES);
    }

    #[test]
    fn the_angle_of_a_tangent_is_the_one_of_a_script() {
        one("atan", atan, &SLOPES);
    }

    #[test]
    fn the_angle_of_a_point_is_the_one_of_a_script() {
        two("atan2", atan2, &POINTS);
    }

    #[test]
    fn a_power_of_e_is_the_one_of_a_script() {
        one("exp", exp, &RAISED);
    }

    #[test]
    fn a_logarithm_is_the_one_of_a_script() {
        one("ln", ln, &LOGS);
    }

    #[test]
    fn a_cube_root_is_the_one_of_a_script() {
        one("cbrt", cbrt, &ROOTS);
    }

    #[test]
    fn a_hyperbolic_tangent_is_the_one_of_a_script() {
        one("tanh", tanh, &BENDS);
    }

    #[test]
    fn a_power_is_the_one_of_a_script() {
        two("pow", pow, &POWERED);
    }

    #[test]
    fn a_distance_is_the_one_of_a_script() {
        let lines: Vec<String> = FAR
            .iter()
            .map(|(family, count, input)| line("hypot", family, *count, |throws, nth| hypot(&input(throws, nth))))
            .collect();
        agree("hypot", &lines);
        assert_eq!(hypot2(3.0, -4.0).to_bits(), 5.0_f64.to_bits());
    }
}
