//! Pictures as the bytes of a file, written by Windows' codecs.

use super::steps::{is_opaque, on_white};
use crate::said;
use crate::thumbs::Pixels;
use glint_model::english;
use glint_model::num::nearest_f32;
use glint_model::plugins::ask::Format;
use glint_model::plugins::wire::Failure;
use windows::Foundation::{PropertyType, PropertyValue};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat, BitmapPropertySet, BitmapTypedValue,
};
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::core::h;

/// How good a JPEG is, from 1 to 100, from which on the edges between its colors are as sharp as the others.
const SHARP: f64 = 90.0;

/// How many pixels an inch of a new picture has, where somebody asks: as many as a display's.
const INCH: f64 = 96.0;

/// A file of this `format` that has `picture`, as good as `quality` says, from 1 to 100, where that matters.
///
/// # Errors
///
/// When Windows can't write that. Not every PC has what it takes for HEIC.
pub(super) fn written(picture: Pixels, format: Format, quality: f64) -> Result<Vec<u8>, Failure> {
    // What is see-through would be black there.
    let picture = if matches!(format, Format::Jpeg | Format::Bmp | Format::Heic) {
        on_white(picture)
    } else {
        picture
    };
    encoded(&picture, format, quality).map_err(|error| {
        let name = match format {
            Format::Png => "PNG",
            Format::Jpeg => "JPEG",
            Format::Tiff => "TIFF",
            Format::Bmp => "BMP",
            Format::Gif => "GIF",
            Format::Heic => "HEIC",
        };
        Failure::Said(said(
            english!("Windows couldn't save the picture as {type}: {error}"),
            &[("type", name), ("error", &error.to_string())],
        ))
    })
}

/// What the codec for `format` makes of `picture`.
///
/// # Errors
///
/// When there is none, or it can't.
fn encoded(picture: &Pixels, format: Format, quality: f64) -> windows::core::Result<Vec<u8>> {
    let codec = match format {
        Format::Png => BitmapEncoder::PngEncoderId(),
        Format::Jpeg => BitmapEncoder::JpegEncoderId(),
        Format::Tiff => BitmapEncoder::TiffEncoderId(),
        Format::Bmp => BitmapEncoder::BmpEncoderId(),
        Format::Gif => BitmapEncoder::GifEncoderId(),
        Format::Heic => BitmapEncoder::HeifEncoderId(),
    };
    let options = BitmapPropertySet::new()?;
    if matches!(format, Format::Jpeg | Format::Heic) {
        let quality = PropertyValue::CreateSingle(nearest_f32(quality / 100.0))?;
        options.Insert(
            h!("ImageQuality"),
            &BitmapTypedValue::Create(&quality, PropertyType::Single)?,
        )?;
    }
    if format == Format::Jpeg && quality >= SHARP {
        // WICJpegYCrCbSubsampling444: each pixel has a color of its own.
        let all = PropertyValue::CreateUInt8(3)?;
        options.Insert(
            h!("JpegYCrCbSubsampling"),
            &BitmapTypedValue::Create(&all, PropertyType::UInt8)?,
        )?;
    }
    let stream = InMemoryRandomAccessStream::new()?;
    let encoder = BitmapEncoder::CreateWithEncodingOptionsAsync(codec?, &stream, &options)?.join()?;
    let alpha = if is_opaque(picture) {
        BitmapAlphaMode::Ignore
    } else {
        BitmapAlphaMode::Straight
    };
    let Pixels { width, height, bgra } = picture;
    encoder.SetPixelData(BitmapPixelFormat::Bgra8, alpha, *width, *height, INCH, INCH, bgra)?;
    encoder.FlushAsync()?.join()?;
    let size = u32::try_from(stream.Size()?).unwrap_or(u32::MAX);
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let read = reader.LoadAsync(size)?.join()?;
    let mut bytes = vec![0; usize::try_from(read).unwrap_or(0)];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}
