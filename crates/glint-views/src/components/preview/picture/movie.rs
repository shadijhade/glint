//! GIF previews. Publish frame zero immediately, then fill immutable slots in the
//! background. The pane and Quick Look share pixels, never a clock or a pause state.
use super::KeptKey;
use super::decode::{Decoded, OwnSize, Permit};
use super::reduce::Reduced;
use crate::components::wallpaper::frames::{self, MOST_BYTES as PER_MOVIE};
use glint_model::num::{nearest_f32, nearest_f64, saturating_u32};
use gpui_kit::{App, ImageFormat, RenderImage, size};
use image::{DynamicImage, Frame, RgbaImage};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

const CACHE_BYTES: u64 = 2 * PER_MOVIE;
const CACHE_ITEMS: usize = 6;
// A movie no view shows is kept for going back to it: for this long at least, twice this at most.
const REST: Duration = Duration::from_secs(60);

pub(super) struct Plan {
    delays: Vec<u32>,
    width: u32,
    height: u32,
    held: u64,
    scale: Scale,
}

impl Plan {
    pub(super) fn of(bytes: &[u8], (width, height): (u32, u32)) -> Option<Self> {
        let delays = frames::gif_delays(bytes)?;
        let count = u64::try_from(delays.len()).ok()?;
        let encoded = u64::try_from(bytes.len()).ok()?;
        let scale = Scale::new(width, height, count, encoded);
        let (w, h) = scale.size(width, height);
        let pixels = u64::from(w) * u64::from(h) * 4 * count;
        let held = if matches!(scale, Scale::Native) {
            pixels
        } else {
            pixels + encoded
        };
        if held > PER_MOVIE {
            return None;
        }
        Some(Self {
            delays,
            width,
            height,
            held,
            scale,
        })
    }

    pub(super) fn first(
        self,
        picture: DynamicImage,
        bytes: Vec<u8>,
        permit: Option<Permit>,
    ) -> Option<(Decoded, Source)> {
        if (picture.width(), picture.height()) != (self.width, self.height) {
            return None;
        }
        let first = self.scale.convert(picture.into_rgba8())?;
        let bytes = Arc::new(bytes);
        let clip = Arc::new(Clip {
            original: (!first.sharpest).then(|| bytes.clone()),
            own: OwnSize {
                size: size(nearest_f32(self.width), nearest_f32(self.height)),
                shapes: false,
            },
            first: first.image.clone(),
            rest: (1..self.delays.len()).map(|_| OnceLock::new()).collect(),
            delays: self.delays,
            transparent: AtomicBool::new(first.see_through),
            failed: AtomicBool::new(false),
            held: self.held,
        });
        let source = Source {
            bytes,
            permit,
            scale: self.scale,
            clip,
        };
        Some((first, source))
    }
}

// The scale and interpolation weights are shared by the entire sequence.
// A large reduction uses Glint's alpha-aware box average. A moderate one
// samples four neighbours per output pixel, directly into GPUI's BGRA order.
enum Scale {
    Native,
    Blocks(u32),
    Linear {
        xs: Vec<(usize, usize, u32)>,
        ys: Vec<(usize, usize, u32)>,
    },
}
fn weights(input: u32, output: u32) -> Vec<(usize, usize, u32)> {
    (0..output)
        .map(|index| {
            let at = ((2 * u64::from(index) + 1) * u64::from(input) * 128 / u64::from(output)).saturating_sub(128);
            let a = usize::try_from(at / 256).unwrap_or_default();
            let b = (a + 1).min(usize::try_from(input - 1).unwrap_or_default());
            (a, b, u32::try_from(at % 256).unwrap_or_default())
        })
        .collect()
}
impl Scale {
    fn new(w: u32, h: u32, count: u64, encoded: u64) -> Self {
        let all = u64::from(w) * u64::from(h) * 4 * count;
        if all <= PER_MOVIE && w.max(h) <= 4096 {
            return Self::Native;
        }
        // Reduced previews keep the compressed source for Colors, within the same budget.
        let budget = PER_MOVIE.saturating_sub(encoded);
        let factor = (nearest_f64(budget) / nearest_f64(all))
            .sqrt()
            .min(4096. / f64::from(w.max(h)));
        if factor <= 0.5 {
            return Self::Blocks(saturating_u32((1. / factor).ceil()).max(2));
        }
        let fit = |side| saturating_u32((f64::from(side) * factor).floor()).max(1);
        Self::Linear {
            xs: weights(w, fit(w)),
            ys: weights(h, fit(h)),
        }
    }
    fn size(&self, w: u32, h: u32) -> (u32, u32) {
        match self {
            Self::Native => (w, h),
            Self::Blocks(by) => (w.div_ceil(*by), h.div_ceil(*by)),
            Self::Linear { xs, ys } => (
                u32::try_from(xs.len()).unwrap_or_default(),
                u32::try_from(ys.len()).unwrap_or_default(),
            ),
        }
    }
    fn convert(&self, mut image: RgbaImage) -> Option<Decoded> {
        let mut alpha = u8::MAX;
        let bgra = match self {
            Self::Native => {
                for p in image.as_chunks_mut::<4>().0 {
                    alpha &= p[3];
                    p.swap(0, 2);
                }
                image
            }
            Self::Blocks(by) => {
                let small = Reduced::of(image.into(), *by)?;
                if small.see_through {
                    alpha = 0;
                }
                small.bgra
            }
            Self::Linear { xs, ys } => {
                let w = usize::try_from(image.width()).ok()?;
                let rows = image.as_raw().as_chunks::<4>().0;
                let mut result = Vec::with_capacity(xs.len() * ys.len());
                for &(y, z, fy) in ys {
                    let top = rows.get(y * w..y * w + w)?;
                    let bottom = rows.get(z * w..z * w + w)?;
                    for &(x, b, fx) in xs {
                        let tex = [top[x], top[b], bottom[x], bottom[b]];
                        let weights = [(256 - fx) * (256 - fy), fx * (256 - fy), (256 - fx) * fy, fx * fy];
                        let blend = |k: usize, weights: [u32; 4]| {
                            u32::from(tex[0][k]) * weights[0]
                                + u32::from(tex[1][k]) * weights[1]
                                + u32::from(tex[2][k]) * weights[2]
                                + u32::from(tex[3][k]) * weights[3]
                        };
                        let opaque = tex[0][3] & tex[1][3] & tex[2][3] & tex[3][3] == 255;
                        let pixel = if opaque {
                            let channel = |k| u8::try_from((blend(k, weights) + 32768) >> 16).unwrap_or(255);
                            [channel(2), channel(1), channel(0), 255]
                        } else {
                            alpha = 0;
                            let weighted = std::array::from_fn(|i| weights[i] * u32::from(tex[i][3]));
                            let sum = weighted.iter().sum::<u32>();
                            let channel = |k| u8::try_from((blend(k, weighted) + sum / 2) / sum.max(1)).unwrap_or(255);
                            [
                                channel(2),
                                channel(1),
                                channel(0),
                                u8::try_from((sum + 32768) >> 16).unwrap_or(255),
                            ]
                        };
                        result.push(pixel);
                    }
                }
                let (width, height) = self.size(image.width(), image.height());
                RgbaImage::from_raw(width, height, result.into_flattened())?
            }
        };
        Some(Decoded {
            image: Arc::new(RenderImage::new([Frame::new(bgra)])),
            see_through: alpha != 255,
            sharpest: matches!(self, Self::Native),
        })
    }
}

/// Picture wrappers (and thus GPU tiles) belong to the views.
pub(super) struct Clip {
    // Share the worker's input so the lens sees the same file even after an edit on disk.
    original: Option<Arc<Vec<u8>>>,
    pub own: OwnSize,
    pub first: Arc<RenderImage>,
    pub rest: Vec<OnceLock<Arc<RenderImage>>>,
    pub delays: Vec<u32>,
    transparent: AtomicBool,
    failed: AtomicBool,
    held: u64,
}
impl Clip {
    pub(super) fn reduced(&self) -> bool {
        self.original.is_some()
    }

    /// Composite up to the paused frame, keeping just that canvas at native size.
    pub(super) fn for_colors(&self, frame: usize, needed: impl Fn() -> bool) -> Option<Decoded> {
        let mut stream = frames::Stream::open(self.original.as_ref()?, ImageFormat::Gif)?;
        for _ in 0..frame {
            if !needed() {
                return None;
            }
            stream.next_frame()?;
        }
        if !needed() {
            return None;
        }
        let canvas = stream.next_frame()?.into_buffer();
        if !needed() {
            return None;
        }
        Scale::Native.convert(canvas)
    }

    pub(super) fn transparent(&self) -> bool {
        self.transparent.load(Ordering::Relaxed)
    }
    pub(super) fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
    fn ready(&self) -> bool {
        self.rest.last().is_some_and(|f| f.get().is_some())
    }
}

pub(super) struct Source {
    bytes: Arc<Vec<u8>>,
    permit: Option<Permit>,
    scale: Scale,
    pub clip: Arc<Clip>,
}

impl Source {
    // The canvas has to start at zero for disposal and transparent subframes.
    // Frame zero has already gone to the UI and must not be published twice.
    pub(super) fn fill(self, needed: impl Fn() -> bool) -> Option<()> {
        let Self {
            bytes,
            permit: _hold,
            scale,
            clip,
        } = self;
        if !needed() {
            return None;
        }
        let mut stream = frames::Stream::open(&bytes, ImageFormat::Gif)?;
        stream.next_frame()?;
        for slot in &clip.rest {
            if !needed() {
                return None;
            }
            let canvas = stream.next_frame()?.into_buffer();
            if !needed() {
                return None;
            }
            let frame = scale.convert(canvas)?;
            if frame.see_through {
                clip.transparent.store(true, Ordering::Relaxed);
            }
            slot.set(frame.image).ok()?;
        }
        Some(())
    }

    pub(super) fn start(self, key: KeptKey, cx: &App) -> Ticket {
        if let Some(existing) = cached(&key) {
            return existing;
        }
        let ticket = Ticket {
            clip: self.clip.clone(),
            users: Arc::new(()),
        };
        let users = Arc::downgrade(&ticket.users);
        CACHE.with_borrow_mut(|cache| cache.add(key, ticket.clip.clone(), users.clone()));
        rest_later(cx);
        cx.background_executor()
            .spawn(async move {
                let clip = self.clip.clone();
                if self.fill(|| users.strong_count() > 0).is_none() {
                    clip.failed.store(true, Ordering::Relaxed);
                }
            })
            .detach();
        ticket
    }
}

/// A view owns a ticket. The cache doesn't keep an abandoned decode alive.
pub(super) struct Ticket {
    pub clip: Arc<Clip>,
    users: Arc<()>,
}
// The flag: no view held the movie at the last round of `let_go_unshown`.
#[derive(Default)]
struct Cache(VecDeque<(KeptKey, Arc<Clip>, Weak<()>, bool)>);
impl Cache {
    fn add(&mut self, key: KeptKey, clip: Arc<Clip>, users: Weak<()>) {
        self.0
            .retain(|(k, m, u, _)| k.path != key.path && !m.failed() && (m.ready() || u.strong_count() > 0));
        self.0.push_back((key, clip, users, false));
        while self.0.len() > CACHE_ITEMS || self.0.iter().map(|(_, m, _, _)| m.held).sum::<u64>() > CACHE_BYTES {
            self.0.pop_front();
        }
    }
    fn take(&mut self, key: &KeptKey) -> Option<Ticket> {
        let index = self.0.iter().position(|(k, _, _, _)| k == key)?;
        let (k, clip, users, _) = self.0.remove(index)?;
        if clip.failed() {
            return None;
        }
        let users = if clip.ready() { Arc::new(()) } else { users.upgrade()? };
        self.0.push_back((k, clip.clone(), Arc::downgrade(&users), false));
        Some(Ticket { clip, users })
    }
    // Drop the movies that no view has held since the round before, and say whether one is left.
    // A view holds the clip besides the cache, and so does the worker that still fills it.
    fn let_go_unshown(&mut self) -> bool {
        self.0.retain_mut(|(_, clip, _, unshown)| {
            let shown = Arc::strong_count(clip) > 1;
            let stays = shown || !*unshown;
            *unshown = !shown;
            stays
        });
        !self.0.is_empty()
    }
}
thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
    // The rounds of `rest_later` are under way.
    static RESTING: Cell<bool> = const { Cell::new(false) };
}
// The rounds end with their app. The next app on this thread starts its own.
struct Resting;
impl Drop for Resting {
    fn drop(&mut self) {
        RESTING.set(false);
    }
}
// A cached movie held up to `PER_MOVIE` for as long as Glint ran. Now the cache
// drops what no view shows, every `REST` until it is empty.
fn rest_later(cx: &App) {
    if RESTING.replace(true) {
        return;
    }
    cx.spawn(async move |cx| {
        let _resting = Resting;
        loop {
            cx.background_executor().timer(REST).await;
            if !CACHE.with_borrow_mut(Cache::let_go_unshown) {
                break;
            }
        }
    })
    .detach();
}
pub(super) fn cached(key: &KeptKey) -> Option<Ticket> {
    CACHE.with_borrow_mut(|cache| cache.take(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::pictures::gif;
    use image::{Rgba, RgbaImage};

    fn sample(count: usize) -> Source {
        let data = gif((8, 6), (8, 6), count, &[]);
        let plan = Plan::of(&data, (8, 6)).unwrap();
        plan.first(RgbaImage::new(8, 6).into(), data, None).unwrap().1
    }

    #[test]
    fn colors_replays_subframes_up_to_the_paused_one_only() {
        let mut bytes = gif((8192, 2), (1, 1), 3, &[]);
        // Each frame paints one red pixel just to the right of the last.
        bytes[13] = 255;
        let offsets: Vec<_> = bytes
            .windows(4)
            .enumerate()
            .filter_map(|(i, block)| (block == [0x21, 0xf9, 4, 0]).then_some(i + 9))
            .collect();
        bytes[offsets[1]] = 1;
        bytes[offsets[2]] = 2;
        let plan = Plan::of(&bytes, (8192, 2)).unwrap();
        let encoded = u64::try_from(bytes.len()).unwrap();
        let (first, source) = plan.first(RgbaImage::new(8192, 2).into(), bytes, None).unwrap();
        let clip = source.clip.clone();
        assert!(!first.sharpest);
        assert_eq!(clip.held, 4096 * 4 * 3 + encoded);
        source.fill(|| true).unwrap();
        let native = clip.for_colors(1, || true).unwrap();
        assert!(native.sharpest);
        let pixels = native.image.as_bytes(0).unwrap();
        assert_eq!(pixels.len(), 8192 * 2 * 4);
        assert_eq!(&pixels[..12], &[0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 0, 0]);
        let calls = Cell::new(0);
        assert!(
            clip.for_colors(2, || {
                calls.set(calls.get() + 1);
                calls.get() < 2
            })
            .is_none()
        );
        assert_eq!(calls.get(), 2);
        assert!(!sample(2).clip.reduced());
    }

    #[test]
    fn the_budget_is_chosen_before_a_pixel_is_decoded() {
        for (w, h, n) in [(800, 1207, 64), (638, 640, 171), (1920, 1080, 250), (264, 300, 10)] {
            let scale = Scale::new(w, h, n, 0);
            let (x, y) = scale.size(w, h);
            assert!(u64::from(x) * u64::from(y) * 4 * n <= PER_MOVIE);
            assert!(x <= w && y <= h);
        }
        let down = Scale::Linear {
            xs: weights(2, 1),
            ys: weights(1, 1),
        };
        let image = RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 0])
            }
        });
        let held = down.convert(image).unwrap();
        assert!(held.see_through);
        assert_eq!(&held.image.as_bytes(0).unwrap()[..4], &[0, 0, 255, 128]);
    }

    #[test]
    fn pending_work_is_shared_and_cancelled_when_the_last_view_goes_away() {
        let key = KeptKey {
            path: "preview.gif".into(),
            modified: 7,
            size: 2400,
        };
        let mut kept = Cache::default();
        let source = sample(4);
        let clip = source.clip.clone();
        let users = Arc::new(());
        let needed = Arc::downgrade(&users);
        kept.add(key.clone(), clip.clone(), needed.clone());
        let pane = kept.take(&key).unwrap();
        assert!(Arc::ptr_eq(&pane.clip, &clip));
        drop(users);
        assert!(needed.upgrade().is_some());
        drop(pane);
        assert!(source.fill(|| needed.strong_count() > 0).is_none());
        assert!(kept.take(&key).is_none());
        assert!(clip.rest[0].get().is_none());
    }

    #[test]
    fn a_complete_movie_survives_its_view_but_a_changed_file_gets_a_cache_miss() {
        let key = KeptKey {
            path: "return.gif".into(),
            modified: 11,
            size: 13,
        };
        let mut kept = Cache::default();
        let source = sample(4);
        let clip = source.clip.clone();
        source.fill(|| true).unwrap();
        kept.add(key.clone(), clip.clone(), Weak::new());
        assert!(Arc::ptr_eq(&kept.take(&key).unwrap().clip, &clip));
        assert!(
            kept.take(&KeptKey {
                modified: 12,
                ..key.clone()
            })
            .is_none()
        );
        assert!(
            kept.take(&KeptKey {
                size: 14,
                ..key.clone()
            })
            .is_none()
        );
        for i in 0..CACHE_ITEMS {
            kept.add(
                KeptKey {
                    path: format!("{i}.gif").into(),
                    ..key.clone()
                },
                clip.clone(),
                Weak::new(),
            );
        }
        assert!(kept.take(&key).is_none());
    }

    #[test]
    fn a_movie_left_behind_is_dropped_after_a_full_round_without_a_view() {
        let key = KeptKey {
            path: "left.gif".into(),
            modified: 3,
            size: 9,
        };
        let mut kept = Cache::default();
        let source = sample(4);
        let clip = source.clip.clone();
        source.fill(|| true).unwrap();
        kept.add(key.clone(), clip, Weak::new());
        let view = kept.take(&key).unwrap();
        assert!(kept.let_go_unshown() && kept.let_go_unshown(), "a view shows it");
        drop(view);
        assert!(kept.let_go_unshown(), "it was shown since the round before");
        // Going back to it in time starts the wait again.
        drop(kept.take(&key).unwrap());
        assert!(kept.let_go_unshown());
        assert!(!kept.let_go_unshown(), "nothing is left");
        assert!(kept.take(&key).is_none());
    }
}
