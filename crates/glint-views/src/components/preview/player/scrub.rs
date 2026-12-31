//! Scrubbing a video over its tile in the grid: with the pointer on the tile, the video at the point the pointer is at
//! across it (ten frames, read once the pointer has stayed for a moment), with where that is below.
//!
//! glint-core's `video_frames` reads the frames with Media Foundation's source reader, in the BGRA GPUI draws, and hands
//! over each as it comes: the one under the pointer first, and none any more once the pointer has left the tile. The
//! frames of the last few videos are kept (`BUDGET` bytes of them), so running the pointer over a tile again is at once.
//!
//! Frames a [`Scrub`] drew are let go of the GPU's atlas when the pointer leaves, and by
//! [`crate::components::preview::picture::release_retired`] if the tile goes away first.

use super::engine::clock;
use super::sources::player_sources;
use super::{PlayerSources, retire};
use crate::explorer::same_item;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::scrub::{Pointer, Strip, VideoFrame, nearest, place_at};
use glint_model::entries::FileEntry;
use gpui_kit::{Bounds, MouseMoveEvent, ObjectFit, Pixels, RenderImage, StyledImage as _, Task, canvas, img};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How many frames are read across a video (`COUNT`).
pub const COUNT: usize = 10;
/// How many bytes of frames are kept for videos scrubbed before.
const BUDGET: usize = 48 << 20;
/// How long the pointer stays on a tile before its video is opened. One that only crosses the tile opens none.
pub(super) const STAYS_FOR: Duration = Duration::from_millis(150);

/// The frames read so far of a video at a width.
#[derive(Clone, Debug, Default)]
pub struct Frames {
    /// The video's length in seconds, 0 when it didn't say.
    pub seconds: f64,
    /// The pictures, first to last, without those that aren't read yet.
    images: [Option<Arc<RenderImage>>; COUNT],
}

impl Frames {
    /// Adds a frame that core read. Whether it was one: of a place there is, and as large as it says.
    pub fn add(&mut self, frame: VideoFrame) -> bool {
        let VideoFrame {
            place,
            width,
            height,
            seconds,
            bgra,
        } = frame;
        let size = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4));
        let Some(image) = self.images.get_mut(place) else {
            return false;
        };
        if bgra.is_empty() || size != Some(bgra.len()) {
            return false;
        }
        *image = super::mf::bgra_image(width, height, bgra);
        self.seconds = if seconds.is_finite() { seconds.max(0.) } else { 0. };
        image.is_some()
    }

    /// The picture for the pointer `at` (0 to 1) across the tile: the frame whose tenth it falls in, or the nearest one
    /// that is read.
    #[must_use]
    pub fn at(&self, at: f32) -> Option<&Arc<RenderImage>> {
        let place = nearest(COUNT, place_at(at, COUNT), |place| self.images[place].is_some())?;
        self.images[place].as_ref()
    }

    /// The pictures that are read.
    fn read(&self) -> impl Iterator<Item = &Arc<RenderImage>> {
        self.images.iter().flatten()
    }

    /// For each frame, whether it is read.
    fn there(&self) -> Vec<bool> {
        self.images.iter().map(Option::is_some).collect()
    }

    /// The bytes these frames take.
    fn cost(&self) -> usize {
        self.read().filter_map(|image| image.as_bytes(0)).map(<[u8]>::len).sum()
    }
}

/// A video, by its path, size and date, and the width its frames are read at. Another size or date under the same
/// name is another video, written over the first.
#[derive(Clone, Debug)]
struct Key {
    path: PathBuf,
    size: u64,
    modified: i64,
    width: u32,
}

impl Key {
    fn of(entry: &FileEntry, width: u32) -> Self {
        Key {
            path: entry.path.clone(),
            size: entry.size,
            modified: entry.modified,
            width,
        }
    }

    fn same_video(&self, other: &Key) -> bool {
        self.size == other.size && self.modified == other.modified && same_item(&self.path, &other.path)
    }
}

thread_local! {
    /// Frames read before, newest last. Kept apart from the overlays, which live only while the pointer is on their
    /// tile.
    static CACHE: RefCell<Vec<(Key, Frames)>> = const { RefCell::new(Vec::new()) };
}

fn cached(key: &Key) -> Option<Frames> {
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let at = cache
            .iter()
            .position(|(kept, _)| kept.width == key.width && kept.same_video(key))?;
        let found = cache.remove(at);
        let frames = found.1.clone();
        cache.push(found);
        Some(frames)
    })
}

/// Keeps `frames` for `key`, in place of those read for the file before it was written over, and within `BUDGET`.
fn remember(key: Key, frames: Frames) {
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.retain(|(kept, _)| {
            !same_item(&kept.path, &key.path) || (kept.same_video(&key) && kept.width != key.width)
        });
        cache.push((key, frames));
        let mut total: usize = cache.iter().map(|(_, f)| f.cost()).sum();
        while total > BUDGET && cache.len() > 1 {
            total -= cache.remove(0).1.cost();
        }
    });
}

/// The overlay began to show a frame, or stopped ([`Scrub::showing`]): what is under it is drawn without its picture
/// meanwhile, since a thumbnail of another shape (a cover, another moment) would stand out round the frame ([#48]).
///
/// [#48]: https://github.com/shadijhade/glint/issues/48
pub struct ShowingChanged;

impl EventEmitter<ShowingChanged> for Scrub {}

/// The frames that aren't there yet, on their way. Dropping this ends their reading.
struct Reading {
    /// Where the pointer is, for core to read the frame there next.
    pointer: Arc<Pointer>,
    _task: Task<()>,
}

/// The tile's overlay.
pub struct Scrub {
    key: Key,
    sources: PlayerSources,
    /// None until the first one is there.
    frames: Option<Frames>,
    /// The pointer across the tile, 0 to 0.999; none while it is off the tile.
    at: Option<f32>,
    hovering: bool,
    /// Whether a frame of `frames` is (or may be) in the GPU's atlas.
    drawn: bool,
    area: Rc<Cell<Bounds<Pixels>>>,
    /// As long as the pointer is on the tile, at the most.
    reading: Option<Reading>,
}

impl Scrub {
    /// The width to ask for on a tile `box_px` wide (logical pixels) on a screen of `scale`: the tile's width in
    /// device pixels, at most two device pixels to a logical one.
    #[must_use]
    pub fn width_for(box_px: f32, scale: f32) -> u32 {
        glint_model::num::saturating_u32((box_px * scale.min(2.)).round().max(1.))
    }

    /// An overlay for the video `entry`, to be read at `width` pixels across.
    pub fn new(entry: &FileEntry, width: u32, cx: &mut Context<Self>) -> Self {
        Scrub {
            key: Key::of(entry, width),
            sources: player_sources(cx),
            frames: None,
            at: None,
            hovering: false,
            drawn: false,
            area: Rc::new(Cell::new(Bounds::default())),
            reading: None,
        }
    }

    /// Normalized `[0..0.999]` cursor fraction across the tile, accounting for RTL mirroring.
    fn fraction(&self, x: Pixels) -> Option<f32> {
        let area = self.area.get();
        let width = f32::from(area.size.width);
        if width <= 0. {
            return None;
        }
        let raw = ((f32::from(x) - f32::from(area.origin.x)) / width).clamp(0., 0.999);
        Some(if crate::i18n::is_rtl() { 0.999 - raw } else { raw })
    }

    /// Whether a frame of the video is over the tile: the pointer is on it, and one of its frames is read.
    #[must_use]
    pub fn showing(&self) -> bool {
        self.at.is_some() && self.frames.is_some()
    }

    /// Makes a change that may start or stop [`Self::showing`], and tells of it when it did.
    fn changing(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Self)) {
        let before = self.showing();
        change(self);
        if self.showing() != before {
            cx.emit(ShowingChanged);
        }
    }

    /// Where the pointer is across the tile, if it is on it.
    #[cfg(test)]
    #[must_use]
    pub fn at(&self) -> Option<f32> {
        self.at
    }

    /// The frames, once one is in.
    #[cfg(test)]
    #[must_use]
    pub fn frames(&self) -> Option<&Frames> {
        self.frames.as_ref()
    }

    /// The pointer came onto the tile: the frames that were read before are there at once, and the others are read if it
    /// stays ([`STAYS_FOR`]).
    pub(super) fn enter(&mut self, cx: &mut Context<Self>) {
        self.hovering = true;
        if self.reading.is_some() {
            return;
        }
        if self.frames.is_none()
            && let Some(frames) = cached(&self.key)
        {
            self.changing(cx, |this| this.frames = Some(frames));
        }
        let there = self.frames.as_ref().map_or_else(|| vec![false; COUNT], Frames::there);
        if there.iter().all(|there| *there) {
            return;
        }
        let pointer = Arc::new(Pointer::default());
        pointer.move_to(self.at.unwrap_or_default());
        let strip = Strip {
            path: self.key.path.clone(),
            width: self.key.width,
            there,
            pointer: Arc::downgrade(&pointer),
        };
        let read = self.sources.frames.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAYS_FOR).await;
            let frames = read(strip);
            while let Ok(frame) = frames.recv().await {
                if this.update(cx, |this, cx| this.add(frame, cx)).is_err() {
                    return;
                }
            }
            this.update(cx, |this, _| this.reading = None).ok();
        });
        self.reading = Some(Reading { pointer, _task: task });
    }

    /// A frame is there: it is shown if it is the nearest to the pointer, and kept for the next time.
    fn add(&mut self, frame: VideoFrame, cx: &mut Context<Self>) {
        let mut frames = self.frames.clone().unwrap_or_default();
        if !frames.add(frame) {
            return;
        }
        remember(self.key.clone(), frames.clone());
        self.changing(cx, |this| this.frames = Some(frames));
        cx.notify();
    }

    /// The pointer left: no more frames are read, nothing is drawn, and the pictures are let go of the atlas by the next
    /// frame.
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        self.hovering = false;
        self.reading = None;
        if self.at.is_some() {
            self.changing(cx, |this| this.at = None);
            cx.notify();
        }
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.hovering {
            return;
        }
        let Some(across) = self.fraction(event.position.x) else {
            return;
        };
        if self.at != Some(across) {
            if let Some(reading) = &self.reading {
                reading.pointer.move_to(across);
            }
            self.changing(cx, |this| this.at = Some(across));
            cx.notify();
        }
    }
}

impl Drop for Scrub {
    fn drop(&mut self) {
        if self.drawn
            && let Some(frames) = &self.frames
        {
            frames.read().cloned().for_each(retire);
        }
    }
}

impl Render for Scrub {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        // Off the tile: what was drawn goes back from the atlas.
        if self.at.is_none() && self.drawn {
            if let Some(frames) = &self.frames {
                release_images(window, frames.read().cloned());
            }
            self.drawn = false;
        }
        let area = self.area.clone();
        let id = cx.entity_id();
        let measuring = canvas(
            move |bounds, window, _| {
                if area.get() != bounds {
                    area.set(bounds);
                    // Not `cx.notify` here: GPUI drops a redraw asked for during a draw.
                    window.on_next_frame(move |_, cx| cx.notify(id));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let shown = self.at.zip(self.frames.as_ref());
        let shown = shown.map(|(at, frames)| (at, frames.seconds, frames.at(at).cloned()));
        let overlay = shown.map(|(at, seconds, image)| {
            self.drawn |= image.is_some();
            let label = (seconds > 0.).then(|| clock(f64::from(at) * seconds));
            let track = div()
                .absolute()
                .bottom(space(1.))
                .left(space(1.))
                .right(space(1.))
                .h(px(2.))
                .rounded_full()
                .bg(black().opacity(0.35))
                .child(div().h_full().w(relative(at)).rounded_full().bg(t.primary));
            div()
                .absolute()
                .size_full()
                .children(image.map(|image| {
                    img(image)
                        .object_fit(ObjectFit::Contain)
                        .absolute()
                        .size_full()
                        .rounded(theme::size::RADIUS_SM)
                }))
                .child(track)
                .children(label.map(|label| {
                    let tag = div()
                        .id("scrub-time")
                        .role(Role::Status)
                        .aria_label(t!("At {time}", time = label.clone()))
                        .test_support()
                        .absolute()
                        .top(space(1.))
                        .rounded(theme::size::RADIUS_SM)
                        .bg(black().opacity(0.55))
                        .px(space(1.))
                        .text_size(theme::size::XXS)
                        .text_color(white())
                        .child(label);
                    // `end-1`: the end edge, which is the left one in Arabic.
                    if crate::i18n::is_rtl() {
                        tag.left(space(1.))
                    } else {
                        tag.right(space(1.))
                    }
                }))
        });
        div()
            .id("video-scrub")
            .test_support()
            .absolute()
            .size_full()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if *hovered {
                    this.enter(cx);
                } else {
                    this.leave(cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.moved(event, cx)))
            .child(measuring)
            .children(overlay)
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::frame;
    use super::*;

    #[test]
    fn a_frame_that_core_read_becomes_a_picture_as_it_is() {
        let mut frames = Frames::default();
        assert!(frames.at(0.).is_none());
        assert!(frames.add(frame(1, 125.5)));
        assert_eq!(frames.seconds, 125.5);
        // Frame 1 is RGBA (10, 20, 30, 255): GPUI's BGRA has blue first.
        let picture = frames.at(0.1).and_then(|image| image.as_bytes(0)).expect("a picture");
        assert_eq!(&picture[..4], &[30, 20, 10, 255]);
    }

    #[test]
    fn a_frame_of_the_wrong_size_or_of_no_place_is_nothing() {
        let is_one = |change: fn(&mut VideoFrame)| {
            let mut frame = frame(1, 1.);
            change(&mut frame);
            Frames::default().add(frame)
        };
        assert!(is_one(|_| {}));
        assert!(!is_one(|frame| {
            frame.bgra.pop();
        }));
        assert!(!is_one(|frame| (frame.width, frame.bgra) = (0, Vec::new())));
        assert!(!is_one(|frame| (frame.width, frame.height) = (u32::MAX, u32::MAX)));
        assert!(!is_one(|frame| frame.place = COUNT));
    }

    #[test]
    fn the_nearest_frame_stands_for_one_that_is_not_read_yet() {
        let mut frames = Frames::default();
        // The place of the picture that is shown, by its red.
        let shown = |frames: &Frames, at: f32| frames.at(at)?.as_bytes(0).map(|bytes| bytes[2] / 10);
        assert_eq!(shown(&frames, 0.5), None);
        frames.add(frame(2, 0.));
        frames.add(frame(7, 0.));
        assert_eq!(
            [0., 0.2, 0.45, 0.55, 0.999].map(|at| shown(&frames, at)),
            [2, 2, 2, 7, 7].map(Some)
        );
        frames.add(frame(5, 0.));
        assert_eq!(shown(&frames, 0.55), Some(5));
        assert_eq!(frames.there().iter().filter(|there| **there).count(), 3);
    }

    fn small(seconds: u32) -> Frames {
        let mut frames = Frames::default();
        assert!(frames.add(frame(0, f64::from(seconds))));
        frames
    }

    fn key(path: &str, size: u64, modified: i64, width: u32) -> Key {
        Key {
            path: path.into(),
            size,
            modified,
            width,
        }
    }

    #[test]
    fn the_cache_keeps_the_newest_within_its_budget() {
        remember(key("C:\\a.mp4", 10, 1, 64), small(1));
        remember(key("C:\\B.mp4", 10, 1, 64), small(2));
        assert_eq!(cached(&key("c:\\b.MP4", 10, 1, 64)).map(|f| f.seconds), Some(2.));
        assert!(
            cached(&key("C:\\a.mp4", 10, 1, 128)).is_none(),
            "another width is another read"
        );
        assert_eq!(cached(&key("C:\\a.mp4", 10, 1, 64)).map(|f| f.seconds), Some(1.));
    }

    #[test]
    fn a_video_written_over_under_its_name_is_read_again() {
        remember(key("C:\\clip.mp4", 1000, 5, 64), small(1));
        remember(key("C:\\clip.mp4", 1000, 5, 128), small(2));
        assert_eq!(cached(&key("C:\\clip.mp4", 1000, 5, 64)).map(|f| f.seconds), Some(1.));
        // Written again (another date), or another size: not the video those frames are of.
        assert!(cached(&key("C:\\clip.mp4", 1000, 6, 64)).is_none());
        assert!(cached(&key("C:\\clip.mp4", 2000, 5, 64)).is_none());
        // The new video's frames take the place of the old one's, at every width.
        remember(key("C:\\clip.mp4", 2000, 6, 64), small(3));
        assert_eq!(cached(&key("C:\\clip.mp4", 2000, 6, 64)).map(|f| f.seconds), Some(3.));
        assert!(cached(&key("C:\\clip.mp4", 1000, 5, 64)).is_none());
        assert!(cached(&key("C:\\clip.mp4", 1000, 5, 128)).is_none());
    }

    #[test]
    fn frames_cost_what_is_read_of_them() {
        let mut frames = small(1);
        assert_eq!(frames.cost(), 4 * 2 * 4);
        frames.add(frame(3, 1.));
        assert_eq!(frames.cost(), 2 * 4 * 2 * 4);
    }

    #[test]
    fn a_tiles_width_is_its_device_pixels_up_to_double() {
        assert_eq!(Scrub::width_for(200., 1.), 200);
        assert_eq!(Scrub::width_for(200., 1.25), 250);
        assert_eq!(Scrub::width_for(200., 3.), 400);
    }
}
