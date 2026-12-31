//! Pictures read by Windows' codecs, set as the desktop wallpaper, turned a quarter in place, or put on the clipboard.

use super::super::clipboard::{bitmap_of, png_of};
use super::super::{Error, QuarterTurn};
use crate::thumbs::Pixels;
use crate::{avif, metafile};
use glint_model::num::saturating_u32;
use glint_win::clipboard::{Clipboard, Format};
use glint_win::shell::{Properties, PropertyKey};
use std::path::Path;
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Win32::Foundation::E_FAIL;
use windows::core::HSTRING;

/// The most pixels a picture is read with, which take 256 MB. A larger one is made smaller.
const MOST_READ: u32 = 64 << 20;

/// The most bytes that a picture's pixels go to the clipboard with as a bitmap: those of a photo of 32 megapixels. Of a
/// larger one there is only the PNG.
const MOST_AS_BITMAP: usize = 128 << 20;

/// Sets `path` as the desktop wallpaper.
///
/// # Errors
///
/// When Windows doesn't take it.
pub(crate) fn set_desktop_wallpaper(path: &Path) -> Result<(), Error> {
    Ok(glint_win::desktop::set_wallpaper(path)?)
}

/// Turns a picture a quarter in place. A JPEG turns by its EXIF orientation, which Windows,
/// browsers and photo apps follow, so its pixels aren't encoded again (each time loses quality);
/// the others (PNG, BMP, TIFF) are lossless, and their pixels turn.
///
/// # Errors
///
/// When the picture can't be opened, decoded, turned or written back.
pub(crate) fn rotate_image(path: &Path, turn: QuarterTurn) -> Result<(), Error> {
    use windows::Foundation::{PropertyType, PropertyValue};
    use windows::Graphics::Imaging::{BitmapEncoder, BitmapPropertySet, BitmapRotation, BitmapTypedValue};
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Storage::{FileAccessMode, StorageFile};

    let bytes = std::thread::scope(|scope| -> Result<Vec<u8>, Error> {
        let rotate = || -> Result<Vec<u8>, Error> {
            glint_win::com::mta();
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
            let in_stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
            let decoder = BitmapDecoder::CreateAsync(&in_stream)?.join()?;
            let out_stream = InMemoryRandomAccessStream::new()?;
            let encoder = BitmapEncoder::CreateForTranscodingAsync(&out_stream, &decoder)?.join()?;
            if decoder.DecoderInformation()?.CodecId()? == BitmapDecoder::JpegDecoderId()? {
                let next = turned_orientation(orientation(path), turn).ok_or(Error::NoOrientation)?;
                let turned = BitmapPropertySet::new()?;
                turned.Insert(
                    &HSTRING::from("System.Photo.Orientation"),
                    &BitmapTypedValue::Create(&PropertyValue::CreateUInt16(next)?, PropertyType::UInt16)?,
                )?;
                encoder.BitmapProperties()?.SetPropertiesAsync(&turned)?.join()?;
            } else {
                encoder.BitmapTransform()?.SetRotation(match turn {
                    QuarterTurn::Clockwise => BitmapRotation::Clockwise90Degrees,
                    QuarterTurn::Counterclockwise => BitmapRotation::Clockwise270Degrees,
                })?;
            }
            encoder.FlushAsync()?.join()?;
            drop(in_stream);
            drop(file);
            let size = u32::try_from(out_stream.Size()?).map_err(|_| Error::OutOfMemory)?;
            let reader = DataReader::CreateDataReader(&out_stream.GetInputStreamAt(0)?)?;
            reader.LoadAsync(size)?.join()?;
            let mut buf = vec![0u8; size as usize];
            reader.ReadBytes(&mut buf)?;
            Ok(buf)
        };
        std::thread::Builder::new()
            .name("rotate-image".into())
            .spawn_scoped(scope, rotate)
            .map_err(|_| Error::RotationPanicked)?
            .join()
            .map_err(|_| Error::RotationPanicked)?
    })?;
    Ok(crate::replace_contents(path, &bytes)?)
}

/// A picture as it goes to the clipboard.
pub(crate) struct Copied {
    /// It keeps what is see-through.
    png: Vec<u8>,
    /// For programs that know no PNG.
    bitmap: Option<Vec<u8>>,
}

impl Copied {
    /// Reads the picture at `path`: all its pixels, in the colors of a screen (sRGB) and turned as its file says it
    /// stands. Of an animation it is the first picture.
    ///
    /// # Errors
    ///
    /// When it can't be read ([`decoded`]).
    pub(crate) fn read(path: &Path) -> Result<Self, Error> {
        let Pixels {
            width,
            height,
            mut bgra,
        } = decoded(path)?.pixels;
        let bitmap = (bgra.len() <= MOST_AS_BITMAP).then(|| bitmap_of(width, height, &bgra));
        bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|[blue, _, red, _]| {
            std::mem::swap(blue, red);
        });
        let png = png_of(width, height, &bgra, png::Compression::Fast).ok_or(Error::OutOfMemory)?;
        Ok(Self { png, bitmap })
    }

    /// Puts it on the clipboard in place of what is there. Of a program that takes either, the first is what it takes.
    ///
    /// # Errors
    ///
    /// When the clipboard is busy or can't be written, or memory runs out.
    pub(crate) fn to_clipboard(&self) -> Result<(), Error> {
        let format = Format::registered("PNG");
        let mut clipboard = Clipboard::open()?;
        clipboard.empty()?;
        clipboard.put(format?, &self.png)?;
        if let Some(bitmap) = &self.bitmap {
            clipboard.put(Format::DIBV5, bitmap)?;
        }
        Ok(())
    }
}

/// A picture as it is read by Windows' codecs, or an AVIF or a metafile by Glint.
pub struct Decoded {
    /// How many pixels the picture has each way, which can be more than are here.
    pub own: (u32, u32),
    /// Those that are here.
    pub pixels: Pixels,
}

/// The picture at `path` as Windows' codecs read it: up to 64 million pixels of it, in the colors of a screen (sRGB) and
/// turned as its file says it stands. An AVIF is read here, and by them only when that fails. A metafile is drawn, on white
/// paper. This is work for a background thread, seconds of it for a camera's RAW file.
///
/// # Errors
///
/// When it isn't an AVIF that is read here, and Windows can't read it, or when it is a metafile that can't be drawn.
pub fn decoded(path: &Path) -> Result<Decoded, Error> {
    let read = match avif::whole(path) {
        Some(pixels) => Some(pixels),
        None => metafile::whole(path).transpose().map_err(not_drawn)?,
    };
    read.map_or_else(
        || by_codecs(path),
        |pixels| {
            Ok(Decoded {
                own: (pixels.width, pixels.height),
                pixels,
            })
        },
    )
}

/// What is said of a metafile that can't be drawn, as Windows says it of a picture that its codecs can't read.
fn not_drawn(error: metafile::Error) -> Error {
    match error {
        metafile::Error::Io(error) => windows::core::Error::from(error),
        _ => windows::core::Error::from(E_FAIL),
    }
    .into()
}

/// [`decoded`], by Windows' codecs alone.
///
/// # Errors
///
/// When Windows can't read it.
fn by_codecs(path: &Path) -> Result<Decoded, Error> {
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    };

    with_decoder(path, |decoder| {
        // The transform is of the picture as it is in the file, before it is turned.
        let sides = [decoder.PixelWidth()?, decoder.PixelHeight()?].map(f64::from);
        let scale = (f64::from(MOST_READ) / (sides[0] * sides[1])).sqrt().min(1.);
        let [across, down] = sides.map(|side| saturating_u32((side * scale).floor()).max(1));
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(across)?;
        transform.SetScaledHeight(down)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Straight,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::ColorManageToSRgb,
            )?
            .join()?;
        let is_on_its_side = decoder.OrientedPixelWidth()? != decoder.PixelWidth()?;
        let (width, height) = if is_on_its_side { (down, across) } else { (across, down) };
        let bgra = pixels.DetachPixelData()?.to_vec();
        Ok(Decoded {
            own: oriented_size(decoder)?,
            pixels: Pixels { width, height, bgra },
        })
    })
}

/// How many pixels the picture at `path` has each way, turned as [`decoded`] has it. Only the start of its file is read
/// for that, but for a metafile that doesn't say it there.
///
/// # Errors
///
/// As [`decoded`] has.
pub fn decoded_size(path: &Path) -> Result<(u32, u32), Error> {
    if let Some(size) = avif::size(path) {
        return Ok(size);
    }
    match metafile::size(path) {
        Some(size) => size.map_err(not_drawn),
        None => with_decoder(path, oriented_size),
    }
}

/// # Errors
///
/// When Windows doesn't say it.
fn oriented_size(decoder: &BitmapDecoder) -> windows::core::Result<(u32, u32)> {
    Ok((decoder.OrientedPixelWidth()?, decoder.OrientedPixelHeight()?))
}

/// What `read` has of Windows' decoder for the picture at `path`, on a thread of the multithreaded apartment, where its
/// async calls are waited for.
///
/// # Errors
///
/// When Windows can't read it.
fn with_decoder<T: Send>(
    path: &Path,
    read: impl FnOnce(&BitmapDecoder) -> windows::core::Result<T> + Send,
) -> Result<T, Error> {
    use windows::Storage::{FileAccessMode, StorageFile};

    let decode = || {
        glint_win::com::mta();
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
        read(&BitmapDecoder::CreateAsync(&stream)?.join()?)
    };
    std::thread::scope(|scope| Ok(scope.spawn(decode).join().map_err(|_| Error::Panicked)??))
}

/// A photo's EXIF orientation, as Windows' property system reads it: 0 when the photo has none; None when it can't be
/// read.
fn orientation(path: &Path) -> Option<u16> {
    Properties::of(path)
        .ok()
        .and_then(|properties| properties.u16(PropertyKey::PHOTO_ORIENTATION))
}

/// The orientation a quarter turn leaves, when the photo's is known: None asks to refuse the turn rather than
/// replace an orientation with a guess.
pub(in crate::shell) fn turned_orientation(orientation: Option<u16>, turn: QuarterTurn) -> Option<u16> {
    orientation.map(|orientation| orientation_after(orientation, turn))
}

/// An EXIF orientation (1–4 turned, 5–8 mirrored and turned) after another quarter turn.
pub(in crate::shell) fn orientation_after(orientation: u16, turn: QuarterTurn) -> u16 {
    const CLOCKWISE: [u16; 8] = [6, 7, 8, 5, 2, 3, 4, 1];
    const COUNTERCLOCKWISE: [u16; 8] = [8, 5, 6, 7, 4, 1, 2, 3];
    let from = if (1..=8).contains(&orientation) { orientation } else { 1 };
    let next = match turn {
        QuarterTurn::Clockwise => CLOCKWISE,
        QuarterTurn::Counterclockwise => COUNTERCLOCKWISE,
    };
    next[from as usize - 1]
}
