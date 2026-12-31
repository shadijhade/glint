//! Reading a picture: its format from its first bytes, then its pixels or its shapes, an EPS drawing as stet draws it, a
//! metafile as Windows does, an AVIF as the core reads it, and by Windows' codecs what can't be read here: its thumbnail
//! first, and all of it when more is wanted.
//!
//! A picture is read [`Whole`] and then made as large as it is drawn, which is all the GPU has to hold of it.

use super::movie::{Plan, Source};
use super::reduce::Reduced;
use crate::components::preview::sources::{Codecs, Drawable, NotDrawn, Sources};
use crate::core_bridge;
use crate::kit::Picture;
use async_channel::{Receiver, Sender};
use glint_core::archive::gunzip;
use glint_core::{metafile, psd, shell, thumbs};
use glint_model::entries::FileEntry;
use glint_model::file_types::{is_codec_picture, is_metafile, is_photoshop, is_postscript};
use glint_model::num::{nearest_f32, saturating_i32, saturating_u32, usize_from_u64};
use gpui_kit::{
    BackgroundExecutor, DevicePixels, ImageFormat, ParsedSvg, Pixels, RenderImage, Size, SvgRenderer, SvgSize, px, size,
};
use image::metadata::Orientation;
use image::{DynamicImage, Frame, ImageDecoder as _, ImageReader, RgbaImage};
use std::borrow::Cow;
use std::fs::File;
use std::io::{self, Cursor, Read as _};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The biggest file read here. Windows' codecs read a bigger one.
pub(crate) const MAX_BYTES: u64 = 64 << 20;
/// The most memory a picture takes as it is decoded: a file of a few bytes can say it is one of 16 GB.
const MAX_DECODED: u64 = 512 << 20;
/// The most memory a picture on screen is held in. A larger one, or one with a longer side than can be drawn, is held
/// smaller.
const MAX_HELD: u64 = 256 << 20;
/// The longest side GPUI draws shapes at.
const MAX_SHAPES_SIDE: f32 = 8192.;
/// The longest side an EPS drawing or a metafile is drawn at, which takes longer the larger it is.
const MAX_DRAWING_SIDE: f64 = 4096.;
/// How many logical pixels there are to a point: 96 of those are an inch, and 72 of these.
const TO_A_POINT: f64 = 96. / 72.;
/// How many pictures are decoded at once ([`Permits`]).
const AT_ONCE: usize = 2;
/// How long a picture is on screen before Windows' codecs read all of it, so that they don't for one passed by with an
/// arrow key held down.
const PASSED_BY: Duration = Duration::from_millis(150);

/// Leave to decode pictures, two at a time: each takes hundreds of megabytes for a moment, and an arrow key held down
/// in a folder of photos asks for dozens. A decoder can't be stopped, so there are two for the picture wanted now not
/// to wait for the one just passed by.
#[derive(Clone)]
pub(crate) struct Permits {
    any: Lane,
    /// Windows' codecs take seconds for a RAW file, so they have one at most of the two.
    codec: Lane,
    /// To ask those codecs for a picture's size, which takes little memory but can't be stopped either. It has permits of
    /// its own, as the thumbnail isn't shown before the size is known.
    size: Lane,
}

impl Default for Permits {
    fn default() -> Self {
        Self {
            any: Lane::of(AT_ONCE),
            codec: Lane::of(1),
            size: Lane::of(AT_ONCE),
        }
    }
}

impl Permits {
    /// Waits for a permit. It is returned when it is dropped.
    pub(crate) async fn take(&self) -> Permit {
        self.any.take().await
    }
}

/// So many permits.
#[derive(Clone)]
struct Lane {
    /// Has room for as many messages as there are permits. Each permit taken is one, and a full channel makes the
    /// next sender wait.
    taken: Sender<()>,
    returned: Receiver<()>,
}

impl Lane {
    fn of(permits: usize) -> Self {
        let (taken, returned) = async_channel::bounded(permits);
        Self { taken, returned }
    }

    async fn take(&self) -> Permit {
        // Sending fails only once the channel is closed, and `self` holds both its ends.
        self.taken.send(()).await.ok();
        Permit(self.returned.clone())
    }
}

/// Leave to decode one picture ([`Permits`]).
pub(crate) struct Permit(Receiver<()>);

impl Drop for Permit {
    fn drop(&mut self) {
        // There is a message to take back: this permit's.
        self.0.try_recv().ok();
    }
}

/// How large a picture is by itself, which is what 100% shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OwnSize {
    pub(crate) size: Size<f32>,
    /// It is drawn from shapes: its size is in logical pixels, and it is sharp at any other. The size of a picture of
    /// pixels is in those, each of them one of the screen's.
    pub(crate) shapes: bool,
}

impl OwnSize {
    /// The size in logical pixels on a screen with `density` of its own to each.
    pub(super) fn on_screen(self, density: f32) -> Size<Pixels> {
        let density = if self.shapes { 1. } else { density };
        self.size.map(|side| px(side / density))
    }
}

/// A picture read whole, to be made as large as it is drawn.
pub(crate) struct Whole {
    made_of: MadeOf,
    /// Held for as long as what was decoded is.
    permit: Option<Permit>,
}

enum MadeOf {
    Pixels {
        picture: DynamicImage,
        // Keep the original GIF until the foreground preview asks for motion.
        // Embedded pictures and wallpaper stills keep using the normal path.
        gif: Option<Vec<u8>>,
        /// How many pixels it has by itself, each way. Those of a large Photoshop document are fewer here.
        own: (u32, u32),
        turn: Orientation,
    },
    Shapes {
        shapes: Box<ParsedSvg>,
        renderer: SvgRenderer,
    },
    /// An EPS drawing, which stet draws, or a metafile.
    Drawing(Box<dyn Drawable>),
    /// Windows' thumbnail of it.
    Thumbnail {
        image: Arc<RenderImage>,
        /// How many pixels the picture has by itself, each way. None when the thumbnail is all there is.
        own: Option<(u32, u32)>,
    },
}

/// Why there is no picture of a file.
#[derive(Debug, thiserror::Error)]
pub(crate) enum NoPicture {
    /// Its file couldn't be read.
    #[error(transparent)]
    Unread(#[from] io::Error),
    /// Its file is bigger than [`MAX_BYTES`].
    #[error("the file is too big to be read for its picture")]
    TooBig,
    /// It is a Photoshop document that was saved without the picture its layers make.
    #[error("the document was saved without its flattened picture")]
    NotFlattened,
    /// It is an EPS drawing that was saved without a small picture of itself, and stet isn't here to draw it.
    #[error("the drawing was saved without a small picture of itself")]
    NoneInside,
    /// It is an EPS drawing or a metafile that can't be drawn, and there is no small picture of it either.
    #[error(transparent)]
    NotDrawn(#[from] NotDrawn),
    /// It is broken, or of a kind read neither here nor by Windows.
    #[error("the file has no picture that can be read")]
    Unknown,
}

impl From<metafile::Error> for NoPicture {
    fn from(error: metafile::Error) -> Self {
        match error {
            metafile::Error::Io(error) => Self::Unread(error),
            metafile::Error::Failed(metafile::Failed::TooLarge) => Self::TooBig,
            error => Self::NotDrawn(error.into()),
        }
    }
}

impl From<psd::Error> for NoPicture {
    fn from(error: psd::Error) -> Self {
        match error {
            psd::Error::Io(error) => Self::Unread(error),
            psd::Error::NotFlattened => Self::NotFlattened,
            psd::Error::Broken | psd::Error::Unwanted => Self::Unknown,
        }
    }
}

/// A picture made for one size.
pub(crate) struct Decoded {
    pub(crate) image: Arc<RenderImage>,
    /// Some of it is see-through.
    pub(crate) see_through: bool,
    /// It is as sharp as the picture gets.
    pub(super) sharpest: bool,
}

/// Reads the picture `entry` whole from `path` (a temp copy for one in an archive), off the UI thread and until the
/// future is dropped. What can't be read here (HEIC, RAW…), or is bigger than [`MAX_BYTES`], comes from Windows: its
/// large thumbnail, which is there soon, or all of the picture when `all` says so and its codecs read it. All of an AVIF
/// is read at once, by the core. A Photoshop document is read whatever its size: most of it is its layers, which are
/// passed over. An EPS drawing is not read here: stet does that, and without it there is the small picture saved in it.
/// Neither is a metafile: a process of its own draws that.
///
/// # Errors
///
/// Why it can't be read here, when Windows doesn't read it either.
pub(crate) async fn open(
    path: &Path,
    entry: &FileEntry,
    permits: &Permits,
    sources: &Sources,
    renderer: SvgRenderer,
    background: &BackgroundExecutor,
    all: bool,
) -> Result<Whole, NoPicture> {
    let is_photoshop = is_photoshop(entry);
    let is_theirs = is_codec_picture(entry) && {
        let (path, ext) = (path.to_path_buf(), entry.ext().to_string());
        background.spawn(async move { is_for_codecs(&path, &ext) }).await
    };
    let why = if is_postscript(entry) {
        let permit = permits.take().await;
        let (path, drawing) = (path.to_path_buf(), sources.drawing.clone());
        if let Some(drawing) = background.spawn(async move { drawing(&path) }).await? {
            return Ok(Whole {
                made_of: MadeOf::Drawing(drawing),
                permit: Some(permit),
            });
        }
        NoPicture::NoneInside
    } else if is_metafile(entry) {
        let permit = permits.take().await;
        let (path, metafile) = (path.to_path_buf(), sources.metafile.clone());
        let opening = while_waited_for(background, move |waited_for| metafile(&path, waited_for));
        if let Some(drawing) = opening.await? {
            return Ok(Whole {
                made_of: MadeOf::Drawing(drawing),
                permit: Some(permit),
            });
        }
        // Another picture by its bytes, which Windows may read.
        NoPicture::Unknown
    } else if !is_photoshop && entry.size > MAX_BYTES {
        NoPicture::TooBig
    } else if is_theirs {
        NoPicture::Unknown
    } else {
        let permit = permits.take().await;
        let (path, ext) = (path.to_path_buf(), entry.ext().to_string());
        let reading = while_waited_for(background, move |waited_for| {
            if is_photoshop {
                return Whole::flattened(&path, renderer, permit, waited_for);
            }
            let bytes = read_file(&path, waited_for)?;
            Whole::of(bytes, &ext, renderer, permit).ok_or(NoPicture::Unknown)
        });
        match reading.await {
            Ok(whole) => return Ok(whole),
            Err(why) => why,
        }
    };
    let is_avif = matches!(why, NoPicture::Unknown) && {
        let path = path.to_path_buf();
        background.spawn(async move { shell::is_avif(&path) }).await
    };
    if all && !is_avif {
        background.timer(PASSED_BY).await;
    }
    let all = all || is_avif;
    if all && let Some(whole) = by_codecs(path, is_avif, permits, &sources.codecs, background).await {
        return Ok(whole);
    }
    let own = {
        let (path, size, permits) = (path.to_path_buf(), sources.codecs.size.clone(), permits.size.clone());
        background.spawn(async move {
            // Where the codecs had their turn already, the thumbnail is all there is.
            if all {
                return None;
            }
            let _permit = permits.take().await;
            size(&path).ok()
        })
    };
    let thumbnail = match (sources.thumbnail)(path, entry.modified, entry.size).await {
        Ok(answer) => {
            background
                .spawn(async move { core_bridge::picture(answer.pixels.as_deref()?) })
                .await
        }
        Err(_) => None,
    };
    let small = thumbnail.as_deref().map(pixels_of);
    let has_more = |own: &(u32, u32)| small.is_some_and(|small| nearest_f32(own.0) > small.width);
    let own = own.await.filter(has_more);
    // One of another shape, as a camera's RAW file may have it, would be drawn out of shape.
    let stands_for_it = small.is_some_and(|small| own.is_none_or(|own| is_as_wide_for_its_height(small, own)));
    if !all
        && !stands_for_it
        && let Some(whole) = by_codecs(path, false, permits, &sources.codecs, background).await
    {
        return Ok(whole);
    }
    let image = thumbnail.ok_or(why)?;
    Ok(Whole {
        made_of: MadeOf::Thumbnail {
            image,
            own: own.filter(|_| stands_for_it),
        },
        permit: None,
    })
}

/// All of the picture at `path`, by Windows' codecs, or by the core when it `is_avif`: that takes no longer than a photo
/// does here. None when it isn't read.
async fn by_codecs(
    path: &Path,
    is_avif: bool,
    permits: &Permits,
    codecs: &Codecs,
    background: &BackgroundExecutor,
) -> Option<Whole> {
    let alone = if is_avif {
        None
    } else {
        Some(permits.codec.take().await)
    };
    let permit = permits.take().await;
    let (path, read) = (path.to_path_buf(), codecs.read.clone());
    let reading = background.spawn(async move {
        let _until_it_is_read = alone;
        let shell::Decoded { own, pixels } = read(&path).ok()?;
        Whole::of_pixels(pixels, Some(own), permit)
    });
    reading.await
}

/// Whether the picture at `path`, of a kind for Windows' codecs by its extension `ext`, is one by its first bytes too,
/// which are read here. A camera's RAW file may begin as a TIFF does: the picture read here would be the stamp in front
/// of the photo.
pub(crate) fn is_for_codecs(path: &Path, ext: &str) -> bool {
    let mut head = Vec::new();
    let read = File::open(path).and_then(|file| file.take(1024).read_to_end(&mut head));
    read.is_ok() && matches!(sniff(&head, ext), None | Some(ImageFormat::Tiff))
}

/// Whether a thumbnail of `small` pixels has the shape of a picture of `own`, give or take a hundredth and a pixel.
fn is_as_wide_for_its_height(small: Size<f32>, own: (u32, u32)) -> bool {
    let height = small.width * nearest_f32(own.1) / nearest_f32(own.0);
    (height - small.height).abs() <= 1. + small.height / 100.
}

impl Whole {
    /// The picture whose file is `bytes`, with the extension `ext`. Its pixels are decoded here, which is work for a
    /// background thread. None when it isn't of a kind read here, is broken, or would take more than [`MAX_DECODED`].
    pub(crate) fn of(bytes: Vec<u8>, ext: &str, renderer: SvgRenderer, permit: Permit) -> Option<Self> {
        if let Some(pointer) = thumbs::pointer(&bytes) {
            return Self::of_pixels(pointer, None, permit);
        }
        let format = sniff(&bytes, ext)?;
        let made_of = if format == ImageFormat::Svg {
            MadeOf::Shapes {
                shapes: Box::new(drawing(&bytes, MAX_BYTES, &renderer)?),
                renderer,
            }
        } else {
            let reader = ImageReader::new(Cursor::new(bytes.as_slice()))
                .with_guessed_format()
                .ok()?;
            let mut decoder = reader.into_decoder().ok()?;
            let (width, height) = decoder.dimensions();
            // The decoder's own limits leave out the memory for what it hands over. Of an animation that is the first
            // frame.
            if width == 0 || height == 0 || decoder.total_bytes() > MAX_DECODED {
                return None;
            }
            MadeOf::Pixels {
                own: (width, height),
                turn: decoder.orientation().unwrap_or(Orientation::NoTransforms),
                picture: DynamicImage::from_decoder(decoder).ok()?,
                gif: (format == ImageFormat::Gif).then_some(bytes),
            }
        };
        Some(Self {
            made_of,
            permit: Some(permit),
        })
    }

    /// The picture that `pixels` are, which has `own` by itself when they are fewer.
    fn of_pixels(mut pixels: thumbs::Pixels, own: Option<(u32, u32)>, permit: Permit) -> Option<Self> {
        for [blue, _, red, _] in pixels.bgra.as_chunks_mut::<4>().0 {
            std::mem::swap(blue, red);
        }
        let own = own.unwrap_or((pixels.width, pixels.height));
        let picture = RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)?;
        Some(Self {
            made_of: MadeOf::Pixels {
                picture: picture.into(),
                gif: None,
                own,
                turn: Orientation::NoTransforms,
            },
            permit: Some(permit),
        })
    }

    /// The picture that the layers of the Photoshop document at `path` make, read for as long as `waited_for` says
    /// somebody waits for it. Of one that was saved without it, the small one that is there for a list of files.
    ///
    /// # Errors
    ///
    /// When the file can't be read, or has neither.
    fn flattened(
        path: &Path,
        renderer: SvgRenderer,
        permit: Permit,
        waited_for: impl Fn() -> bool,
    ) -> Result<Self, NoPicture> {
        let pixels = match psd::read(File::open(path)?, usize_from_u64(MAX_HELD), waited_for)? {
            psd::Flattened::Pixels(pixels) => pixels,
            psd::Flattened::Thumbnail(jpeg) => {
                return Self::of(jpeg, "", renderer, permit).ok_or(NoPicture::NotFlattened);
            }
        };
        let picture = RgbaImage::from_raw(pixels.width, pixels.height, pixels.rgba).ok_or(NoPicture::Unknown)?;
        Ok(Self {
            made_of: MadeOf::Pixels {
                picture: picture.into(),
                gif: None,
                own: pixels.own,
                turn: Orientation::NoTransforms,
            },
            permit: Some(permit),
        })
    }

    pub(crate) fn own_size(&self) -> OwnSize {
        match &self.made_of {
            MadeOf::Pixels {
                own: (width, height),
                turn,
                ..
            } => OwnSize {
                size: turned(size(nearest_f32(*width), nearest_f32(*height)), *turn),
                shapes: false,
            },
            MadeOf::Shapes { shapes, .. } => OwnSize {
                size: shapes.size(),
                shapes: true,
            },
            MadeOf::Drawing(drawing) => {
                let (width, height) = drawing.size();
                OwnSize {
                    size: size(nearest_f32(width * TO_A_POINT), nearest_f32(height * TO_A_POINT)),
                    shapes: true,
                }
            }
            MadeOf::Thumbnail { image, own } => OwnSize {
                size: own.map_or_else(
                    || pixels_of(image),
                    |(width, height)| size(nearest_f32(width), nearest_f32(height)),
                ),
                shapes: false,
            },
        }
    }

    /// Return frame zero without waiting for the animation. The remaining work
    /// and the decode permit travel together to the background worker.
    ///
    /// # Errors
    ///
    /// Returns the reason the first picture could not be drawn, or
    /// [`NoPicture::Unknown`] if the preview is no longer wanted.
    pub(super) fn preview(
        mut self,
        drawn: Size<f32>,
        waited_for: &dyn Fn() -> bool,
    ) -> Result<(Decoded, Option<Source>), NoPicture> {
        if !waited_for() {
            return Err(NoPicture::Unknown);
        }
        if let MadeOf::Pixels {
            gif: Some(bytes), own, ..
        } = &self.made_of
            && let Some(plan) = Plan::of(bytes, *own)
            && let MadeOf::Pixels {
                gif: Some(bytes),
                picture,
                ..
            } = self.made_of
        {
            let (first, source) = plan
                .first(picture, bytes, self.permit.take())
                .ok_or(NoPicture::Unknown)?;
            return Ok((first, Some(source)));
        }
        self.at(drawn, waited_for).map(|still| (still, None))
    }

    /// The picture to draw at `drawn`, in the screen's own pixels. It has at least as many as that, while there are so
    /// many, and fewer than twice as many each way: the GPU looks at no more of them for each it draws. Work for a
    /// background thread, which may wait for another process there, for as long as `waited_for` says that somebody waits
    /// for the picture.
    ///
    /// # Errors
    ///
    /// When the picture has no size, or what it is made of can't be drawn.
    pub(crate) fn at(self, drawn: Size<f32>, waited_for: &dyn Fn() -> bool) -> Result<Decoded, NoPicture> {
        let Self {
            made_of,
            permit: _until_it_is_made,
        } = self;
        match made_of {
            MadeOf::Pixels { picture, turn, .. } => reduced(picture, turn, drawn).ok_or(NoPicture::Unknown),
            MadeOf::Shapes { shapes, renderer } => {
                let pixels = drawn.map(|side| DevicePixels(saturating_i32(side.round()).max(1)));
                let image = renderer.render_parsed(&shapes, SvgSize::ExactSize(pixels));
                let image = image.map_err(|_| NoPicture::Unknown)?;
                Ok(Decoded {
                    see_through: is_see_through(&image),
                    image,
                    sharpest: drawn.width.max(drawn.height) >= MAX_SHAPES_SIDE,
                })
            }
            MadeOf::Drawing(drawing) => drawn_elsewhere(&*drawing, drawn, waited_for),
            MadeOf::Thumbnail { image, own } => Ok(Decoded {
                see_through: is_see_through(&image),
                image,
                sharpest: own.is_none(),
            }),
        }
    }

    /// The picture as a document has it. A document gives a picture the room its size asks for, up to the width of a
    /// line, so this one is no smaller than it was up to `widest` pixels, which no line is wider than. Work for a
    /// background thread, as [`Self::at`] is.
    pub(crate) fn in_text(self, widest: f32, waited_for: &dyn Fn() -> bool) -> Option<Arc<RenderImage>> {
        if let MadeOf::Shapes { shapes, renderer } = &self.made_of {
            return renderer.render_parsed(shapes, SvgSize::ScaleFactor(1.)).ok();
        }
        let widest = widest.min(self.own_size().size.width);
        self.at(size(widest, 0.), waited_for).ok().map(|decoded| decoded.image)
    }
}

/// Does `work` on a background thread, and lets it ask whether somebody waits for it: nobody does once this future was
/// dropped, as a view that closes does with its own.
pub(crate) async fn while_waited_for<T: Send + 'static>(
    background: &BackgroundExecutor,
    work: impl FnOnce(&dyn Fn() -> bool) -> T + Send + 'static,
) -> T {
    let waiting = Arc::new(());
    let waited_for = Arc::downgrade(&waiting);
    let working = background.spawn(async move { work(&|| waited_for.strong_count() > 0) });
    let done = working.await;
    drop(waiting);
    done
}

/// `drawing`, an EPS drawing or a metafile, on at least as many pixels as `drawn`, up to a limit, or else the small
/// picture that there is of it.
///
/// # Errors
///
/// Why it can't be drawn, when there is no small picture either.
fn drawn_elsewhere(
    drawing: &dyn Drawable,
    drawn: Size<f32>,
    waited_for: &dyn Fn() -> bool,
) -> Result<Decoded, NoPicture> {
    let (width, height) = drawing.size();
    let wanted = (f64::from(drawn.width) / width).max(f64::from(drawn.height) / height);
    let most = MAX_DRAWING_SIDE / width.max(height);
    let (pixels, sharpest) = match drawing.drawn(wanted.min(most), waited_for) {
        Ok(pixels) => (pixels, wanted >= most),
        Err(stopped) if stopped.is_stopped() => return Err(stopped.into()),
        Err(why) => (drawing.small().ok_or(why)?, true),
    };
    let image = core_bridge::picture(&pixels).ok_or(NoPicture::Unknown)?;
    Ok(Decoded {
        see_through: is_see_through(&image),
        image,
        sharpest,
    })
}

/// `picture` made smaller for `drawn` when it has that many more pixels, and turned as its file says.
fn reduced(picture: DynamicImage, turn: Orientation, drawn: Size<f32>) -> Option<Decoded> {
    let (width, height) = (picture.width(), picture.height());
    let drawn = turned(drawn, turn);
    let spare = (nearest_f32(width) / drawn.width).min(nearest_f32(height) / drawn.height);
    let least = (1..=width.max(height)).find(|by| can_be_held(width.div_ceil(*by), height.div_ceil(*by)))?;
    let by = saturating_u32(spare).max(least);
    let Reduced { bgra, see_through } = Reduced::of(picture, by)?;
    let mut picture = DynamicImage::from(bgra);
    picture.apply_orientation(turn);
    Some(Decoded {
        image: Arc::new(RenderImage::new([Frame::new(picture.into_rgba8())])),
        see_through,
        sharpest: by == least,
    })
}

/// Whether a picture of `width` x `height` is within what is held of one.
fn can_be_held(width: u32, height: u32) -> bool {
    width.max(height) <= Picture::MAX_SIDE && u64::from(width) * u64::from(height) * 4 <= MAX_HELD
}

/// `size` after `turn`, or before it: a quarter turn makes the width the height.
fn turned(size: Size<f32>, turn: Orientation) -> Size<f32> {
    match turn {
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH => {
            Size {
                width: size.height,
                height: size.width,
            }
        }
        Orientation::NoTransforms
        | Orientation::Rotate180
        | Orientation::FlipHorizontal
        | Orientation::FlipVertical => size,
    }
}

/// The drawing in `file`, the bytes of an SVG. One packed with gzip (`.svgz`) may have up to `most` bytes in it. None when
/// it is broken.
pub(crate) fn drawing(file: &[u8], most: u64, renderer: &SvgRenderer) -> Option<ParsedSvg> {
    renderer.parse_svg(&svg_text(file, most)?).ok()
}

/// The text of the SVG in `file`: one packed with gzip (`.svgz`) is unpacked, and may have up to `most` bytes in it.
/// None when it can't be unpacked, or has more.
pub(crate) fn svg_text(file: &[u8], most: u64) -> Option<Cow<'_, [u8]>> {
    const GZIP: [u8; 2] = [0x1F, 0x8B];
    if file.starts_with(&GZIP) {
        gunzip(file, most).ok().map(Cow::Owned)
    } else {
        Some(Cow::Borrowed(file))
    }
}

/// How many pixels `image` has each way.
pub(super) fn pixels_of(image: &RenderImage) -> Size<f32> {
    image.size(0).map(|side| nearest_f32(side.0))
}

/// Whether any pixel of `image` is not fully opaque.
fn is_see_through(image: &RenderImage) -> bool {
    let pixels = image.as_bytes(0).unwrap_or_default();
    pixels.as_chunks::<4>().0.iter().any(|[.., opaque]| *opaque != u8::MAX)
}

/// The format a file's first bytes (or, for SVG, its extension and text) say it is.
pub(crate) fn sniff(bytes: &[u8], ext: &str) -> Option<ImageFormat> {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(&[0x89, b'P', b'N', b'G']) {
        Some(ImageFormat::Png)
    } else if starts(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if starts(b"GIF8") {
        Some(ImageFormat::Gif)
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(ImageFormat::Webp)
    } else if starts(b"BM") {
        Some(ImageFormat::Bmp)
    } else if starts(&[b'I', b'I', 42, 0]) || starts(&[b'M', b'M', 0, 42]) {
        Some(ImageFormat::Tiff)
    } else if starts(&[0, 0, 1, 0]) {
        Some(ImageFormat::Ico)
    } else if bytes.len() > 2 && bytes[0] == b'P' && (b'1'..=b'6').contains(&bytes[1]) && bytes[2].is_ascii_whitespace()
    {
        Some(ImageFormat::Pnm)
    } else if ext == "svg" || ext == "svgz" || looks_like_svg(bytes) {
        Some(ImageFormat::Svg)
    } else {
        None
    }
}

/// An XML or SVG document: `<svg` within its first bytes.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    head.windows(4).any(|w| w == b"<svg")
}

/// The bytes of the file at `path`, read for as long as `waited_for` says somebody waits for them.
///
/// # Errors
///
/// When it can't be read, or is bigger than [`MAX_BYTES`] by now, whatever its entry said. Once nobody waits for the
/// bytes nobody hears this either.
fn read_file(path: &Path, waited_for: impl Fn() -> bool) -> Result<Vec<u8>, NoPicture> {
    /// How much is read before asking again.
    const PIECE: u64 = 1 << 20;
    let file = File::open(path)?;
    let size = file.metadata()?.len().min(MAX_BYTES);
    let mut bytes = Vec::with_capacity(usize_from_u64(size));
    let mut file = file.take(MAX_BYTES + 1);
    while waited_for() {
        if file.by_ref().take(PIECE).read_to_end(&mut bytes)? == 0 {
            // It is read to its end, or to the byte past the most there may be.
            return if file.limit() > 0 {
                Ok(bytes)
            } else {
                Err(NoPicture::TooBig)
            };
        }
    }
    Err(NoPicture::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use crate::testing::pictures::{Stet, gif, gzip, of_every_kind, webp};
    use glint_core::postscript;
    use image::{ExtendedColorType, ImageEncoder as _, Rgb, RgbImage, Rgba};
    use std::cell::Cell;
    use std::fmt::Write as _;
    use std::pin::{Pin, pin};
    use std::sync::Mutex;
    use std::task::{Context, Poll, Waker};

    /// What `future` has, asked once.
    fn poll<T>(future: impl Future<Output = T>) -> Poll<T> {
        pin!(future).poll(&mut Context::from_waker(Waker::noop()))
    }

    fn whole(bytes: Vec<u8>) -> Option<Whole> {
        let Poll::Ready(permit) = poll(Permits::default().take()) else {
            panic!("nobody else has a permit");
        };
        Whole::of(bytes, "", SvgRenderer::new(Arc::new(())), permit)
    }

    /// A PNG of `picture` that says it was taken with the camera held as `turn` puts right.
    fn png(picture: &RgbImage, turn: Orientation) -> Vec<u8> {
        // A TIFF with one entry: 0x0112, the orientation, a 16-bit number.
        let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend_from_slice(&[turn.to_exif(), 0, 0, 0, 0, 0, 0, 0]);
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::png::PngEncoder::new(&mut bytes);
        encoder.set_exif_metadata(exif).expect("a PNG can have EXIF");
        encoder
            .write_image(picture, picture.width(), picture.height(), ExtendedColorType::Rgb8)
            .expect("the picture is encoded");
        bytes
    }

    /// A PNG of `width` x `height`.
    fn photo(width: u32, height: u32) -> Vec<u8> {
        png(&RgbImage::new(width, height), Orientation::NoTransforms)
    }

    /// How many pixels are held of a picture drawn at `drawn`, and whether that is the sharpest it gets.
    fn held(bytes: Vec<u8>, drawn: Size<f32>) -> (Size<f32>, bool) {
        let decoded = whole(bytes)
            .expect("the picture is read")
            .at(drawn, &|| true)
            .expect("the picture is shown");
        (pixels_of(&decoded.image), decoded.sharpest)
    }

    /// A large Photoshop document is read with fewer pixels than it has, and is as large as it says all the same.
    #[test]
    fn a_picture_read_smaller_keeps_its_own_size() {
        let read = Whole {
            made_of: MadeOf::Pixels {
                picture: RgbaImage::new(40, 30).into(),
                gif: None,
                own: (4000, 3000),
                turn: Orientation::Rotate90,
            },
            permit: None,
        };
        let own = read.own_size().size;
        assert_eq!(own, size(3000., 4000.));
        let decoded = read.at(own, &|| true).expect("it is drawn");
        assert_eq!((pixels_of(&decoded.image), decoded.sharpest), (size(30., 40.), true));
    }

    const DRAWING: &str =
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12"><rect width="12" height="12"/></svg>"#;

    #[test]
    fn a_file_is_read_up_to_the_cap_and_not_past_it() {
        let dir = Scratch::new("picture-cap");
        let path = dir.join("picture.bmp");
        let read = || read_file(&path, || true).map(|bytes| bytes.len() as u64);
        let file = File::create(&path).unwrap();
        for size in [MAX_BYTES, MAX_BYTES - 1, 1 << 20, 1, 0] {
            file.set_len(size).unwrap();
            assert_eq!(read().ok(), Some(size));
        }
        file.set_len(MAX_BYTES + 1).unwrap();
        assert!(matches!(read(), Err(NoPicture::TooBig)));
        drop(file);
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(read(), Err(NoPicture::Unread(gone)) if gone.kind() == io::ErrorKind::NotFound));
    }

    #[test]
    fn a_file_nobody_waits_for_any_more_isnt_read_to_its_end() {
        let dir = Scratch::new("picture-left");
        let path = dir.join("picture.bmp");
        File::create(&path).unwrap().set_len(5 << 20).unwrap();
        let asked = Cell::new(0);
        let read = read_file(&path, || {
            asked.set(asked.get() + 1);
            asked.get() < 3
        });
        assert!(read.is_err());
        assert_eq!(asked.get(), 3, "two pieces, and no more");
    }

    #[test]
    fn two_pictures_are_decoded_at_once_and_the_next_waits_for_one_of_them() {
        let permits = Permits::default();
        let (first, second) = (poll(permits.take()), poll(permits.take()));
        assert!(first.is_ready() && second.is_ready());
        let mut third = pin!(permits.take());
        assert!(poll(third.as_mut()).is_pending());
        // One that stops waiting keeps no permit from the others.
        assert!(poll(permits.take()).is_pending());
        drop(first);
        let third = poll(third.as_mut());
        assert!(third.is_ready());
        assert!(poll(permits.take()).is_pending(), "two are taken again");
        drop(second);
        assert!(poll(permits.take()).is_ready());
    }

    #[test]
    fn a_picture_is_held_at_about_the_size_it_is_drawn() {
        // 1200 / 250 is 4.8: each four pixels become one.
        assert_eq!(held(photo(1200, 800), size(250., 167.)), (size(300., 200.), false));
        assert_eq!(held(photo(1200, 800), size(300., 200.)), (size(300., 200.), false));
        assert_eq!(held(photo(1200, 800), size(301., 201.)), (size(400., 267.), false));
        // From half its size up nothing can be left out.
        for drawn in [size(601., 401.), size(1200., 800.), size(9600., 6400.)] {
            assert_eq!(held(photo(1200, 800), drawn), (size(1200., 800.), true));
        }
    }

    #[test]
    fn a_picture_larger_than_the_gpu_takes_is_held_smaller() {
        let (pixels, sharpest) = held(photo(20_000, 10), size(1e6, 500.));
        assert_eq!(pixels, size(10_000., 5.));
        assert!(sharpest, "reading it again would give no more of it");
        assert!(can_be_held(16_384, 4096) && can_be_held(8192, 8192));
        assert!(!can_be_held(16_384, 4097) && !can_be_held(16_385, 1));
    }

    #[test]
    fn a_photo_is_turned_as_its_file_says() {
        // Red at the left, blue at the right.
        let picture = RgbImage::from_fn(40, 20, |x, _| Rgb(if x < 20 { [255, 0, 0] } else { [0, 0, 255] }));
        let upright = whole(png(&picture, Orientation::Rotate90)).expect("the photo is read");
        assert_eq!(upright.own_size().size, size(20., 40.));
        let decoded = upright.at(size(10., 20.), &|| true).expect("the photo is shown");
        assert_eq!(pixels_of(&decoded.image), size(10., 20.));
        let pixels = decoded.image.as_bytes(0).expect("it has a frame");
        assert_eq!(pixels[..4], [0, 0, 255, 255], "its left is its top now");
        assert_eq!(pixels[pixels.len() - 4..], [255, 0, 0, 255]);
    }

    #[test]
    fn a_picture_of_pixels_is_as_large_as_they_are_on_the_screen() {
        let own = whole(photo(300, 150)).expect("the picture is read").own_size();
        assert_eq!((own.size, own.shapes), (size(300., 150.), false));
        assert_eq!(own.on_screen(1.), size(px(300.), px(150.)));
        assert_eq!(own.on_screen(1.5), size(px(200.), px(100.)));
    }

    #[test]
    fn a_drawing_has_its_own_size_and_is_made_for_the_one_it_is_drawn_at() {
        let drawing = whole(DRAWING.into()).expect("the drawing is read");
        let own = drawing.own_size();
        assert_eq!((own.size, own.shapes), (size(24., 12.), true));
        assert_eq!(own.on_screen(1.5), size(px(24.), px(12.)));
        let decoded = drawing.at(size(360.4, 179.6), &|| true).expect("the drawing is drawn");
        assert_eq!(pixels_of(&decoded.image), size(360., 180.));
        assert!(decoded.see_through, "its right half is empty");
        assert!(!decoded.sharpest);
        assert_eq!(
            held(DRAWING.into(), size(8192., 4096.)),
            (size(8192., 4096.), true),
            "GPUI makes none larger"
        );
        // One thinner than a pixel is there all the same.
        let line =
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="9000" height="1"><rect width="9000" height="1"/></svg>"#;
        assert_eq!(held(line.into(), size(500., 0.06)), (size(500., 1.), false));
    }

    /// An EPS file of 300 x 150 points.
    fn eps(stet: &Arc<Stet>) -> Whole {
        Whole {
            made_of: MadeOf::Drawing(stet.drawing()),
            permit: None,
        }
    }

    #[test]
    fn an_eps_drawing_is_drawn_for_the_size_it_has_on_screen() {
        let stet = Arc::new(Stet::default());
        // 300 points are 400 logical pixels.
        let own = eps(&stet).own_size();
        assert_eq!((own.size, own.shapes), (size(400., 200.), true));
        let held = |drawn| {
            let decoded = eps(&stet).at(drawn, &|| true).expect("it is drawn");
            (pixels_of(&decoded.image), decoded.sharpest)
        };
        assert_eq!(held(size(600., 300.)), (size(600., 300.), false));
        // As its space is cut to whole pixels, one side may be a little longer than the drawing's shape has it.
        assert_eq!(held(size(101., 51.)), (size(102., 51.), false));
        assert_eq!(held(size(9000., 4500.)), (size(4096., 2048.), true));
        // A document has it as large as it is, up to the widest line.
        for (widest, wide) in [(1000., 400.), (300., 300.)] {
            let image = eps(&stet).in_text(widest, &|| true).expect("the document shows it");
            assert_eq!(pixels_of(&image).width, wide);
        }
    }

    #[test]
    fn an_eps_drawing_stet_cant_draw_shows_the_small_picture_in_its_file() {
        let at = |fails: fn() -> postscript::Error, small| {
            let stet = Arc::new(Stet::default());
            stet.fail(fails);
            stet.save_small(small);
            eps(&stet).at(size(600., 300.), &|| true)
        };
        let shown = at(|| postscript::Error::Failed, Some((30, 15))).expect("the small picture is shown");
        assert_eq!((pixels_of(&shown.image), shown.sharpest), (size(30., 15.), true));
        let none = at(|| postscript::Error::TooSlow, None);
        assert!(matches!(
            none,
            Err(NoPicture::NotDrawn(NotDrawn::Eps(postscript::Error::TooSlow)))
        ));
        // Nobody waits for that one any more, and nothing is read for nobody.
        let stopped = at(|| postscript::Error::Stopped, Some((30, 15)));
        assert!(matches!(stopped, Err(NoPicture::NotDrawn(why)) if why.is_stopped()));
    }

    /// A test's background work runs on the test's own thread, so here the work itself drops what waits for it, as a
    /// view that closes does meanwhile.
    #[gpui_kit::test]
    fn work_hears_when_nobody_waits_for_it_any_more(cx: &mut gpui_kit::TestAppContext) {
        type Waiting = Pin<Box<dyn Future<Output = ()> + Send>>;
        let (waiting, heard) = (Arc::new(Mutex::new(None::<Waiting>)), Arc::new(Mutex::new(Vec::new())));
        let (theirs, told) = (waiting.clone(), heard.clone());
        let background = cx.executor();
        let mut waits: Waiting = Box::pin(async move {
            let work = move |waited_for: &dyn Fn() -> bool| {
                let before = waited_for();
                drop(theirs.lock().unwrap().take());
                told.lock().unwrap().extend([before, waited_for()]);
            };
            while_waited_for(&background, work).await;
        });
        let asked = waits.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        assert!(asked.is_pending());
        *waiting.lock().unwrap() = Some(waits);
        cx.run_until_parked();
        assert_eq!(*heard.lock().unwrap(), [true, false]);
    }

    #[test]
    fn a_packed_drawing_is_unpacked_up_to_a_limit() {
        let packed = gzip(DRAWING.as_bytes());
        let own = whole(packed.clone()).expect("the drawing is read").own_size();
        assert_eq!((own.size, own.shapes), (size(24., 12.), true));
        let renderer = SvgRenderer::new(Arc::new(()));
        let most = DRAWING.len() as u64;
        assert!(drawing(&packed, most, &renderer).is_some());
        assert!(drawing(&packed, most - 1, &renderer).is_none());
        // GPUI's own reader unpacks nothing, so no other way around the limit is left.
        assert!(renderer.parse_svg(&packed).is_err());
    }

    #[test]
    fn a_drawing_packed_inside_another_isnt_unpacked() {
        let drawn = |inner: &[u8]| {
            let mut outer = String::from(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12"><image width="24" height="12" href="data:image/svg+xml,"#,
            );
            for byte in inner {
                write!(outer, "%{byte:02x}").expect("a string takes any text");
            }
            outer.push_str(r#""/></svg>"#);
            let decoded = whole(outer.into())
                .expect("the drawing is read")
                .at(size(24., 12.), &|| true)
                .expect("the drawing is drawn");
            let pixels = decoded.image.as_bytes(0).expect("it has a frame");
            pixels.iter().any(|byte| *byte != 0)
        };
        assert!(drawn(DRAWING.as_bytes()));
        assert!(!drawn(&gzip(DRAWING.as_bytes())));
    }

    #[test]
    fn a_picture_in_a_document_fills_the_widest_line_if_it_did_before() {
        let in_text = |bytes, widest| {
            whole(bytes)
                .and_then(|whole| whole.in_text(widest, &|| true))
                .expect("the document shows it")
        };
        assert_eq!(pixels_of(&in_text(photo(3000, 300), 1000.)), size(1000., 100.));
        assert_eq!(pixels_of(&in_text(photo(2999, 300), 1000.)), size(1500., 150.));
        assert_eq!(
            pixels_of(&in_text(photo(90, 3000), 1000.)),
            size(90., 3000.),
            "a narrow one has its own size, however tall"
        );
        // Of a drawing there are twice as many, for a sharp screen, and GPUI gives it the room of half of them.
        assert_eq!(pixels_of(&in_text(DRAWING.into(), 1000.)), size(48., 24.));
    }

    /// A file is read by what is in it, whatever its name says: a JPEG that is called a PNG is a JPEG.
    #[test]
    fn every_kind_of_picture_read_here_is_told_by_its_bytes() {
        for (kind, file) in of_every_kind(6, 4) {
            let read = whole(file).unwrap_or_else(|| panic!("{kind} is read"));
            assert_eq!(read.own_size().size, size(6., 4.), "{kind}");
        }
    }

    #[test]
    fn embedded_pictures_keep_their_first_frame() {
        for (animation, own) in [
            (gif((100, 80), (100, 80), 8, &[]), size(100., 80.)),
            // What is broken after its first frame doesn't matter.
            (gif((10, 10), (1, 1), 1, &[0x99]), size(10., 10.)),
            (webp((4, 4), 3), size(4., 4.)),
        ] {
            let animation = whole(animation).expect("its first frame is read");
            assert_eq!(animation.own_size().size, own);
            let decoded = animation.at(own, &|| true).expect("its first frame is shown");
            assert_eq!(decoded.image.frame_count(), 1);
        }
    }

    #[test]
    fn preview_plays_a_gif_but_leaves_single_frames_and_webp_alone() {
        let bytes = gif((100, 80), (100, 80), 8, &[]);
        let slide = whole(bytes.clone()).unwrap();
        let own = slide.own_size().size;
        let (first, movie) = slide.preview(own, &|| true).unwrap();
        let source = movie.unwrap();
        let movie = source.clip.clone();
        assert!(Arc::ptr_eq(&first.image, &movie.first));
        assert_eq!(movie.rest.len(), 7);
        assert_eq!(movie.delays.len(), 8);
        assert!(movie.delays.iter().all(|&ms| ms > 0));
        assert!(
            movie.rest.iter().all(|frame| frame.get().is_none()),
            "frame zero must be independent of later frames"
        );
        source.fill(|| true).unwrap();
        assert!(movie.rest.iter().all(|frame| frame.get().is_some()));
        assert!(whole(bytes).unwrap().preview(own, &|| false).is_err());
        for still in [gif((10, 10), (10, 10), 1, &[]), webp((4, 4), 3)] {
            assert!(whole(still).unwrap().preview(own, &|| true).unwrap().1.is_none());
        }
        let long = gif((2, 2), (2, 2), 601, &[]);
        let (_, movie) = whole(long).unwrap().preview(own, &|| true).unwrap();
        assert!(movie.is_none(), "a long sequence should never loop only its beginning");
    }

    #[test]
    fn a_picture_that_would_take_too_much_memory_is_refused() {
        // 65535 x 65535 would be 16 GB, from a file of a few dozen bytes, and 11600 x 11600 is 513 MiB.
        assert!(whole(gif((65535, 65535), (1, 1), 1, &[])).is_none());
        assert!(whole(gif((11600, 11600), (1, 1), 1, &[])).is_none());
        assert!(whole(webp((65536, 65535), 1)).is_none());
        // A frame can say it is larger than its canvas.
        assert!(whole(gif((1, 1), (11600, 11600), 1, &[])).is_none());
    }

    #[test]
    fn what_isnt_a_picture_is_none() {
        for bytes in [
            &b""[..],
            b"\x89PNG and then nothing of one",
            b"<svg",
            b"nothing of a picture",
        ] {
            assert!(whole(bytes.to_vec()).is_none());
        }
    }

    #[test]
    fn something_shows_through_a_picture_with_one_pixel_that_isnt_opaque() {
        let see_through = |opaque| {
            let mut pixels = RgbaImage::from_pixel(3, 2, Rgba([1, 2, 3, 255]));
            pixels.put_pixel(2, 1, Rgba([1, 2, 3, opaque]));
            is_see_through(&RenderImage::new([Frame::new(pixels)]))
        };
        assert!(!see_through(255));
        assert!(see_through(254));
    }
}
