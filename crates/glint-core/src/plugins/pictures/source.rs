//! What pictures come from: a file, as far as there is something to see in it, or what a plugin gives.

use super::plan::Own;
use super::steps::{resized, turned};
use super::{Drawing, Wanted, read_svg, too_large, unread};
use crate::postscript::{self, Limits, TOOL};
use crate::psd::{self, Flattened};
use crate::scrub::moment;
use crate::thumbs::{Outcome, Pixels, win};
use crate::{said, tools};
use glint_model::english;
use glint_model::file_types::{TYPE_GROUPS, kind_of_name};
use glint_model::num::{saturating_u32, usize_from_u64};
use glint_model::plugins::picture::{Seen, Size};
use glint_model::plugins::wire::Failure;
use glint_win::pdf::PageRenderer;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read as _, Seek as _};
use std::path::Path;
use windows::Data::Pdf::{PdfDocument, PdfPage};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode, IBitmapFrame,
};
use windows::Storage::Streams::{
    DataWriter, FileOpenDisposition, FileRandomAccessStream, IRandomAccessStream, InMemoryRandomAccessStream,
};
use windows::Storage::{FileAccessMode, StorageOpenOptions};
use windows::core::{HSTRING, Interface as _};

/// The most bytes of a file that are held in memory to read a picture from.
const MOST_READ: u64 = 512 << 20;

/// The most bytes of an SVG.
const MOST_SHAPES: u64 = 64 << 20;

/// How large Windows is asked to make its own picture of a file.
const THUMBNAIL: u32 = 1024;

/// What a picture comes from, once it is known how large that is.
#[derive(Debug)]
pub(super) struct Opened {
    pub(super) own: Own,
    /// How many pages there are in it, as in a document.
    pub(super) pages: u32,
    from: From,
}

#[derive(Debug)]
enum From {
    /// One of Windows' codecs reads it.
    Coded(IBitmapFrame),
    /// Windows' reader of PDFs draws it.
    Page(PdfPage),
    /// It is what all the layers of a Photoshop document make together.
    Layers(File),
    /// The window's drawer of SVGs does.
    Svg(Box<dyn Drawing>),
    /// stet does. It has so many points for each pixel.
    PostScript(postscript::Drawing, f64),
    /// Its pixels are there already.
    Made(Pixels),
}

impl Opened {
    /// What there is to see in the file at `path`, which is open as `file`, as far as `seen` says.
    ///
    /// # Errors
    ///
    /// When there is nothing, or it can't be read.
    pub(super) fn of_file(seen: &Seen, path: &Path, file: File, wanted: Wanted) -> Result<Self, Failure> {
        let ext = path.extension().and_then(OsStr::to_str).unwrap_or_default();
        let group = kind_of_name(&seen.path).group;
        match &*ext.to_ascii_lowercase() {
            "pdf" | "ai" => Self::page(&stream(path, file)?, seen.page),
            "psd" | "psb" => Self::layers(file),
            "eps" => Self::postscript(path),
            "svg" | "svgz" => Self::svg(&whole(file, MOST_SHAPES)?),
            _ if *group == TYPE_GROUPS.video => {
                // Windows may have it from a program that knows more kinds of videos, and that is always the same one.
                let usual = || seen.second.map_or_else(|| thumbnail(path), |_| None);
                moment(path, seen.second, wanted)
                    .map_or_else(
                        |error| usual().ok_or_else(|| Failure::Said(error.to_string())),
                        |moment| Ok(turned(&moment.pixels, moment.turn)),
                    )
                    .map(Self::made)
            }
            _ if *group == TYPE_GROUPS.images => {
                let coded = stream(path, file).and_then(|stream| Self::coded(&stream, seen.page));
                // One that Windows has no codec for may have a thumbnail all the same.
                coded.or_else(|why| thumbnail(path).map(Self::made).ok_or(why))
            }
            _ => thumbnail(path).map(Self::made).ok_or_else(|| {
                let name = path.file_name().unwrap_or_default().display().to_string();
                Failure::Said(said(english!("There is no picture of “{name}”."), &[("name", &name)]))
            }),
        }
    }

    /// The picture that a file has which consists of these `bytes`.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub(super) fn of_bytes(bytes: &[u8]) -> Result<Self, Failure> {
        const GZIP: [u8; 2] = [0x1F, 0x8B];
        let head = &bytes[..bytes.len().min(1024)];
        if head.starts_with(&GZIP) || head.windows(4).any(|part| part == b"<svg") {
            Self::svg(bytes)
        } else {
            Self::coded(&in_memory(bytes).map_err(unread)?, None)
        }
    }

    /// The picture that has these pixels already.
    pub(super) fn made(pixels: Pixels) -> Self {
        let size = Size {
            width: pixels.width,
            height: pixels.height,
        };
        Self {
            own: Own { size, is_shapes: false },
            pages: 1,
            from: From::Made(pixels),
        }
    }

    /// The picture in this size.
    ///
    /// # Errors
    ///
    /// When it can't be read or drawn.
    pub(super) fn at(self, size: Size, wanted: Wanted) -> Result<Pixels, Failure> {
        let Size { width, height } = size;
        Ok(match self.from {
            From::Coded(frame) => decoded(&frame, size).map_err(unread)?,
            From::Page(page) => {
                let bgra = PageRenderer::new().and_then(|mut renderer| renderer.draw(&page, width, height));
                Pixels {
                    width,
                    height,
                    bgra: bgra.map_err(unread)?,
                }
            }
            From::Layers(file) => resized(&flattened(file, size, wanted)?, size),
            From::Svg(drawing) => {
                let drawn = drawing.at(size);
                resized(
                    &drawn.ok_or_else(|| Failure::Broken("the SVG can't be drawn".into()))?,
                    size,
                )
            }
            From::PostScript(drawing, points) => {
                let scale = f64::from(width) / f64::from(self.own.size.width) / points;
                let drawn = drawing.drawn(scale, Limits::PREVIEW, wanted);
                resized(&drawn.map_err(|error| Failure::Said(error.to_string()))?, size)
            }
            From::Made(pixels) => {
                if self.own.size == size {
                    pixels
                } else {
                    resized(&pixels, size)
                }
            }
        })
    }

    /// The picture that Windows' codecs read in `stream`: the `page`, counted from 1, or what the file is there for.
    ///
    /// # Errors
    ///
    /// When there is none.
    fn coded(stream: &IRandomAccessStream, page: Option<u32>) -> Result<Self, Failure> {
        let decoder = BitmapDecoder::CreateAsync(stream).and_then(|making| making.join());
        let decoder = decoder.map_err(unread)?;
        let count = decoder.FrameCount().map_err(unread)?;
        let frame = if let Some(page) = page {
            has_page(page, count)?;
            let frame = decoder.GetFrameAsync(page - 1).and_then(|frame| frame.join());
            frame.and_then(|frame| frame.cast())
        } else {
            most_of(&decoder, count)
        };
        let frame: IBitmapFrame = frame.map_err(unread)?;
        let width = frame.OrientedPixelWidth();
        let size = width.and_then(|width| Ok((width, frame.OrientedPixelHeight()?)));
        let (width, height) = size.map_err(unread)?;
        Ok(Self {
            own: Own {
                size: Size { width, height },
                is_shapes: false,
            },
            pages: count,
            from: From::Coded(frame),
        })
    }

    /// The `page` of the PDF in `stream`, counted from 1, or its first.
    ///
    /// # Errors
    ///
    /// When Windows can't read it, or there is none.
    fn page(stream: &IRandomAccessStream, page: Option<u32>) -> Result<Self, Failure> {
        let document = PdfDocument::LoadFromStreamAsync(stream).and_then(|loading| loading.join());
        let document = document.map_err(unread)?;
        let page = page.unwrap_or(1);
        let pages = document.PageCount().map_err(unread)?;
        has_page(page, pages)?;
        let page = document.GetPage(page - 1).map_err(unread)?;
        let size = page.Size().map_err(unread)?;
        Ok(Self {
            own: shapes(size.Width.into(), size.Height.into()),
            pages,
            from: From::Page(page),
        })
    }

    /// The Photoshop document in `file`.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    fn layers(mut file: File) -> Result<Self, Failure> {
        let (width, height) = psd::size(&mut file).map_err(unread)?;
        file.rewind().map_err(unread)?;
        Ok(Self {
            own: Own {
                size: Size { width, height },
                is_shapes: false,
            },
            pages: 1,
            from: From::Layers(file),
        })
    }

    /// The EPS drawing at `path`, or the small picture that is saved in it.
    ///
    /// # Errors
    ///
    /// When it can't be read, or only stet could draw it and isn't there.
    fn postscript(path: &Path) -> Result<Self, Failure> {
        /// As many as a display's inch has, and an EPS's.
        const POINTS: f64 = 72.0 / 96.0;
        let drawing = postscript::Drawing::open(path).map_err(unread)?;
        if postscript::is_installed() {
            let (width, height) = drawing.size();
            return Ok(Self {
                own: shapes(width / POINTS, height / POINTS),
                pages: 1,
                from: From::PostScript(drawing, POINTS),
            });
        }
        let small = drawing.small().map(Self::made);
        small.ok_or_else(|| Failure::Said(tools::command(TOOL).map_or_else(|why| why.to_string(), |_| String::new())))
    }

    /// The SVG that `bytes` are.
    ///
    /// # Errors
    ///
    /// When it is broken.
    fn svg(bytes: &[u8]) -> Result<Self, Failure> {
        let drawing = read_svg(bytes).ok_or_else(|| Failure::Broken("the SVG can't be read".into()))?;
        let (width, height) = drawing.size();
        Ok(Self {
            own: shapes(width.into(), height.into()),
            pages: 1,
            from: From::Svg(drawing),
        })
    }
}

/// Shapes that are so wide and high in pixels of a display's.
fn shapes(width: f64, height: f64) -> Own {
    let side = |side: f64| saturating_u32(side.round()).max(1);
    Own {
        size: Size {
            width: side(width),
            height: side(height),
        },
        is_shapes: true,
    }
}

/// Looks whether something that has `count` pages has this one, counted from 1.
///
/// # Errors
///
/// When it hasn't.
fn has_page(page: u32, count: u32) -> Result<(), Failure> {
    if (1..=count).contains(&page) {
        Ok(())
    } else {
        Err(Failure::Broken(format!("no page {page}: there are {count}")))
    }
}

/// All that is in `file`.
///
/// # Errors
///
/// When that is more than `most` bytes, or Windows can't read it.
fn whole(file: File, most: u64) -> Result<Vec<u8>, Failure> {
    let size = file.metadata().map_err(unread)?.len();
    if size > most {
        return Err(too_large());
    }
    let mut whole = Vec::with_capacity(usize_from_u64(size));
    file.take(most).read_to_end(&mut whole).map_err(unread)?;
    Ok(whole)
}

/// What is in the file at `path`, for a reader of Windows' that takes of it what it needs. `file` is the same, and is read
/// whole when Windows can't open it by its path here, as when that is too long.
///
/// # Errors
///
/// When that is too much, or Windows can't read it.
fn stream(path: &Path, file: File) -> Result<IRandomAccessStream, Failure> {
    let opened = FileRandomAccessStream::OpenWithOptionsAsync(
        &HSTRING::from(path),
        FileAccessMode::Read,
        StorageOpenOptions::AllowReadersAndWriters,
        FileOpenDisposition::OpenExisting,
    );
    match opened.and_then(|opening| opening.join()) {
        Ok(stream) => Ok(stream),
        Err(_) => in_memory(&whole(file, MOST_READ)?).map_err(unread),
    }
}

/// The same for what consists of these `bytes`.
///
/// # Errors
///
/// When there is no room for them.
fn in_memory(bytes: &[u8]) -> windows::core::Result<IRandomAccessStream> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.FlushAsync()?.join()?;
    stream.cast()
}

/// What all the layers of the Photoshop document in `file` make together, for this `size`.
///
/// # Errors
///
/// When it can't be read, or nobody has `wanted` it any more.
fn flattened(file: File, size: Size, wanted: Wanted) -> Result<Pixels, Failure> {
    // At least two of its pixels each way for one that is needed: what is averaged here is never less than one.
    let most = usize_from_u64(size.pixels()).saturating_mul(4 * 4);
    match psd::read(file, most, wanted).map_err(unread)? {
        Flattened::Pixels(psd::Pixels {
            width,
            height,
            rgba: mut bgra,
            ..
        }) => {
            bgra.as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|pixel| pixel.swap(0, 2));
            Ok(Pixels { width, height, bgra })
        }
        // It was saved without its picture, but for this small one.
        Flattened::Thumbnail(jpeg) => {
            let small = Opened::coded(&in_memory(&jpeg).map_err(unread)?, None)?;
            let own = small.own.size;
            small.at(own, wanted)
        }
    }
}

/// The picture that a file is there for: its first, or the largest of an icon.
///
/// # Errors
///
/// When Windows can't read it.
fn most_of(decoder: &BitmapDecoder, count: u32) -> windows::core::Result<IBitmapFrame> {
    if decoder.DecoderInformation()?.CodecId()? != BitmapDecoder::IcoDecoderId()? {
        return decoder.cast();
    }
    let mut largest: Option<(u32, IBitmapFrame)> = None;
    for at in 0..count {
        let frame: IBitmapFrame = decoder.GetFrameAsync(at)?.join()?.cast()?;
        let width = frame.PixelWidth()?;
        if largest.as_ref().is_none_or(|(widest, _)| width > *widest) {
            largest = Some((width, frame));
        }
    }
    largest.map_or_else(|| decoder.cast(), |(_, frame)| Ok(frame))
}

/// The pixels of `frame` in this size, upright and in the colors of a usual display.
///
/// # Errors
///
/// When Windows can't read it.
fn decoded(frame: &IBitmapFrame, size: Size) -> windows::core::Result<Pixels> {
    let own = (frame.PixelWidth()?, frame.PixelHeight()?);
    let is_on_its_side = own != (frame.OrientedPixelWidth()?, frame.OrientedPixelHeight()?);
    let transform = BitmapTransform::new()?;
    // It is made smaller before it is turned.
    let (width, height) = if is_on_its_side {
        (size.height, size.width)
    } else {
        (size.width, size.height)
    };
    if own != (width, height) {
        transform.SetScaledWidth(width)?;
        transform.SetScaledHeight(height)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    }
    let pixels = frame
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .join()?;
    Ok(Pixels {
        width: size.width,
        height: size.height,
        bgra: pixels.DetachPixelData()?.to_vec(),
    })
}

/// What Windows shows of the file at `path`, whichever of its programs that is from: its thumbnail, or its own icon.
fn thumbnail(path: &Path) -> Option<Pixels> {
    // These want an apartment that a thread has for itself.
    let outcome = std::thread::scope(|scope| {
        let asked = scope.spawn(|| {
            win::init_thread(true);
            win::outcome(path, THUMBNAIL, false)
        });
        asked.join().ok()
    });
    match outcome? {
        Outcome::Found { pixels, .. } | Outcome::Icon { pixels, .. } | Outcome::Smaller { pixels, .. } => Some(pixels),
        _ => None,
    }
}
