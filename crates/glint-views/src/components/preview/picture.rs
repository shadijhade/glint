//! A picture, drawn here: fit, zoom and pan, what shows through it, the color picker, Copy text, Rotate and
//! Wallpaper.
//!
//! The file is read and decoded on a background thread (GPUI's own decoders: PNG, JPEG with its EXIF turn, GIF and WebP
//! with their frames, BMP, TIFF, ICO, Netpbm and SVG). A picture those can't read (HEIC, AVIF, RAW, PSD…) is shown from
//! Windows' own thumbnail of it, large. A picture in an archive is copied out to a temp file first. Only
//! the picture on screen is held. When the view goes, its image is let go of the GPU's atlas by the next frame
//! ([`release_retired`]).

mod decode;
mod draw;
mod tools;

use super::more::{self, OpenMore};
use super::sources::{Sources, sources};
use super::states::Waiting;
use crate::components::menus::on_disk;
use crate::explorer;
use crate::kit::prelude::*;
use crate::{clipboard, t};
use glint_model::entries::{FileEntry, is_archived};
use glint_model::format::plural;
use gpui_kit::{Bounds, EntityId, RenderImage, ScrollEvent, Size, Task, canvas, point, size};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

#[cfg(test)]
pub(super) use decode::has_alpha;
pub use decode::sniff;
use decode::{decode_file, decode_thumbnail, with_alpha};
#[cfg(test)]
pub(super) use tools::force_inline;

/// The biggest file decoded here; a bigger one is shown from Windows' thumbnail if it has one.
const MAX_BYTES: u64 = 64 << 20;
/// Pictures Windows' imaging component rotates in place (`ROTATE_EXTS`).
const ROTATE_EXTS: [&str; 7] = ["jpg", "jpeg", "png", "bmp", "tif", "tiff", "jfif"];
/// Those it can set as the desktop background (`WALLPAPER_EXTS`).
const WALLPAPER_EXTS: [&str; 10] = ["jpg", "jpeg", "png", "bmp", "gif", "tif", "tiff", "jfif", "webp", "jxr"];
/// The wheel's step, and the zoom's limits.
const ZOOM_STEP: f32 = 1.2;
const MAX_ZOOM: f32 = 8.;
/// The color picker's lens: pixels either side of the one under the pointer, and the size each is drawn at.
const RADIUS: i32 = 11;
const CELL: f32 = 4.;
/// The checks behind a transparent picture: a cell's size (a 16 px tile is 2 x 2 of these).
const CHECK: f32 = 8.;
/// Near black and white: what shows through a picture when the checks are off. (Not theme tokens: the
/// backdrop is a choice about the picture, not about the app.)
const DARK_BACKDROP: u32 = 0x09_09_0b;
const LIGHT_BACKDROP: u32 = 0xff_ff_ff;

thread_local! {
    /// Pictures whose view has gone, until a frame can let them go of the GPU's atlas.
    static RETIRED: RefCell<Vec<Arc<RenderImage>>> = const { RefCell::new(Vec::new()) };
}

/// Hands over a picture that is no longer shown, which the next frame lets go of the GPU's atlas.
pub(crate) fn retire(image: Arc<RenderImage>) {
    RETIRED.with(|retired| retired.borrow_mut().push(image));
}

/// Lets pictures that are no longer shown go of the GPU's atlas. Call once per frame from a view that has the
/// window (the pane's render does).
pub fn release_retired(window: &mut Window) {
    let retired = RETIRED.with(|retired| std::mem::take(&mut *retired.borrow_mut()));
    release_images(window, retired);
}

/// What shows through a transparent picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backdrop {
    /// Checks.
    #[default]
    Checks,
    Dark,
    Light,
}

impl Backdrop {
    fn next(self) -> Self {
        match self {
            Backdrop::Checks => Backdrop::Dark,
            Backdrop::Dark => Backdrop::Light,
            Backdrop::Light => Backdrop::Checks,
        }
    }

    fn label(self) -> SharedString {
        match self {
            Backdrop::Checks => t!("Checks"),
            Backdrop::Dark => t!("Dark"),
            Backdrop::Light => t!("Light"),
        }
    }
}

/// A decoded picture and its size in pixels.
#[derive(Clone)]
struct Ready {
    image: Arc<RenderImage>,
    width: u32,
    height: u32,
    /// Some of it is see-through: only then is there a backdrop to choose.
    alpha: bool,
}

enum Load {
    Loading,
    Failed(SharedString),
    Ready(Ready),
}

/// The color picker's reading under the pointer.
#[derive(Clone)]
struct Loupe {
    /// The pointer, in the window.
    at: Point<Pixels>,
    /// `#RRGGBB`.
    hex: SharedString,
    color: u32,
    /// The pixels around it, row by row, `0xRRGGBB` (a side of `2 * RADIUS + 1`; outside the picture, 0).
    cells: Vec<u32>,
}

/// A picture on screen, with its tools.
pub struct PictureView {
    entry: FileEntry,
    sources: Sources,
    load: Load,
    waiting: Entity<Waiting>,
    zoom: f32,
    pan: Point<Pixels>,
    /// Where the pointer went down and where the pan was then.
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    backdrop: Backdrop,
    loupe_on: bool,
    loupe: Option<Loupe>,
    /// The space the picture may take, measured while drawing (a frame later it is used).
    area: Rc<Cell<Size<Pixels>>>,
    /// Where the fitted picture was drawn last.
    frame: Rc<Cell<Bounds<Pixels>>>,
    reading: bool,
    rotating: bool,
    /// The "..." of the tools under the picture, while its menu is open.
    menu: Option<OpenMore>,
    task: Option<Task<()>>,
}

impl PictureView {
    /// The picture of `entry`; its decoding starts at once, off the UI thread.
    pub fn new(entry: FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let waiting = cx.new(|cx| Waiting::new(is_archived(&entry).then(|| t!("Extracting from the archive…")), cx));
        let mut view = PictureView {
            entry,
            sources: sources(cx),
            load: Load::Loading,
            waiting,
            zoom: 1.,
            pan: Point::default(),
            drag: None,
            backdrop: Backdrop::default(),
            loupe_on: false,
            loupe: None,
            area: Rc::new(Cell::new(Size::default())),
            frame: Rc::new(Cell::new(Bounds::default())),
            reading: false,
            rotating: false,
            menu: None,
            task: None,
        };
        view.load(window, cx);
        view
    }

    /// Whether the picture is in (drawn or failed), so there is something to show in the place of the wait.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        !matches!(self.load, Load::Loading)
    }

    /// The picture's size in pixels once it has been decoded.
    #[cfg(test)]
    #[must_use]
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        match &self.load {
            Load::Ready(ready) => Some((ready.width, ready.height)),
            _ => None,
        }
    }

    /// Whether it failed (or is too big), and the reason.
    #[cfg(test)]
    #[must_use]
    pub fn failure(&self) -> Option<&str> {
        match &self.load {
            Load::Failed(note) => Some(note),
            _ => None,
        }
    }

    /// The zoom, 1 to 8.
    #[cfg(test)]
    #[must_use]
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Says the picture is (or is not) see-through, as reading its pixels would.
    #[cfg(test)]
    pub fn set_alpha(&mut self, alpha: bool, cx: &mut Context<Self>) {
        if let Load::Ready(ready) = &mut self.load {
            ready.alpha = alpha;
            cx.notify();
        }
    }

    /// What shows through it.
    #[cfg(test)]
    #[must_use]
    pub fn backdrop(&self) -> Backdrop {
        self.backdrop
    }

    fn local(&self) -> bool {
        on_disk(&self.entry)
    }

    fn rotatable(&self) -> bool {
        self.local() && ROTATE_EXTS.contains(&self.entry.ext())
    }

    fn can_be_wallpaper(&self) -> bool {
        self.local() && WALLPAPER_EXTS.contains(&self.entry.ext())
    }

    /// Reads and decodes the file in the background.
    fn load(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.retire();
        self.load = Load::Loading;
        let sources = self.sources.clone();
        let entry = self.entry.clone();
        let renderer = cx.svg_renderer();
        self.task = Some(cx.spawn(async move |this, cx| {
            // A picture in an archive is shown from a temp copy.
            let path = if is_archived(&entry) {
                match (sources.extract)(&entry.path).await {
                    Ok(path) => path,
                    Err(error) => {
                        this.update(cx, |this, cx| this.failed(error.to_string().into(), cx))
                            .ok();
                        return;
                    }
                }
            } else {
                entry.path.clone()
            };
            let too_big = entry.size > MAX_BYTES;
            let ext = entry.ext().to_string();
            let (read_path, read_renderer) = (path.clone(), renderer.clone());
            let mut decoded = cx
                .background_executor()
                .spawn(async move {
                    if too_big {
                        None
                    } else {
                        decode_file(&read_path, &ext, read_renderer).map(with_alpha)
                    }
                })
                .await;
            if decoded.is_none() {
                // HEIC, AVIF, RAW, PSD…: Windows can draw them, as a thumbnail.
                let answer = (sources.thumbnail)(&path, entry.modified, entry.size).await;
                decoded = cx
                    .background_executor()
                    .spawn(async move { answer.ok().and_then(|thumb| decode_thumbnail(&thumb)).map(with_alpha) })
                    .await;
            }
            this.update(cx, |this, cx| match decoded {
                Some((image, alpha)) => this.decoded(image, alpha, cx),
                None if too_big => this.failed(t!("Too big to preview here: open it to read it."), cx),
                // Why the file couldn't be read isn't said: the person is told in plain words.
                None => this.failed(t!("This image can't be shown here"), cx),
            })
            .ok();
        }));
    }

    fn decoded(&mut self, image: Arc<RenderImage>, alpha: bool, cx: &mut Context<Self>) {
        let size = image.size(0);
        self.load = Load::Ready(Ready {
            alpha,
            width: u32::try_from(size.width.0).unwrap_or(0),
            height: u32::try_from(size.height.0).unwrap_or(0),
            image,
        });
        cx.notify();
    }

    fn failed(&mut self, note: SharedString, cx: &mut Context<Self>) {
        self.load = Load::Failed(note);
        cx.notify();
    }

    /// The picture on screen goes to the retired list, to be let go of the GPU.
    fn retire(&mut self) {
        if let Load::Ready(ready) = std::mem::replace(&mut self.load, Load::Loading) {
            retire(ready.image);
        }
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.zoom = zoom.clamp(1., MAX_ZOOM);
        if self.zoom <= 1. {
            self.pan = Point::default();
        }
        self.loupe = None;
        cx.notify();
    }

    /// The wheel: up zooms in (a step of 1.2, rounded to two places).
    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(factor) = wheel_zoom(event, ZOOM_STEP) else {
            return;
        };
        let next = ((self.zoom * factor) * 100.).round() / 100.;
        self.set_zoom(next, cx);
    }

    fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(1., cx);
    }

    /// The picture's rectangle on screen now: the fitted frame, zoomed about its center and panned.
    fn picture_bounds(&self) -> Bounds<Pixels> {
        let frame = self.frame.get();
        let (w, h) = (frame.size.width * self.zoom, frame.size.height * self.zoom);
        Bounds {
            origin: point(
                frame.origin.x + (frame.size.width - w) / 2. + self.pan.x,
                frame.origin.y + (frame.size.height - h) / 2. + self.pan.y,
            ),
            size: size(w, h),
        }
    }

    /// The color under the pointer, with the pixels around it; `None` outside the picture.
    fn read_loupe(&self, at: Point<Pixels>) -> Option<Loupe> {
        let Load::Ready(ready) = &self.load else { return None };
        let frame = self.frame.get();
        let rect = self.picture_bounds();
        if !frame.contains(&at) || !rect.contains(&at) || rect.size.width <= px(0.) || rect.size.height <= px(0.) {
            return None;
        }
        let rel_x = (at.x - rect.origin.x) / rect.size.width;
        let rel_y = (at.y - rect.origin.y) / rect.size.height;
        let bytes = ready.image.as_bytes(0)?;
        let (width, height) = (i64::from(ready.width), i64::from(ready.height));
        if width == 0 || height == 0 {
            return None;
        }
        let px_x = glint_model::num::saturating_i64((rel_x * glint_model::num::nearest_f32(ready.width)).floor())
            .clamp(0, width - 1);
        let px_y = glint_model::num::saturating_i64((rel_y * glint_model::num::nearest_f32(ready.height)).floor())
            .clamp(0, height - 1);
        let at_pixel = |x: i64, y: i64| -> u32 {
            if x < 0 || y < 0 || x >= width || y >= height {
                return 0;
            }
            let Ok(start) = usize::try_from((y * width + x) * 4) else {
                return 0;
            };
            // GPUI keeps pictures as BGRA.
            match bytes.get(start..start + 3) {
                Some([blue, green, red]) => (u32::from(*red) << 16) | (u32::from(*green) << 8) | u32::from(*blue),
                _ => 0,
            }
        };
        let color = at_pixel(px_x, px_y);
        let mut cells = Vec::with_capacity(((2 * RADIUS + 1) * (2 * RADIUS + 1)) as usize);
        for y in -RADIUS..=RADIUS {
            for x in -RADIUS..=RADIUS {
                cells.push(at_pixel(px_x + i64::from(x), px_y + i64::from(y)));
            }
        }
        Some(Loupe {
            at,
            hex: format!("#{color:06X}").into(),
            color,
            cells,
        })
    }

    fn pointer_moved(&mut self, at: Point<Pixels>, pressed: bool, cx: &mut Context<Self>) {
        if let Some((from, pan)) = self.drag {
            if pressed {
                self.pan = point(pan.x + (at.x - from.x), pan.y + (at.y - from.y));
                cx.notify();
            } else {
                self.drag = None;
            }
        } else if self.loupe_on {
            self.loupe = self.read_loupe(at);
            cx.notify();
        }
    }

    fn pointer_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.click_count == 2 {
            let next = if self.zoom > 1. { 1. } else { 2. };
            self.set_zoom(next, cx);
            return;
        }
        if self.loupe_on {
            if let Some(loupe) = self.loupe.clone() {
                let notice = match clipboard::copy_text(cx, loupe.hex.to_string()) {
                    Ok(()) => Notification::success(t!("Copied {hex}", hex = loupe.hex)),
                    Err(clipboard::NotCopied) => clipboard::not_copied(t!("Couldn't copy {hex}", hex = loupe.hex)),
                };
                window.push_notification(notice, cx);
            }
            return;
        }
        if self.zoom > 1. {
            self.drag = Some((event.position, self.pan));
        }
    }

    fn stop_dragging(&mut self) {
        self.drag = None;
    }

    /// Copy text: the text in it, read by Windows' OCR, to the clipboard. The text goes there even if the window
    /// closed meanwhile, as only the notice needs the window.
    fn copy_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading {
            return;
        }
        self.reading = true;
        cx.notify();
        let running = (self.sources.ocr)(&self.entry.path);
        cx.spawn_in(window, async move |this, cx| {
            let lines = running.await;
            let notice = AsyncApp::update(cx, |cx| match lines {
                Ok(lines) if lines.is_empty() => Notification::info(t!("No text found in this picture")),
                Ok(lines) => match clipboard::copy_text(cx, lines.join("\n")) {
                    Ok(()) => {
                        let title = if lines.len() == 1 {
                            t!("Copied a line of text")
                        } else {
                            t!("Copied {lines} of text", lines = plural(lines.len(), "line"))
                        };
                        Notification::success(lines.first().cloned().unwrap_or_default()).title(title)
                    }
                    Err(clipboard::NotCopied) => clipboard::not_copied(t!("Couldn't copy the text in the picture")),
                },
                Err(error) => Notification::error(error.to_string()).title(t!("Couldn't read the text")),
            });
            // A picture that closed meanwhile has nothing to show, and a window that closed no one to tell.
            this.update(cx, |this, cx| {
                this.reading = false;
                cx.notify();
            })
            .ok();
            cx.update(|window, cx| window.push_notification(notice, cx)).ok();
        })
        .detach();
    }

    /// Rotate: a quarter clockwise, in place; the folder is read again.
    fn rotate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rotating {
            return;
        }
        self.rotating = true;
        cx.notify();
        let running = (self.sources.rotate)(&self.entry.path);
        let name = self.entry.name.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = running.await;
            this.update_in(cx, |this, window, cx| {
                this.rotating = false;
                match done {
                    Ok(()) => {
                        this.load(window, cx);
                        if let Some(explorer) = explorer::try_explorer(cx) {
                            explorer.update(cx, |explorer, cx| explorer.reload(None, cx).detach());
                        }
                    }
                    Err(error) => window.push_notification(
                        Notification::error(error.to_string()).title(t!("Couldn't rotate “{name}”", name = name)),
                        cx,
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Wallpaper: sets it as the desktop background.
    fn set_wallpaper(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let running = (self.sources.wallpaper)(&self.entry.path);
        let name = self.entry.name.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = running.await;
            this.update_in(cx, |_, window, cx| match done {
                Ok(()) => window.push_notification(
                    Notification::success(t!("“{name}” is now your desktop background", name = name)),
                    cx,
                ),
                Err(error) => window.push_notification(
                    Notification::error(error.to_string()).title(t!("Couldn't set the desktop background")),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }
}

impl Drop for PictureView {
    fn drop(&mut self) {
        self.retire();
    }
}

/// The size a picture of `natural` pixels is drawn at in `area`: its own size, or smaller to fit, never
/// enlarged.
#[must_use]
pub fn fit(natural: (f32, f32), area: (f32, f32)) -> (f32, f32) {
    let (w, h) = natural;
    if w <= 0. || h <= 0. || area.0 <= 0. || area.1 <= 0. {
        return (0., 0.);
    }
    let scale = (area.0 / w).min(area.1 / h).min(1.);
    (w * scale, h * scale)
}

/// How a turn of the wheel zooms by `step`: in for up, out for down, and not at all for a scroll with no vertical
/// part (a tilt wheel, or a touchpad moved sideways).
pub(crate) fn wheel_zoom(event: &ScrollEvent, step: f32) -> Option<f32> {
    match event.delta.pixel_delta(px(16.)).y.partial_cmp(&px(0.))? {
        std::cmp::Ordering::Greater => Some(step),
        std::cmp::Ordering::Less => Some(1. / step),
        std::cmp::Ordering::Equal => None,
    }
}

/// A canvas over the space a picture has that keeps `area` at that space's size, and asks the view `id` for a frame
/// when the size changes.
pub fn measuring(area: Rc<Cell<Size<Pixels>>>, id: EntityId) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            if area.get() != bounds.size {
                area.set(bounds.size);
                // Not `cx.notify` here: GPUI drops a redraw asked for during a draw. After this frame, it counts.
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::ImageFormat;

    #[test]
    fn formats_are_told_by_their_first_bytes_and_svg_by_its_text() {
        assert_eq!(sniff(&[0x89, b'P', b'N', b'G', 0, 0], "png"), Some(ImageFormat::Png));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0], "bin"), Some(ImageFormat::Jpeg));
        assert_eq!(sniff(b"GIF89a....", "gif"), Some(ImageFormat::Gif));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 ", "webp"), Some(ImageFormat::Webp));
        assert_eq!(sniff(b"BM\0\0", "bmp"), Some(ImageFormat::Bmp));
        assert_eq!(sniff(&[b'I', b'I', 42, 0, 8], "tif"), Some(ImageFormat::Tiff));
        assert_eq!(sniff(&[0, 0, 1, 0, 1, 0], "ico"), Some(ImageFormat::Ico));
        assert_eq!(sniff(b"P6\n1 1\n255\n", "ppm"), Some(ImageFormat::Pnm));
        assert_eq!(
            sniff(b"<?xml version=\"1.0\"?><svg xmlns=\"x\"/>", "txt"),
            Some(ImageFormat::Svg)
        );
        assert_eq!(sniff(b"anything", "svg"), Some(ImageFormat::Svg));
        // HEIC, AVIF and the rest are not GPUI's: Windows' thumbnail stands in.
        assert_eq!(sniff(b"\0\0\0\x18ftypheic", "heic"), None);
    }

    #[test]
    fn a_picture_is_fitted_into_its_space_and_never_enlarged() {
        assert_eq!(fit((800., 600.), (400., 400.)), (400., 300.));
        assert_eq!(fit((800., 600.), (1600., 1600.)), (800., 600.));
        assert_eq!(fit((100., 400.), (300., 200.)), (50., 200.));
        assert_eq!(fit((0., 0.), (300., 200.)), (0., 0.));
        assert_eq!(fit((10., 10.), (0., 0.)), (0., 0.));
    }

    #[test]
    fn the_backdrop_cycles_through_checks_dark_and_light() {
        let mut b = Backdrop::Checks;
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push(b);
            b = b.next();
        }
        assert_eq!(
            seen,
            [Backdrop::Checks, Backdrop::Dark, Backdrop::Light, Backdrop::Checks]
        );
    }
}
