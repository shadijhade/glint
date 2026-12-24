//! Making a wallpaper of a file: read, made as large as the screen draws it, blurred as chosen, and blurred again
//! for under the panes. All of it off the UI thread.
//!
//! A picture is read as the preview reads one (`preview::picture`): any kind it shows, from Windows' own picture of
//! it where no decoder here reads it. An animation is read frame by frame ([`super::frames`]).

use super::effects::{Pixels, Soft, floats, sigma_held, view, whole};
use super::frames::{self, Animation};
use crate::components::preview::picture::{MAX_BYTES, NoPicture, Permits, Whole, open, sniff, while_waited_for};
use crate::components::preview::sources::Sources;
use crate::core_bridge;
use glint_model::num::{nearest_f32, nearest_f64, usize_from_u64};
use glint_model::wallpaper::{Percent, Placing, Tone};
use gpui_kit::{BackgroundExecutor, RenderImage, SvgRenderer, size};
use image::{Delay, Frame};
use std::fs::File;
use std::io::{self, Read as _};
use std::path::Path;
use std::sync::Arc;

/// The most memory a picture that doesn't move takes: a photo covering a 4K screen with room to spare.
const STILL_BYTES: u64 = 64 << 20;
/// A tile is drawn at least this large each way, in pixels: a smaller picture is repeated into one of that size
/// first, so that a window of them is dozens of tiles and not thousands.
const LEAST_TILE: u32 = 256;
/// The most times a picture is repeated into one tile, each way.
const MOST_REPEATS: u32 = 64;
/// The longer side of the copy a picture's tone is read from.
const TONE_SIDE: u32 = 64;
/// The extensions of the files that may move.
const MAY_MOVE: [&str; 4] = ["gif", "webp", "png", "apng"];

/// What a picture is made for.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plan {
    /// How it is laid into the window.
    pub(super) placing: Placing,
    /// The window, in pixels. A picture that doesn't move is made for it, and again when it changes: drawn pixel for
    /// pixel, it is as sharp as it gets.
    pub(super) room: (u32, u32),
    /// The screen, in pixels, which an animation is made for: reading all its frames again for each size the
    /// window takes would be a lot of work for what the GPU makes smaller well enough.
    pub(super) screen: (u32, u32),
    /// How many pixels the screen has to each of a drawing's own.
    pub(super) scale: f32,
    /// How blurred it is.
    pub(super) blur: Percent,
    /// Whether a more blurred copy is made for under the panes.
    pub(super) frost: bool,
    /// Whether an animation is read as one.
    pub(super) animate: bool,
}

/// What reading a picture takes.
#[derive(Clone)]
pub(super) struct Tools {
    pub(super) sources: Sources,
    pub(super) permits: Permits,
    pub(super) renderer: SvgRenderer,
    pub(super) background: BackgroundExecutor,
}

/// A wallpaper, made.
pub(super) struct Made {
    /// The picture: one frame, or an animation's.
    pub(super) sharp: Arc<RenderImage>,
    /// The picture blurred for under the panes, frame for frame. `None` when it isn't wanted, or the picture itself
    /// is as blurred.
    pub(super) frosted: Option<Arc<RenderImage>>,
    /// How long each frame of an animation stays, in milliseconds. Empty for a picture that doesn't move.
    pub(super) delays: Vec<u32>,
    /// How many of the screen's pixels the picture has by itself, which is what its placing lays into a window.
    pub(super) own: (f32, f32),
    /// How often the picture is repeated in what is held of it, across and down: more than once only for a small
    /// one that is tiled.
    pub(super) repeats: (u32, u32),
    /// How bright it is as a whole.
    pub(super) tone: Option<Tone>,
}

/// The blurs a plan asks for.
struct Softening {
    /// The whole picture's.
    chosen: Option<Soft>,
    /// The one under the panes, when it is more than the picture's own.
    frost: Option<Soft>,
    /// The picture is tiled: what is blurred past one edge comes in at the other.
    wraps: bool,
}

impl Softening {
    /// The blurs `plan` asks for of a picture made for `room`.
    fn of(plan: &Plan, room: (u32, u32)) -> Self {
        let longer = nearest_f32(room.0.max(room.1));
        let chosen = Soft::chosen(plan.blur, longer);
        let frost = Soft::frost(longer).filter(|frost| plan.frost && frost.left_after(chosen) >= 1.);
        Self {
            chosen,
            frost,
            wraps: plan.placing == Placing::Tile,
        }
    }
}

/// Makes the wallpaper of the file at `path` as `plan` says.
///
/// # Errors
///
/// When nothing is there, or it has no picture that can be read.
pub(super) async fn make(path: &Path, plan: &Plan, tools: &Tools) -> Result<Made, NoPicture> {
    let found = {
        let path = path.to_path_buf();
        tools.background.spawn(async move { core_bridge::entry_at(&path) })
    };
    let entry = found
        .await
        .filter(|entry| !entry.dir)
        .ok_or_else(|| NoPicture::Unread(io::ErrorKind::NotFound.into()))?;
    if plan.animate
        && entry.size <= MAX_BYTES
        && MAY_MOVE.contains(&entry.ext())
        && let Some(made) = animated(path, plan, tools).await
    {
        return Ok(made);
    }
    let read = open(
        path,
        &entry,
        &tools.permits,
        &tools.sources,
        tools.renderer.clone(),
        &tools.background,
        true,
    )
    .await?;
    let plan = plan.clone();
    // Told when this future is dropped: nobody waits for the picture then.
    while_waited_for(&tools.background, move |waited_for| still(read, &plan, waited_for)).await
}

/// The animation in the file at `path`, read until this future is dropped. `None` when it isn't one, which leaves
/// the file to be read as a picture.
async fn animated(path: &Path, plan: &Plan, tools: &Tools) -> Option<Made> {
    let permit = tools.permits.take().await;
    // It goes with this future, which tells the reading that nobody waits for it any more.
    let waiting = Arc::new(());
    let waited_for = Arc::downgrade(&waiting);
    let (path, plan) = (path.to_path_buf(), plan.clone());
    let made = tools.background.spawn(async move {
        let _held_until_read = permit;
        let bytes = whole_file(&path)?;
        let format = sniff(&bytes, "")?;
        let room = floats(plan.screen);
        let read = frames::read(
            &bytes,
            format,
            |own| plan.placing.drawn(own, room),
            || waited_for.strong_count() > 0,
        )?;
        drop(bytes);
        Some(of_animation(read, &plan))
    });
    let made = made.await;
    drop(waiting);
    made
}

/// The bytes of the file at `path`. `None` when it can't be read, or has more than a picture read here may.
fn whole_file(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= usize_from_u64(MAX_BYTES)).then_some(bytes)
}

/// `size` made smaller, in its own shape, until its pixels take no more than `most` bytes.
fn within(size: (f32, f32), most: u64) -> (f32, f32) {
    let bytes = f64::from(size.0) * f64::from(size.1) * 4.;
    if bytes <= nearest_f64(most) {
        return size;
    }
    let by = nearest_f32((nearest_f64(most) / bytes).sqrt());
    (size.0 * by, size.1 * by)
}

/// How often a tile drawn at `size` pixels is repeated, across and down, to be one of [`LEAST_TILE`] each way.
/// Once, for what isn't tiled.
fn repeats(placing: Placing, size: (u32, u32)) -> (u32, u32) {
    if placing != Placing::Tile {
        return (1, 1);
    }
    let times = |side: u32| LEAST_TILE.div_ceil(side.max(1)).clamp(1, MOST_REPEATS);
    (times(size.0), times(size.1))
}

/// A picture as it is held: how large it is drawn in the room it was made for, and how it got there.
struct Held {
    /// Some of it is see-through.
    see_through: bool,
    /// How long each frame stays, for an animation.
    delays: Vec<u32>,
    /// How many of the screen's pixels the picture has by itself.
    own: (f32, f32),
    /// How often it is repeated, across and down.
    repeats: (u32, u32),
    /// How many pixels all those repeats are drawn at in the room.
    drawn: (f32, f32),
}

/// The wallpaper of a picture that doesn't move, made for as long as `waited_for` says somebody waits for it.
///
/// # Errors
///
/// When it has no size, or what it is made of can't be drawn.
fn still(read: Whole, plan: &Plan, waited_for: &dyn Fn() -> bool) -> Result<Made, NoPicture> {
    let softening = Softening::of(plan, plan.room);
    let own = read.own_size();
    let own = if own.shapes {
        (own.size.width * plan.scale, own.size.height * plan.scale)
    } else {
        (own.size.width, own.size.height)
    };
    let drawn = within(plan.placing.drawn(own, floats(plan.room)), STILL_BYTES);
    // A blurred picture is held as much smaller as its blur lets it be.
    let by = softening.chosen.map_or(1., |soft| soft.by);
    let wanted = whole((drawn.0 / by, drawn.1 / by));
    let decoded = read.at(size(nearest_f32(wanted.0), nearest_f32(wanted.1)), waited_for)?;
    let see_through = decoded.see_through;
    let held = view(&decoded.image, 0).ok_or(NoPicture::Unknown)?;
    let times = repeats(plan.placing, whole(drawn));
    // A picture with no more pixels than are drawn is kept as it came, for the GPU to make larger.
    let no_larger = held.width() <= wanted.0 && held.height() <= wanted.1;
    let sharp = if softening.chosen.is_none() && no_larger && times == (1, 1) {
        decoded.image
    } else {
        let mut pixels = Pixels::scaled(
            &held,
            see_through,
            wanted.0.min(held.width()),
            wanted.1.min(held.height()),
        );
        if let Some(soft) = softening.chosen {
            let sigma = sigma_held(soft.in_room, pixels.size().0, drawn.0);
            pixels = pixels.blurred(sigma, softening.wraps);
        }
        if times != (1, 1) {
            pixels = pixels.repeated(times.0, times.1);
        }
        Arc::new(RenderImage::new([pixels.into_frame(Delay::from_numer_denom_ms(0, 1))]))
    };
    let held = Held {
        see_through,
        delays: Vec::new(),
        own,
        repeats: times,
        drawn: (drawn.0 * nearest_f32(times.0), drawn.1 * nearest_f32(times.1)),
    };
    Ok(finished(sharp, held, &softening))
}

/// The wallpaper of an animation.
fn of_animation(read: Animation, plan: &Plan) -> Made {
    let softening = Softening::of(plan, plan.screen);
    let Animation {
        frames,
        delays,
        own,
        see_through,
    } = read;
    let own = floats(own);
    let drawn = plan.placing.drawn(own, floats(plan.screen));
    let by = softening.chosen.map_or(1., |soft| soft.by);
    let wanted = whole((drawn.0 / by, drawn.1 / by));
    let size = |held: (u32, u32)| (wanted.0.min(held.0), wanted.1.min(held.1));
    // Small tiles are repeated into larger ones while all the frames of those still fit.
    let times = repeats(plan.placing, whole(drawn));
    let repeated: u64 = frames
        .iter()
        .map(|frame| {
            let (wide, tall) = if softening.chosen.is_some() {
                size(frame.size())
            } else {
                frame.size()
            };
            u64::from(wide) * u64::from(tall) * 4 * u64::from(times.0) * u64::from(times.1)
        })
        .sum();
    let times = if repeated <= frames::MOST_BYTES { times } else { (1, 1) };
    let frames: Vec<Frame> = frames
        .into_iter()
        .zip(&delays)
        .map(|(mut pixels, stays)| {
            if let Some(soft) = softening.chosen {
                let (wide, tall) = size(pixels.size());
                pixels = pixels
                    .rescaled(wide, tall)
                    .blurred(sigma_held(soft.in_room, wide, drawn.0), softening.wraps);
            }
            if times != (1, 1) {
                pixels = pixels.repeated(times.0, times.1);
            }
            pixels.into_frame(Delay::from_numer_denom_ms(*stays, 1))
        })
        .collect();
    let held = Held {
        see_through,
        delays,
        own,
        repeats: times,
        drawn: (drawn.0 * nearest_f32(times.0), drawn.1 * nearest_f32(times.1)),
    };
    finished(Arc::new(RenderImage::new(frames)), held, &softening)
}

/// A wallpaper of `sharp`, which is held as `held` says: its tone read, and its frames blurred for under the panes.
fn finished(sharp: Arc<RenderImage>, held: Held, softening: &Softening) -> Made {
    let Held {
        see_through,
        delays,
        own,
        repeats,
        drawn,
    } = held;
    let small = |frame: usize, by: f32| {
        let held = view(&sharp, frame)?;
        let (wide, tall) = whole((drawn.0 / by, drawn.1 / by));
        Some(Pixels::scaled(
            &held,
            see_through,
            wide.min(held.width()),
            tall.min(held.height()),
        ))
    };
    let tone = small(0, drawn.0.max(drawn.1) / nearest_f32(TONE_SIDE)).and_then(|pixels| pixels.tone());
    let frosted = softening.frost.and_then(|frost| {
        let left = frost.left_after(softening.chosen);
        let frames: Option<Vec<Frame>> = (0..sharp.frame_count())
            .map(|frame| {
                let pixels = small(frame, frost.by)?;
                let sigma = sigma_held(left, pixels.size().0, drawn.0);
                Some(pixels.blurred(sigma, softening.wraps).into_frame(sharp.delay(frame)))
            })
            .collect();
        frames.map(|frames| Arc::new(RenderImage::new(frames)))
    });
    Made {
        sharp,
        frosted,
        delays,
        own,
        repeats,
        tone,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::pictures::{gif, png};
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    fn plan(placing: Placing, room: (u32, u32)) -> Plan {
        Plan {
            placing,
            room,
            screen: room,
            scale: 1.,
            blur: Percent::NONE,
            frost: true,
            animate: true,
        }
    }

    /// The picture whose file is `bytes`, read whole.
    fn read(bytes: Vec<u8>) -> Whole {
        let permits = Permits::default();
        let take = pin!(permits.take());
        let Poll::Ready(permit) = take.poll(&mut Context::from_waker(Waker::noop())) else {
            panic!("nobody else has a permit");
        };
        Whole::of(bytes, "", SvgRenderer::new(Arc::new(())), permit).unwrap()
    }

    fn pixels(image: &RenderImage) -> (u32, u32) {
        let size = image.size(0);
        (
            u32::try_from(size.width.0).unwrap(),
            u32::try_from(size.height.0).unwrap(),
        )
    }

    #[test]
    fn a_photo_is_held_as_large_as_the_screen_draws_it_with_a_small_blurred_one_for_the_panes() {
        let photo = png(1600, 1200, |x, _| {
            if x < 800 {
                [250, 250, 250, 255]
            } else {
                [10, 10, 10, 255]
            }
        });
        let made = still(read(photo), &plan(Placing::Fill, (800, 450)), &|| true).unwrap();
        // It covers the room: 800 wide and 600 tall, of which the room shows the middle.
        assert_eq!(pixels(&made.sharp), (800, 600));
        assert_eq!((made.own, made.repeats), ((1600., 1200.), (1, 1)));
        assert_eq!(made.delays, [0; 0]);
        let tone = made.tone.unwrap();
        assert!(
            (tone.light - 0.5).abs() < 0.03 && tone.lightest > 0.9 && tone.darkest < 0.1,
            "{tone:?}"
        );
        // Under the panes it is blurred by 2.2% of the room's longer side, and held that much smaller.
        let frosted = made.frosted.unwrap();
        let small = pixels(&frosted);
        assert!(
            small.0 > 60 && small.0 < 120 && (small.1 * 4).abs_diff(small.0 * 3) <= 4,
            "{small:?}"
        );
        let middle = usize_from_u64(u64::from(small.1 / 2 * small.0 + small.0 / 2)) * 4;
        let gray = frosted.as_bytes(0).unwrap()[middle];
        assert!(
            gray > 60 && gray < 200,
            "the edge between white and black is a ramp: {gray}"
        );
    }

    #[test]
    fn a_blurred_photo_is_held_small_and_needs_no_other_for_the_panes() {
        let photo = png(1600, 1200, |x, _| {
            if x < 800 {
                [250, 250, 250, 255]
            } else {
                [10, 10, 10, 255]
            }
        });
        let blurred = Plan {
            blur: Percent::ALL,
            ..plan(Placing::Fill, (1600, 900))
        };
        let made = still(read(photo), &blurred, &|| true).unwrap();
        let held = pixels(&made.sharp);
        // 4% of 1600 pixels of blur, held at two pixels of it: 32 times smaller than it is drawn.
        assert_eq!(held, (50, 38));
        assert!(made.frosted.is_none());
        assert_eq!(made.own, (1600., 1200.));
        // Blurring leaves how bright it is as a whole.
        let tone = made.tone.unwrap();
        assert!((tone.light - 0.5).abs() < 0.05, "{tone:?}");
    }

    #[test]
    fn a_small_picture_is_kept_as_it_is_and_a_tile_is_repeated_into_a_larger_one() {
        let small = || png(40, 20, |_, _| [200, 100, 50, 255]);
        let filled = still(read(small()), &plan(Placing::Fill, (800, 450)), &|| true).unwrap();
        assert_eq!(pixels(&filled.sharp), (40, 20), "the GPU makes it larger");
        assert_eq!(filled.own, (40., 20.));
        let tiled = still(read(small()), &plan(Placing::Tile, (800, 450)), &|| true).unwrap();
        // 7 across and 13 down are the first to reach 256 pixels each way.
        assert_eq!(pixels(&tiled.sharp), (280, 260));
        assert_eq!((tiled.own, tiled.repeats), ((40., 20.), (7, 13)));
        // Blurred, a tile is held smaller and drawn as large: it is repeated as often.
        let soft = Plan {
            blur: Percent::new(50),
            ..plan(Placing::Tile, (800, 450))
        };
        let soft = still(read(small()), &soft, &|| true).unwrap();
        assert_eq!((soft.own, soft.repeats), ((40., 20.), (7, 13)));
        assert_eq!(
            pixels(&soft.sharp),
            (5 * 7, 3 * 13),
            "a blur of 16 pixels, held at 2: an eighth of 40 x 20"
        );
        // A picture no file says the size of takes the room's shape when stretched, at its own size at most.
        let stretched = still(read(small()), &plan(Placing::Stretch, (800, 450)), &|| true).unwrap();
        assert_eq!(pixels(&stretched.sharp), (40, 20));
    }

    #[test]
    fn an_animation_keeps_its_frames_and_each_has_one_for_the_panes() {
        let read = frames::read(
            &gif((400, 300), (400, 300), 4, &[]),
            gpui_kit::ImageFormat::Gif,
            |own| own,
            || true,
        )
        .unwrap();
        let made = of_animation(read, &plan(Placing::Fill, (800, 600)));
        assert_eq!(made.sharp.frame_count(), 4);
        assert_eq!(made.delays, vec![100; 4]);
        assert_eq!(pixels(&made.sharp), (400, 300));
        assert_eq!((made.own, made.repeats), ((400., 300.), (1, 1)));
        let frosted = made.frosted.unwrap();
        assert_eq!(frosted.frame_count(), 4);
        assert!(pixels(&frosted).0 < 100);
        assert!(made.tone.is_some_and(|tone| tone.light < 0.01), "the frames are black");
    }

    #[test]
    fn a_size_is_brought_within_a_budget_in_its_own_shape() {
        assert_eq!(within((100., 50.), 1 << 20), (100., 50.));
        let (wide, tall) = within((4000., 2000.), 8_000_000);
        assert!(
            (wide - 2000.).abs() < 1. && (tall - 1000.).abs() < 1.,
            "{wide} x {tall}"
        );
        assert_eq!(repeats(Placing::Fill, (4, 4)), (1, 1));
        assert_eq!(repeats(Placing::Tile, (300, 100)), (1, 3));
        assert_eq!(repeats(Placing::Tile, (1, 0)), (MOST_REPEATS, MOST_REPEATS));
    }
}
