//! The pictures view.

use super::backend::{Side, entry_of};
use super::text::TextPane;
use crate::components::preview::picture;
use crate::components::segments::{Segment, segmented_small};
use crate::core_bridge::{self, pixels_of};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_core::{shell, thumbs};
use glint_model::file_types::is_codec_picture;
use glint_model::format::{format_count, format_decimal, format_dimensions};
use glint_model::num::usize_from_u64;
use glint_model::paths::base_name;
use gpui_kit::{Image, ImageFormat, MouseButton, MouseDownEvent, ObjectFit, RenderImage, img, point};
use image::{Frame, RgbaImage};
use std::borrow::Cow;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

/// How two pictures are shown (`PictureMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PictureMode {
    Side,
    Swipe,
    Onion,
    Diff,
}

/// A picture being read and decoded, or here.
enum Loaded {
    Loading,
    Failed(SharedString),
    Ready(Picture),
}

/// The pixel difference of two pictures: a picture of it, and how many pixels differ.
struct PixelDiff {
    image: Picture,
    changed: u64,
    total: u64,
    /// Whether every pixel of the two is the same, whatever the tolerance.
    identical: bool,
}

/// The biggest side the pixel difference is worked out at (`2048`).
const DIFF_SIDE: f64 = 2048.;

/// A 32-bit top-down BMP of BGRA `pixels`, which GPUI's own BMP decoder turns into a picture (glint-views builds
/// `image` without its codecs; the thumbnails come the same way).
// glint_core::thumbs::encode_bmp does the same for its own pixel type.
pub(super) fn bmp_of(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    const HEADERS: u32 = 14 + 108;
    let image = u32::try_from(bgra.len()).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(HEADERS as usize + bgra.len());
    out.extend(b"BM");
    out.extend((HEADERS + image).to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(HEADERS.to_le_bytes());
    out.extend(108u32.to_le_bytes());
    out.extend(i32::try_from(width).unwrap_or(i32::MAX).to_le_bytes());
    // Negative: the rows run top to bottom.
    out.extend((-i32::try_from(height).unwrap_or(i32::MAX)).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    // BI_BITFIELDS, so the masks below (alpha included) are what counts.
    out.extend(3u32.to_le_bytes());
    out.extend(image.to_le_bytes());
    out.extend(2835i32.to_le_bytes());
    out.extend(2835i32.to_le_bytes());
    out.extend([0u8; 8]);
    for mask in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
        out.extend(mask.to_le_bytes());
    }
    out.extend(0x7352_4742u32.to_le_bytes());
    out.extend([0u8; 48]);
    out.extend(bgra);
    out
}

/// Whether every pixel of the two pictures is the same, in every frame of an animation.
pub(super) fn same_pixels(a: &RenderImage, b: &RenderImage) -> bool {
    pixels_of(a) == pixels_of(b)
        && a.frame_count() == b.frame_count()
        && (0..a.frame_count()).all(|frame| a.as_bytes(frame) == b.as_bytes(frame))
}

/// Compares two pictures' pixels: pixels that differ by more than `tolerance` percent in any channel are red, the rest
/// a faint gray of the first picture. Works at most [`DIFF_SIDE`] pixels on a side. Returns the BMP of it with its
/// size, and how many pixels differ of how many.
pub(super) fn pixel_diff(a: &RenderImage, b: &RenderImage, tolerance: u32) -> Option<(Vec<u8>, u32, u32, u64, u64)> {
    let ((aw, ah), (bw, bh)) = (pixels_of(a), pixels_of(b));
    if aw == 0 || ah == 0 || bw == 0 || bh == 0 {
        return None;
    }
    let (w, h) = (aw.max(bw), ah.max(bh));
    let scale = (DIFF_SIDE / f64::from(w.max(h))).min(1.);
    let cw = glint_model::num::saturating_u32((f64::from(w) * scale).round()).max(1);
    let ch = glint_model::num::saturating_u32((f64::from(h) * scale).round()).max(1);
    let (da, db) = (a.as_bytes(0)?, b.as_bytes(0)?);
    let threshold = i16::try_from(glint_model::num::saturating_i32(
        (f64::from(tolerance) / 100. * 255.).round(),
    ))
    .unwrap_or(i16::MAX);
    // The pixel of `bytes` (a picture `iw` wide and `ih` tall, drawn at the corner) at canvas position x, y.
    let sample = |bytes: &[u8], iw: u32, ih: u32, x: u32, y: u32| -> [u8; 4] {
        let sx = u32::try_from(u64::from(x) * u64::from(w) / u64::from(cw)).unwrap_or(u32::MAX);
        let sy = u32::try_from(u64::from(y) * u64::from(h) / u64::from(ch)).unwrap_or(u32::MAX);
        if sx >= iw || sy >= ih {
            return [0; 4];
        }
        let at = (sy as usize * iw as usize + sx as usize) * 4;
        bytes
            .get(at..at + 4)
            .and_then(|p| <[u8; 4]>::try_from(p).ok())
            .unwrap_or([0; 4])
    };
    let mut out = Vec::with_capacity(cw as usize * ch as usize * 4);
    let mut changed = 0u64;
    for y in 0..ch {
        for x in 0..cw {
            let (pa, pb) = (sample(da, aw, ah, x, y), sample(db, bw, bh, x, y));
            let differs = pa
                .iter()
                .zip(&pb)
                .any(|(p, q)| (i16::from(*p) - i16::from(*q)).abs() > threshold);
            if differs {
                changed += 1;
                // BGRA of rgb(255, 45, 85) at 240.
                out.extend([85, 45, 255, 240]);
            } else {
                // Pixels are BGRA: the luminance of the first picture, faint.
                let lum = glint_model::num::saturating_u8(
                    (0.299 * f64::from(pa[2]) + 0.587 * f64::from(pa[1]) + 0.114 * f64::from(pa[0])).round(),
                );
                out.extend([
                    lum,
                    lum,
                    lum,
                    glint_model::num::saturating_u8((f64::from(pa[3]) * 0.28).round()),
                ]);
            }
        }
    }
    Some((bmp_of(cw, ch, &out), cw, ch, changed, u64::from(cw) * u64::from(ch)))
}

/// Two pictures side by side, swiped, blended or compared pixel by pixel.
pub(super) struct PicturesPane {
    sides: [Side; 2],
    pictures: [Loaded; 2],
    mode: PictureMode,
    /// The swipe's place or the second picture's opacity, in percent (`amount`).
    amount: f32,
    /// The swipe's line is being dragged.
    swiping: bool,
    /// How much a pixel may differ and still be the same, in percent (`tolerance`).
    tolerance: u32,
    /// How big they are drawn: 1 fits them in their frames.
    pub(super) zoom: f32,
    pub(super) pan: Point<Pixels>,
    /// Where the pointer went down and where the pan was then.
    drag: Option<(Point<Pixels>, Point<Pixels>)>,
    diff: Option<PixelDiff>,
    diff_generation: u64,
    /// The space the pictures may take, measured while drawing (a frame later it is used).
    area: Rc<Cell<Bounds<Pixels>>>,
    /// The screen's pixels to one of the window's, as it was drawn last.
    density: f32,
    focus: FocusHandle,
}

impl PicturesPane {
    /// The two pictures; both are read and decoded in the background at once.
    pub(super) fn new(left: &Side, right: &Side, focus: FocusHandle, cx: &mut Context<Self>) -> Self {
        let pane = Self {
            sides: [left.clone(), right.clone()],
            pictures: [Loaded::Loading, Loaded::Loading],
            mode: PictureMode::Side,
            amount: 50.,
            swiping: false,
            tolerance: 5,
            zoom: 1.,
            pan: Point::default(),
            drag: None,
            diff: None,
            diff_generation: 0,
            area: Rc::default(),
            density: 1.,
            focus,
        };
        for n in 0..2 {
            let path = pane.sides[n].path.clone();
            let renderer = cx.svg_renderer();
            cx.spawn(async move |this, cx| {
                let decoded = cx
                    .background_executor()
                    .spawn(async move { decode(&path, renderer) })
                    .await;
                this.update(cx, |this, cx| {
                    this.pictures[n] = match decoded {
                        Ok(image) => Loaded::Ready(Picture::new(image)),
                        Err(reason) => Loaded::Failed(reason.to_string().into()),
                    };
                    this.refresh_diff(cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        pane
    }

    /// The mode shown.
    #[cfg(test)]
    pub(super) fn mode(&self) -> PictureMode {
        self.mode
    }

    /// The two pictures' sizes once decoded.
    pub(super) fn dimensions(&self) -> [Option<(u32, u32)>; 2] {
        [0, 1].map(|n| match &self.pictures[n] {
            Loaded::Ready(image) => image.get().map(|image| pixels_of(image)),
            _ => None,
        })
    }

    /// How many pixels differ of how many, once worked out.
    #[cfg(test)]
    pub(super) fn difference(&self) -> Option<(u64, u64)> {
        self.diff.as_ref().map(|d| (d.changed, d.total))
    }

    /// The difference picture, once worked out.
    #[cfg(test)]
    pub(super) fn diff_image(&self) -> Option<Arc<RenderImage>> {
        self.diff.as_ref().and_then(|d| d.image.get().cloned())
    }

    /// Lets the pictures go of the GPU's atlas; call before the pane is dropped.
    pub(super) fn release(&mut self, window: &mut Window) {
        for picture in &mut self.pictures {
            let _ = std::mem::replace(picture, Loaded::Loading);
        }
        self.diff = None;
        release_images(window, []);
    }

    /// Works the pixel difference out again in the background (when it is the mode shown).
    fn refresh_diff(&mut self, cx: &mut Context<Self>) {
        if self.mode != PictureMode::Diff {
            return;
        }
        let (Loaded::Ready(a), Loaded::Ready(b)) = (&self.pictures[0], &self.pictures[1]) else {
            return;
        };
        let (Some(a), Some(b)) = (a.get().cloned(), b.get().cloned()) else {
            return;
        };
        self.diff_generation += 1;
        let generation = self.diff_generation;
        let (a, b, tolerance) = (a, b, self.tolerance);
        let paths = [0, 1].map(|n| self.sides[n].path.clone());
        let renderer = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let worked = cx
                .background_executor()
                .spawn(async move {
                    let (bmp, _, _, changed, total) = pixel_diff(&a, &b, tolerance)?;
                    let identical = changed == 0 && same_pixels(&a, &b) && !paths.iter().any(|path| is_sequence(path));
                    let image = Image::from_bytes(ImageFormat::Bmp, bmp).to_image_data(renderer).ok()?;
                    Some(PixelDiff {
                        image: Picture::new(image),
                        changed,
                        total,
                        identical,
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if this.diff_generation == generation {
                    // The picture replaced may have been drawn: it is freed at the next frame.
                    this.diff = worked;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn set_mode(&mut self, mode: PictureMode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.refresh_diff(cx);
        cx.notify();
    }

    /// How many of the screen's pixels one of the first picture's own takes while the pictures fit; none until a picture
    /// is here and its place was measured. The pixel difference is as big as the bigger of the two each way.
    pub(super) fn fitted(&self) -> Option<f32> {
        let [first, second] = self.dimensions();
        let (width, height) = match (self.mode, first, second) {
            (PictureMode::Diff, Some(a), Some(b)) => (a.0.max(b.0), a.1.max(b.1)),
            _ => first.or(second)?,
        };
        let area = self.area.get().size;
        let across = if self.mode == PictureMode::Side { 0.5 } else { 1. };
        let of = |side: Pixels, pixels: u32| f32::from(side) * self.density / glint_model::num::nearest_f32(pixels);
        let factor = of(area.width * across, width).min(of(area.height, height));
        (factor.is_finite() && factor > 0.).then_some(factor)
    }

    /// The zoom at which one pixel of the picture is one of the screen's.
    fn actual(&self) -> Option<f32> {
        self.fitted().map(f32::recip)
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        // Actual size is always within reach, of a big photo and of an icon.
        let actual = self.actual().unwrap_or(1.);
        self.zoom = ((zoom * 100.).round() / 100.).clamp(actual.min(0.25), actual.max(8.));
        cx.notify();
    }

    /// The pictures are as they were opened: fitted and not moved.
    fn is_reset(&self) -> bool {
        self.zoom.to_bits() == 1_f32.to_bits() && self.pan == Point::default()
    }

    /// The press on the percentage: from the fitted pictures to actual size, and from anything else back.
    fn fit_or_actual(&mut self, cx: &mut Context<Self>) {
        match self.actual().filter(|_| self.is_reset()) {
            Some(actual) => {
                self.zoom = actual;
                cx.notify();
            }
            None => self.reset_view(cx),
        }
    }

    fn reset_view(&mut self, cx: &mut Context<Self>) {
        self.zoom = 1.;
        self.pan = Point::default();
        cx.notify();
    }

    /// Whether a press at `x` takes the swipe's line: anywhere while the pictures fit, and near the line once they are
    /// zoomed in, as a drag moves them then.
    fn takes_line(&self, x: Pixels) -> bool {
        let area = self.area.get();
        let line = area.origin.x + area.size.width * (self.amount / 100.);
        self.mode == PictureMode::Swipe && (self.zoom <= 1. || (x - line).abs() <= px(8.))
    }

    /// Puts the swipe's line where the pointer is.
    fn swipe_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let area = self.area.get();
        if area.size.width > px(0.) {
            self.amount = ((x - area.origin.x) / area.size.width * 100.).clamp(0., 100.);
            cx.notify();
        }
    }

    /// One picture, fitted and zoomed about the middle of `frame` and panned.
    fn picture(&self, image: &Arc<RenderImage>) -> impl IntoElement {
        div()
            .absolute()
            .size_full()
            .left(self.pan.x)
            .top(self.pan.y)
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("compare-picture-drawn")
                    .test_support()
                    // Zoomed in, it is larger than the frame.
                    .flex_none()
                    .w(relative(self.zoom))
                    .h(relative(self.zoom))
                    .child(img(image.clone()).object_fit(ObjectFit::Contain).size_full()),
            )
    }

    /// A frame the pictures are drawn in, on a muted ground.
    fn frame(t: &theme::Tokens) -> Div {
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .bg(t.muted.opacity(0.5))
    }

    /// A picture that isn't there (yet): a spinner, or why not.
    fn missing(&self, n: usize, t: &theme::Tokens) -> AnyElement {
        match &self.pictures[n] {
            Loaded::Failed(reason) => TextPane::centered("compare-picture-failed", Role::Alert, reason, t)
                .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
                .child(reason.clone())
                .into_any_element(),
            _ => TextPane::centered("compare-picture-loading", Role::Status, &t!("Loading…"), t)
                .child(Spinner::new().color(t.primary))
                .into_any_element(),
        }
    }

    /// A step button for a percentage: the kit has no slider, so the swipe or blend place and the tolerance move by
    /// 10% a press. The swipe's line can be dragged as well.
    fn stepper(
        id: &'static str,
        label: &SharedString,
        value: u32,
        max: u32,
        cx: &mut Context<Self>,
        set: fn(&mut Self, u32, &mut Context<Self>),
    ) -> impl IntoElement {
        let percent = t!("{n}%", n = value);
        row()
            .id(id)
            .role(Role::Group)
            .aria_label(label_and_value(label, &percent))
            .test_support()
            .gap(space(1.))
            .child(
                Button::new((id, 0usize))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Minus)
                    .disabled(value == 0)
                    .tooltip(label.clone())
                    .accessibility_label(t!("Less: {what}", what = label.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| set(this, value.saturating_sub(10), cx))),
            )
            .child(div().w(space(9.)).text_center().child(percent))
            .child(
                Button::new((id, 1usize))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Plus)
                    .disabled(value >= max)
                    .tooltip(label.clone())
                    .accessibility_label(t!("More: {what}", what = label))
                    .on_click(cx.listener(move |this, _, _, cx| set(this, (value + 10).min(max), cx))),
            )
    }
}

/// Reads and decodes a picture (on a background thread), with GPUI's own decoders or, where they can't, with Windows'.
///
/// # Errors
/// When the file can't be read, is too big to be read for its picture, or isn't a picture that either can decode.
pub(super) fn decode(path: &str, renderer: SvgRenderer) -> Result<Arc<RenderImage>, PictureError> {
    let entry = entry_of(path);
    if is_codec_picture(&entry) && picture::is_for_codecs(Path::new(path), entry.ext()) {
        return by_codecs(Path::new(path));
    }
    let bytes = read_bounded(path)?;
    if let Some(pointer) = thumbs::pointer(&bytes) {
        return core_bridge::picture(&pointer).ok_or(PictureError::Unsupported);
    }
    let Some(format) = picture::sniff(&bytes, entry.ext()) else {
        // A photo for the codecs can have another picture's name.
        return by_codecs(Path::new(path));
    };
    // GPUI takes a drawing as its text. A packed one is unpacked here, up to what the preview reads of one.
    let unpacked = match format {
        ImageFormat::Svg => picture::svg_text(&bytes, picture::MAX_BYTES).ok_or(PictureError::Unsupported)?,
        _ => Cow::Borrowed(&*bytes),
    };
    let bytes = match unpacked {
        Cow::Owned(text) => text,
        Cow::Borrowed(_) => bytes,
    };
    Image::from_bytes(format, bytes)
        .to_image_data(renderer)
        .map_err(|_| PictureError::Unsupported)
}

/// The picture at `path` by Windows' codecs: HEIC, a camera's RAW, and AVIF, which is read without them as well.
///
/// # Errors
/// When they can't read it, or it has more pixels than are read of one.
fn by_codecs(path: &Path) -> Result<Arc<RenderImage>, PictureError> {
    let shell::Decoded { own, pixels } = shell::decoded(path).map_err(|_| PictureError::Unsupported)?;
    if own != (pixels.width, pixels.height) {
        return Err(PictureError::TooBig);
    }
    let pixels = RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra).ok_or(PictureError::Unsupported)?;
    Ok(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

/// Whether the file at `path` is an AVIF or HEIC that moves, of which Windows' codecs read the first picture. It says so at
/// its start.
pub(super) fn is_sequence(path: &str) -> bool {
    use std::io::Read as _;
    let mut start = [0; 12];
    let is_read = std::fs::File::open(path).is_ok_and(|mut file| file.read_exact(&mut start).is_ok());
    is_read
        && start[4..8] == *b"ftyp"
        && [b"avis", b"msf1", b"hevc", b"hevx"]
            .iter()
            .any(|kind| start[8..] == **kind)
}

/// The bytes of the file at `path`, up to [`picture::MAX_BYTES`], which is as much of a picture as the preview reads.
///
/// # Errors
/// When it can't be read, or is bigger than that.
fn read_bounded(path: &str) -> Result<Vec<u8>, PictureError> {
    use std::io::Read as _;
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    // One byte past the cap tells a file that grew since it was listed.
    file.take(picture::MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() > usize_from_u64(picture::MAX_BYTES) {
        return Err(PictureError::TooBig);
    }
    Ok(bytes)
}

/// Why a picture wasn't shown.
#[derive(Debug, thiserror::Error)]
pub(super) enum PictureError {
    #[error(transparent)]
    Read(#[from] std::io::Error),
    /// Bigger than what is read of a picture ([`picture::MAX_BYTES`]).
    #[error("{}", t!("Too big to preview here: open it to read it."))]
    TooBig,
    /// Not a picture that GPUI or Windows can decode.
    #[error("{}", t!("This image can't be shown here"))]
    Unsupported,
}

impl PicturesPane {
    /// The row that picks how the pictures are shown.
    fn mode_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        segmented_small(
            "compare-picture-mode",
            t!("Show them"),
            &self.mode,
            vec![
                Segment::new(PictureMode::Side, t!("Side by side")),
                Segment::new(PictureMode::Swipe, t!("Swipe")),
                Segment::new(PictureMode::Onion, t!("Onion skin")),
                Segment::new(PictureMode::Diff, t!("Pixel diff")),
            ],
            move |mode, _, cx| {
                this.update(cx, |this, cx| this.set_mode(mode, cx)).ok();
            },
            cx,
        )
    }

    /// The stepper that sets the swipe line or the onion skin, in those two modes.
    fn mode_stepper(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let amount = glint_model::num::saturating_u32(f64::from(self.amount).round());
        match self.mode {
            PictureMode::Swipe => Some(
                Self::stepper(
                    "compare-swipe",
                    &t!("Where the swipe is"),
                    amount,
                    100,
                    cx,
                    |this, v, cx| {
                        this.amount = glint_model::num::nearest_f32(v);
                        cx.notify();
                    },
                )
                .into_any_element(),
            ),
            PictureMode::Onion => Some(
                Self::stepper(
                    "compare-onion",
                    &t!("How much of the second shows"),
                    amount,
                    100,
                    cx,
                    |this, v, cx| {
                        this.amount = glint_model::num::nearest_f32(v);
                        cx.notify();
                    },
                )
                .into_any_element(),
            ),
            _ => None,
        }
    }

    /// The tolerance stepper and the share of differing pixels, in the pixel diff mode.
    fn diff_controls(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.mode == PictureMode::Diff).then(|| {
            let stats = self.diff.as_ref().map(|d| {
                let text = if d.identical {
                    t!("Identical pixels")
                } else if d.changed == 0 {
                    // For translators: said of two pictures compared pixel by pixel. "The tolerance" is how much a
                    // pixel may differ and still count as the same, which is set right beside this.
                    t!("No difference found above the tolerance")
                } else {
                    t!(
                        "{percent}% ({count} px) differ",
                        percent = format_decimal(
                            glint_model::num::nearest_f64(d.changed) / glint_model::num::nearest_f64(d.total.max(1))
                                * 100.,
                            2
                        ),
                        count = format_count(usize::try_from(d.changed).unwrap_or(usize::MAX))
                    )
                };
                let tone = if d.identical {
                    t.success
                } else if d.changed == 0 {
                    t.muted_foreground
                } else {
                    t.destructive
                };
                div()
                    .id("compare-picture-stats")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .test_support()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tone)
                    .child(text)
            });
            row_start()
                .gap(space(2.))
                .child(Self::stepper(
                    "compare-tolerance",
                    &t!("Pixel difference tolerance"),
                    self.tolerance,
                    50,
                    cx,
                    |this, v, cx| {
                        this.tolerance = v;
                        this.refresh_diff(cx);
                        cx.notify();
                    },
                ))
                .children(stats)
                .into_any_element()
        })
    }

    /// The toolbar: the mode, its controls, the zoom and the pictures' sizes.
    fn toolbar(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let dims = {
            let [a, b] = self.dimensions();
            let show = |d: Option<(u32, u32)>| d.map_or_else(|| "…".to_string(), |(w, h)| format_dimensions(w, h));
            i18n::join(&[show(a), show(b)], i18n::Separator::Dot)
        };
        // Of the picture's own pixels, as the preview counts it.
        let percent = self.fitted().map_or_else(
            || "…".into(),
            |fitted| t!("{n}%", n = (self.zoom * fitted * 100.).round()),
        );
        let press = if self.is_reset() {
            t!("Actual size")
        } else {
            t!("Reset zoom and pan")
        };
        row_start()
            .id("compare-pictures-toolbar")
            .role(Role::Toolbar)
            .aria_label(t!("Comparison"))
            .test_support()
            .w_full()
            .h(space(9.))
            .flex_none()
            .gap(space(3.))
            .px(space(3.5))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(self.mode_buttons(cx))
            .children(self.mode_stepper(cx))
            .children(self.diff_controls(t, cx))
            .child(div().flex_1())
            .child(
                Button::new("compare-zoom-out")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ZoomOut)
                    .tooltip(t!("Zoom out"))
                    .accessibility_label(t!("Zoom out"))
                    .on_click(cx.listener(|this, _, _, cx| this.set_zoom(this.zoom - 0.25, cx))),
            )
            .child(
                Button::new("compare-zoom-reset")
                    .ghost()
                    .xsmall()
                    .label(percent)
                    .tooltip(press.clone())
                    .accessibility_label(press)
                    .on_click(cx.listener(|this, _, _, cx| this.fit_or_actual(cx))),
            )
            .child(
                Button::new("compare-zoom-in")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ZoomIn)
                    .tooltip(t!("Zoom in"))
                    .accessibility_label(t!("Zoom in"))
                    .on_click(cx.listener(|this, _, _, cx| this.set_zoom(this.zoom + 0.25, cx))),
            )
            .child(
                div()
                    .id("compare-picture-sizes")
                    .role(Role::Status)
                    .aria_label(dims.clone())
                    .test_support()
                    .child(dims),
            )
    }

    /// The pictures in the current mode.
    fn stage(&self, t: &theme::Tokens) -> AnyElement {
        let ready = |n: usize| match &self.pictures[n] {
            Loaded::Ready(image) => image.get().cloned(),
            _ => None,
        };
        match (self.mode, ready(0), ready(1)) {
            (PictureMode::Side, a, b) => row()
                .size_full()
                .children([(0, a), (1, b)].map(|(n, image)| {
                    // Without a picture too: what the two sides say has one id, and a screen reader would miss one.
                    let frame = Self::frame(t).id(("compare-picture", n));
                    match image {
                        Some(image) => frame
                            .role(Role::Image)
                            .aria_label(base_name(&self.sides[n].path).to_string())
                            .test_support()
                            .child(self.picture(&image))
                            .into_any_element(),
                        None => frame.child(self.missing(n, t)).into_any_element(),
                    }
                }))
                // Over the two, as a border would make the second one's frame smaller, and its picture with it.
                .child(div().absolute().inset_0().left(relative(0.5)).w(px(1.)).bg(t.border))
                .into_any_element(),
            (PictureMode::Diff, _, _) => {
                let frame = Self::frame(t);
                match &self.diff {
                    Some(diff) => {
                        let mut shown = frame
                            .id("compare-picture-diff")
                            .role(Role::Image)
                            .aria_label(t!("Pixel diff"))
                            .test_support();
                        if let Some(image) = diff.image.get() {
                            shown = shown.child(self.picture(image));
                        }
                        shown.into_any_element()
                    }
                    None => frame
                        .child(
                            TextPane::centered("compare-picture-working", Role::Status, &t!("Loading…"), t)
                                .child(Spinner::new().color(t.primary)),
                        )
                        .into_any_element(),
                }
            }
            (mode, Some(a), Some(b)) => {
                let area = self.area.get().size;
                let fraction = self.amount / 100.;
                let second: AnyElement = if mode == PictureMode::Swipe {
                    // Only the part of the second picture right of the line shows; it stays where it would be whole.
                    let (full_w, full_h) = (area.width, area.height);
                    let from = full_w * fraction;
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(full_w - from)
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .right_0()
                                .w(full_w)
                                .h(full_h)
                                .child(self.picture(&b)),
                        )
                        .child(div().absolute().top_0().bottom_0().left_0().w(px(2.)).bg(t.primary))
                        .into_any_element()
                } else {
                    div()
                        .absolute()
                        .size_full()
                        .opacity(fraction)
                        .child(self.picture(&b))
                        .into_any_element()
                };
                Self::frame(t)
                    .id("compare-picture-blend")
                    .role(Role::Image)
                    .aria_label(if mode == PictureMode::Swipe {
                        t!("Swipe")
                    } else {
                        t!("Onion skin")
                    })
                    .test_support()
                    .child(self.picture(&a))
                    .child(second)
                    .into_any_element()
            }
            (_, a, _) => {
                let n = usize::from(a.is_some());
                Self::frame(t).child(self.missing(n, t)).into_any_element()
            }
        }
    }
}

impl Render for PicturesPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_returned(window);
        self.density = window.scale_factor();
        let t = theme::tokens(cx).clone();
        let toolbar = self.toolbar(&t, cx);
        // Measures the space, so the swipe knows how wide the whole picture is.
        let measure = picture::measuring(self.area.clone(), cx.entity_id());
        let stage = self.stage(&t);

        col().id("compare-pictures").size_full().min_h_0().child(toolbar).child(
            div().relative().flex_1().min_h_0().w_full().child(measure).child(
                div()
                    .size_full()
                    .when(
                        self.mode == PictureMode::Swipe && self.zoom <= 1.,
                        Styled::cursor_col_resize,
                    )
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                        // Ctrl and the wheel zoom; so does the wheel once zoomed in.
                        if (event.modifiers.control || this.zoom > 1.)
                            && let Some(factor) = picture::wheel_zoom(event, 1.15)
                        {
                            this.set_zoom(this.zoom * factor, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus, cx);
                            this.swiping = this.takes_line(event.position.x);
                            if this.swiping {
                                this.swipe_to(event.position.x, cx);
                            } else {
                                this.drag = Some((event.position, this.pan));
                            }
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        if this.swiping && event.dragging() {
                            this.swipe_to(event.position.x, cx);
                        } else if let (Some((start, pan)), true) = (this.drag, event.dragging()) {
                            this.pan = point(
                                pan.x + (event.position.x - start.x),
                                pan.y + (event.position.y - start.y),
                            );
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| {
                            this.drag = None;
                            this.swiping = false;
                        }),
                    )
                    .child(stage),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A file of `len` bytes at a path of its own, removed when the guard drops.
    struct Temp(PathBuf);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn file_of(name: &str, len: u64) -> Temp {
        let path = std::env::temp_dir().join(format!("glint-compare-{}-{name}.bmp", std::process::id()));
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(len))
            .expect("a file of that length");
        Temp(path)
    }

    fn decode_of(file: &Temp) -> PictureError {
        let path = file.0.to_str().expect("a path in Unicode");
        let Err(error) = decode(path, SvgRenderer::new(Arc::new(()))) else {
            panic!("not a picture");
        };
        error
    }

    /// A picture's file is read up to the size the preview reads one, and no further. A bigger one gets the
    /// preview's too-big answer, not a whole read that ends unsupported.
    #[test]
    fn a_picture_bigger_than_the_preview_reads_is_too_big() {
        let at_the_cap = file_of("at-cap", picture::MAX_BYTES);
        assert!(
            matches!(decode_of(&at_the_cap), PictureError::Unsupported),
            "a file of the cap is read, and isn't a picture"
        );
        let past_the_cap = file_of("past-cap", picture::MAX_BYTES + 1);
        assert!(matches!(decode_of(&past_the_cap), PictureError::TooBig));
    }
}
