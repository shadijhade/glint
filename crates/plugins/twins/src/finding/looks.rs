//! What a picture looks like, in a few bytes. Those of pictures that look alike are nearly the same, whatever their size, their
//! format and their quality are.

use glint_num::{nearest_f64, saturating_u8, saturating_u32};
use glint_plugin::picture::Pixels;
use glint_plugin::{js, math};
use std::f64::consts::PI;
use std::sync::LazyLock;

/// Pictures are looked at when they are as small as this, whatever their shape is.
pub const SIDE: usize = 64;

/// How alike pictures are, in percent, of which one nearly always is the other in another size, format or quality.
pub const SAME: f64 = 95.0;

/// How many waves of light and shade are looked at across the picture, and as many down it.
const WAVES: usize = 16;

/// How many numbers have a bit for each wave.
const WORDS: usize = WAVES * WAVES / 64;

/// Into how many parts it is divided for its colors, across and down.
const PARTS: usize = 4;

/// How many pixels such a part has on a side.
const PART: usize = SIDE / PARTS;

/// The red, green and blue of each part.
const COLORS: usize = PARTS * PARTS * LIGHT.len();

/// How much each color adds to the light that people see.
const LIGHT: [f64; 3] = [0.299, 0.587, 0.114];

/// How strong a wave has to be. A weaker one changes the light by less than a quarter of a step, of which there are 255.
const FAINT: f64 = 256.0;

/// What a picture looks like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// A bit for each wave: whether it is there. One the other way round isn't.
    pub waves: [u64; WORDS],
    /// How many of the waves are there.
    pub count: u32,
    /// The red, green and blue of its parts.
    pub colors: [u8; COLORS],
}

/// How each wave goes from one side to the other.
static COURSES: LazyLock<Vec<[f64; SIDE]>> = LazyLock::new(|| {
    let course = |wave: usize| {
        std::array::from_fn(|at| math::cos(nearest_f64((2 * at + 1) * wave) * PI / nearest_f64(2 * SIDE)))
    };
    (0..WAVES).map(course).collect()
});

impl Look {
    /// What this picture looks like, which is [`SIDE`] pixels wide and high.
    #[must_use]
    pub fn of(pixels: &Pixels) -> Self {
        let mut light = vec![0.0; SIDE * SIDE];
        let mut sums = [0.0; COLORS];
        for (at, (light, pixel)) in light.iter_mut().zip(pixels.data.as_chunks::<4>().0).enumerate() {
            let across = at % SIDE / PART;
            let down = at / SIDE / PART;
            let solid = f64::from(pixel[3]) / 255.0;
            let part = (down * PARTS + across) * LIGHT.len();
            for ((share, value), sum) in LIGHT.iter().zip(pixel).zip(sums.iter_mut().skip(part)) {
                // Where it is see-through, it is looked at on white.
                let value = 255.0 + (f64::from(*value) - 255.0) * solid;
                *light += share * value;
                *sum += value;
            }
        }
        let colors = sums.map(|sum| saturating_u8(js::round(sum / nearest_f64(PART * PART))));
        Self::with(waves_of(&light), colors)
    }

    const fn with(waves: [u64; WORDS], colors: [u8; COLORS]) -> Self {
        let [a, b, c, d] = waves;
        let count = a.count_ones() + b.count_ones() + c.count_ones() + d.count_ones();
        Self { waves, count, colors }
    }

    /// The same as a text, to keep it.
    #[must_use]
    pub fn written(&self) -> String {
        let waves = self.waves.iter().flat_map(|word| word.to_le_bytes());
        let bytes: Vec<u8> = waves.chain(self.colors).collect();
        js::to_base64(&bytes)
    }

    /// The look that was [`written`](Self::written) as this text.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let bytes = js::from_base64(text)?;
        let (waves, colors) = bytes.split_at_checked(WORDS * 8)?;
        let (words, _) = waves.as_chunks::<8>();
        let waves = std::array::from_fn(|at| words.get(at).copied().map_or(0, u64::from_le_bytes));
        Some(Self::with(waves, *colors.first_chunk()?))
    }

    /// How alike two pictures are, from 0 to 100. The same photo in another size or quality nearly always has [`SAME`], the
    /// next one of a burst mostly from 60 to that, and another photo less than 55. It is 0 when it is less than `least`.
    #[must_use]
    pub fn likeness(&self, other: &Self, least: f64) -> f64 {
        let all = f64::from(self.count + other.count);
        let most = saturating_u32(all * (100.0 - least) / 100.0);
        let mut apart = 0;
        for ([one, next], [other, after]) in self.waves.as_chunks().0.iter().zip(other.waves.as_chunks().0) {
            apart += (one ^ other).count_ones() + (next ^ after).count_ones();
            // Nearly all pictures have nothing in common, and that is clear after half of the waves.
            if apart > most {
                return 0.0;
            }
        }
        let apart = f64::from(apart);
        let waves_apart = if all > 0.0 { 100.0 * apart / all } else { 0.0 };
        let like = 100.0 - js::larger(waves_apart, self.colors_apart(other));
        if like < least { 0.0 } else { like }
    }

    /// How far their colors are apart on average, from 0 to 255.
    fn colors_apart(&self, other: &Self) -> f64 {
        let colors = self.colors.iter().zip(&other.colors);
        let sum: u32 = colors.map(|(one, other)| u32::from(one.abs_diff(*other))).sum();
        f64::from(sum) / nearest_f64(COLORS)
    }
}

/// Which waves are there in this `light`.
fn waves_of(light: &[f64]) -> [u64; WORDS] {
    let strengths = along(&along(light));
    let mut waves = [0; WORDS];
    // The first one is how light all of it is, which the colors say too.
    for (at, strength) in strengths.iter().enumerate().skip(1) {
        if let Some(word) = waves.get_mut(at / 64)
            && *strength > FAINT
        {
            *word |= 1 << (at % 64);
        }
    }
    waves
}

/// How strong each wave is in each row of `values`. The rows are the columns of what comes back.
fn along(values: &[f64]) -> Vec<f64> {
    let (rows, _) = values.as_chunks::<SIDE>();
    let mut strengths = Vec::with_capacity(WAVES * rows.len());
    for course in &*COURSES {
        strengths.extend(rows.iter().map(|row| {
            let parts = row.iter().zip(course).map(|(value, course)| value * course);
            parts.fold(0.0, |strength, part| strength + part)
        }));
    }
    strengths
}
