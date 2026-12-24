//! The colors of a picture, the ones there are most of first: what a theme is made from.

use super::effects::{Pixels, view};
use super::prepare::Tools;
use crate::components::preview::picture::{NoPicture, Permits, open, while_waited_for};
use crate::components::preview::sources::sources;
use crate::core_bridge;
use glint_model::num::{nearest_f32, saturating_u32};
use glint_model::style::Color;
use gpui_kit::{App, Task, size};
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

/// The longer side of the copy the colors are counted in.
const COUNTED_SIDE: f32 = 128.;
/// How many colors are told apart.
const MOST: usize = 12;
/// How far apart two colors are, of 441 from black to white, to be two.
const APART: f64 = 42.;

/// Counts the colors of the picture at `path`: up to a dozen, each with its share of the picture.
///
/// # Errors
///
/// When there is nothing, or no picture that can be read.
pub(crate) fn colors_of(path: PathBuf, cx: &mut App) -> Task<Result<Vec<(Color, f32)>, NoPicture>> {
    let tools = Tools {
        sources: sources(cx),
        permits: Permits::default(),
        renderer: cx.svg_renderer(),
        background: cx.background_executor().clone(),
    };
    cx.foreground_executor().spawn(async move {
        let found = {
            let path = path.clone();
            tools.background.spawn(async move { core_bridge::entry_at(&path) })
        };
        let entry = found
            .await
            .filter(|entry| !entry.dir)
            .ok_or_else(|| NoPicture::Unread(io::ErrorKind::NotFound.into()))?;
        let read = open(
            &path,
            &entry,
            &tools.permits,
            &tools.sources,
            tools.renderer.clone(),
            &tools.background,
            false,
        )
        .await?;
        while_waited_for(&tools.background, move |waited_for| {
            let own = read.own_size().size;
            let by = COUNTED_SIDE / own.width.max(own.height).max(1.);
            let small = size((own.width * by).max(1.), (own.height * by).max(1.));
            let decoded = read.at(small, waited_for)?;
            let held = view(&decoded.image, 0).ok_or(NoPicture::Unknown)?;
            let side = |held: u32| held.min(saturating_u32(f64::from(COUNTED_SIDE)));
            let small = Pixels::scaled(&held, decoded.see_through, side(held.width()), side(held.height()));
            Ok(counted(small.raw()))
        })
        .await
    })
}

/// The colors of a picture whose pixels are `bgra`.
fn counted(bgra: &[u8]) -> Vec<(Color, f32)> {
    /// The pixels of nearly one color: how many, and what they come to together.
    #[derive(Default, Clone, Copy)]
    struct Heap {
        count: u32,
        sum: [u64; 3],
    }
    impl Heap {
        fn color(self) -> Color {
            let count = u64::from(self.count.max(1));
            Color(self.sum.map(|sum| u8::try_from(sum / count).unwrap_or(u8::MAX)))
        }
        fn add(&mut self, other: Self) {
            self.count += other.count;
            for (sum, more) in self.sum.iter_mut().zip(other.sum) {
                *sum += more;
            }
        }
    }
    let mut heaps: HashMap<[u8; 3], Heap> = HashMap::new();
    let mut all = 0_u32;
    for pixel in bgra.as_chunks::<4>().0 {
        let [blue, green, red, alpha] = *pixel;
        if alpha < 128 {
            continue;
        }
        all += 1;
        let color = [red, green, blue];
        heaps.entry(color.map(|channel| channel >> 4)).or_default().add(Heap {
            count: 1,
            sum: color.map(u64::from),
        });
    }
    let mut heaps: Vec<Heap> = heaps.into_values().collect();
    heaps.sort_unstable_by_key(|heap| (std::cmp::Reverse(heap.count), heap.sum));
    // Those that are nearly the same are one, with the one there is more of.
    let mut told: Vec<Heap> = Vec::new();
    for heap in heaps {
        let near = |other: &&mut Heap| distance(other.color(), heap.color()) < APART;
        match told.iter_mut().find(near) {
            Some(same) => same.add(heap),
            None => told.push(heap),
        }
    }
    told.sort_by_key(|heap| std::cmp::Reverse(heap.count));
    told.truncate(MOST);
    told.into_iter()
        .map(|heap| (heap.color(), nearest_f32(heap.count) / nearest_f32(all.max(1))))
        .collect()
}

/// How far apart two colors are.
fn distance(one: Color, other: Color) -> f64 {
    let square = |(a, b): (u8, u8)| (f64::from(a) - f64::from(b)).powi(2);
    one.0.into_iter().zip(other.0).map(square).sum::<f64>().sqrt()
}
