//! The pictures that lie on a model. Each is kept in several sizes: one that is seen from afar would flicker otherwise.

use super::light::BRIGHT;
use crate::memory::filled;
use crate::model::{Beyond, Material, Texture};
use glint_num::{nearest_f32, nearest_f64, saturating_i64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::picture::{Picture, Pixels};
use glint_plugin::threads::Home;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

/// A picture in all its sizes: each has half the pixels of the one before, across and down.
#[derive(Debug)]
pub struct Texels {
    sizes: Vec<Size>,
    beyond: [Beyond; 2],
}

#[derive(Debug)]
struct Size {
    data: Arc<[u8]>,
    width: usize,
    height: usize,
}

/// How solid each of the 256 steps of a color is.
pub static SOLID: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|step| nearest_f32(nearest_f64(step) / 255.0)));

/// How many pixels all pictures of a model can have together, before each is made smaller.
const ROOM: usize = 16 << 20;

/// The pictures of a model as they are drawn, each by where it is in the memory.
#[derive(Debug, Default)]
pub struct Textures(HashMap<usize, Arc<Texels>>);

impl Textures {
    /// Reads the pictures of all `materials`. Where there is none, or one that can't be read, there is nothing.
    pub fn of(materials: &[Arc<Material>], home: &Home) -> Done<Self> {
        let mut textures: Vec<&Arc<Texture>> = Vec::new();
        let mut all = HashMap::new();
        for texture in materials.iter().filter_map(|material| material.picture.as_ref()) {
            if all.insert(address_of(texture), None).is_none() {
                textures.push(texture);
            }
        }
        let most = largest_side(textures.len());
        for texture in textures {
            let bytes = Arc::clone(&texture.bytes);
            let read = move || async move { Picture::of_bytes(&*bytes).fit(most, most).pixels().await };
            match home.does(read) {
                Ok(pixels) => {
                    let texels = Texels::of(pixels, texture.beyond)?;
                    all.insert(address_of(texture), Some(Arc::new(texels)));
                }
                Err(fault) if fault.is_for_person() => {}
                Err(fault) => return Err(fault),
            }
        }
        Ok(Self(
            all.into_iter()
                .filter_map(|(address, texels)| Some((address, texels?)))
                .collect(),
        ))
    }

    /// The one that lies on a model as this `texture`.
    #[must_use]
    pub fn get(&self, texture: &Arc<Texture>) -> Option<Arc<Texels>> {
        self.0.get(&address_of(texture)).cloned()
    }

    /// How many could be read.
    #[must_use]
    pub fn count(&self) -> usize {
        self.0.len()
    }
}

fn address_of(texture: &Arc<Texture>) -> usize {
    Arc::as_ptr(texture).addr()
}

/// The most pixels along a side when there are so many pictures: a power of two.
fn largest_side(count: usize) -> f64 {
    let sides = [2048_usize, 1024, 512];
    let fits = sides.into_iter().find(|side| side * side * count <= ROOM);
    nearest_f64(fits.unwrap_or(256))
}

fn smaller_and_smaller(first: Size) -> Done<Vec<Size>> {
    let mut sizes = vec![first];
    while let Some(last) = sizes.last().filter(|last| last.width >= 2 && last.height >= 2) {
        sizes.push(half_of(last)?);
    }
    Ok(sizes)
}

/// A picture with the mean of each four pixels.
fn half_of(size: &Size) -> Done<Size> {
    let (width, height) = (size.width / 2, size.height / 2);
    let mut mean = filled(width * height * 4, 0_u8)?;
    let line = size.width * 4;
    for (y, row) in mean.chunks_exact_mut(width * 4).enumerate() {
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let from = y * 2 * line + x * 8;
            for (part, mean) in pixel.iter_mut().enumerate() {
                let at = from + part;
                let four = [at, at + 4, at + line, at + line + 4].map(|at| u32::from(size.data[at]));
                *mean = u8::try_from((four.iter().sum::<u32>() + 2) >> 2).unwrap_or(u8::MAX);
            }
        }
    }
    Ok(Size {
        data: mean.into(),
        width,
        height,
    })
}

impl Texels {
    /// A picture with these pixels, and what is `beyond` its edges.
    pub fn of(pixels: Pixels, beyond: [Beyond; 2]) -> Done<Self> {
        let first = Size {
            data: pixels.data,
            width: pixels.width,
            height: pixels.height,
        };
        Ok(Self {
            sizes: smaller_and_smaller(first)?,
            beyond,
        })
    }

    /// How many pixels the largest one has, across and down.
    #[must_use]
    pub fn size(&self) -> [f64; 2] {
        let size = self.sizes.first();
        size.map_or([0.0; 2], |size| [nearest_f64(size.width), nearest_f64(size.height)])
    }

    /// What is at a place on it, across and down, where so many of its `pixels` lie on one of the screen along each side:
    /// three brightnesses, and how solid it is, from 0 to 1. It is the mean of the four pixels around there, by how near
    /// they are.
    #[must_use]
    pub fn at(&self, [across, down]: [f64; 2], pixels: f64) -> [f64; 4] {
        let last = self.sizes.len() - 1;
        let step = if pixels > 1.0 {
            saturating_usize(js::round(pixels.log2())).min(last)
        } else {
            0
        };
        let size = &self.sizes[step];
        let x = across * nearest_f64(size.width) - 0.5;
        let y = down * nearest_f64(size.height) - 0.5;
        let (left, top) = (x.floor(), y.floor());
        let (right, lower) = (x - left, y - top);
        let line = |more: f64| within(top + more, size.height, self.beyond[1]) * size.width;
        let column = |more: f64| within(left + more, size.width, self.beyond[0]);
        let (lines, columns) = ([line(0.0), line(1.0)], [column(0.0), column(1.0)]);
        let (bright, solid) = (&*BRIGHT, &*SOLID);
        std::array::from_fn(|part| {
            let steps = if part == 3 { solid } else { bright };
            let step = |line: usize, column: usize| {
                let own = size.data.get((line + column) * 4 + part).copied().unwrap_or(0);
                f64::from(steps[usize::from(own)])
            };
            let [above, below] = lines.map(|line| mixed(step(line, columns[0]), step(line, columns[1]), right));
            mixed(above, below, lower)
        })
    }
}

fn mixed(one: f64, other: f64, share: f64) -> f64 {
    one + (other - one) * share
}

/// Where a place is on a picture that goes on `beyond` its edges, for one along a side with so many pixels.
fn within(place: f64, count: usize, beyond: Beyond) -> usize {
    let side = nearest_f64(count);
    if place >= 0.0 && place < side {
        return saturating_usize(place);
    }
    if beyond == Beyond::Edge || !place.is_finite() {
        return if place > 0.0 { count - 1 } else { 0 };
    }
    let whole = i64::try_from(count).unwrap_or(i64::MAX);
    let round = if beyond == Beyond::Again { whole } else { whole * 2 };
    let rest = if place.abs() < 1e15 {
        saturating_i64(place).rem_euclid(round)
    } else {
        saturating_i64(((place % nearest_f64(round)) + nearest_f64(round)) % nearest_f64(round))
    };
    usize::try_from(if rest < whole { rest } else { round - 1 - rest }).unwrap_or(0)
}
