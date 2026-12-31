//! Thumbnails Glint makes itself, of files that have their picture in them and that Windows has no handler for that
//! works: a Photoshop document's layers together, and the small picture saved in an EPS drawing, or else the drawing
//! itself.

use super::{Outcome, Pixels};
use crate::postscript::{self, Drawing, Limits};
use crate::psd::{self, Flattened};
use glint_model::num::{nearest_f32, nearest_f64, saturating_u32};
use std::fs::File;
use std::io::{self, Seek};
use std::path::Path;
use std::time::Instant;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode,
};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::E_FAIL;

/// The small JPEG in a Photoshop document has 160 pixels on its long side at most: enough for a thumbnail up to this
/// size, without reading the picture itself.
const SMALL: u32 = 160;

/// Why there is no thumbnail.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Photoshop(#[from] psd::Error),
    #[error(transparent)]
    Windows(#[from] windows::core::Error),
    #[error("the file has no small picture in it")]
    NoPicture,
}

/// The picture of the Photoshop document at `path`, at most `size` pixels on its long side.
///
/// # Errors
///
/// When the file can't be read, or has no picture in it.
pub(crate) fn photoshop(path: &Path, size: u32) -> Result<Pixels, Error> {
    let mut file = File::open(path)?;
    if size <= SMALL
        && let Some(jpeg) = psd::small(&mut file)?
        && let Ok(pixels) = decoded(&jpeg, Kind::Jpeg, size)
    {
        return Ok(pixels);
    }
    file.rewind()?;
    // Twice as large each way as it gets, so that what is averaged here is never less than a pixel.
    let most = usize::try_from(size).unwrap_or(usize::MAX).saturating_mul(2);
    let most = most.saturating_mul(most).saturating_mul(4);
    match psd::read(file, most, || true)? {
        Flattened::Pixels(picture) => Ok(fitted(&picture, size)),
        Flattened::Thumbnail(jpeg) => Ok(decoded(&jpeg, Kind::Jpeg, size)?),
    }
}

/// The small picture saved in the EPS drawing at `path`, at most `size` pixels on its long side.
///
/// # Errors
///
/// When the file can't be read, or has no small picture in it that Windows reads.
pub(crate) fn postscript(path: &Path, size: u32) -> Result<Pixels, Error> {
    let mut file = File::open(path)?;
    if let Some(tiff) = postscript::file::tiff(&mut file)?
        && let Ok(pixels) = decoded(&tiff, Kind::Tiff, size)
    {
        return Ok(pixels);
    }
    let jpeg = postscript::file::jpeg(&mut file)?.ok_or(Error::NoPicture)?;
    Ok(decoded(&jpeg, Kind::Jpeg, size)?)
}

/// The EPS drawing at `path` itself, `size` pixels on its long side: stet draws it, for as long as `wanted` says that
/// somebody waits for it.
pub(crate) fn drawn(path: &Path, size: u32, wanted: impl Fn() -> bool) -> Outcome {
    let started = Instant::now();
    let drawn = Drawing::open(path)
        .map_err(postscript::Error::from)
        .and_then(|drawing| drawing.fitted(size, Limits::THUMBNAIL, wanted));
    match drawn {
        Ok(pixels) => Outcome::Found {
            pixels,
            ms: nearest_f32(started.elapsed().as_secs_f64() * 1000.0),
        },
        Err(postscript::Error::Stopped) => Outcome::Stopped,
        Err(error) => Outcome::Nothing {
            // These would end the same way the next time.
            lasting: matches!(error, postscript::Error::Failed | postscript::Error::TooSlow),
        },
    }
}

/// `picture` with its long side at most `size`.
fn fitted(picture: &psd::Pixels, size: u32) -> Pixels {
    let from = (picture.width, picture.height);
    let (width, height) = scaled(picture.width, picture.height, size);
    let mut bgra = averaged(&picture.rgba, from, (width, height));
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Pixels { width, height, bgra }
}

/// `picture` with its long side at most `size`. One that fits already stays as it is.
pub(crate) fn smaller(picture: Pixels, size: u32) -> Pixels {
    let from = (picture.width, picture.height);
    let (width, height) = scaled(picture.width, picture.height, size);
    if (width, height) == from {
        return picture;
    }
    let bgra = averaged(&picture.bgra, from, (width, height));
    Pixels { width, height, bgra }
}

/// The picture of `from` pixels that `pixels` are, three colors and how opaque each is, made one of `to` pixels, which
/// is no larger: each new pixel is the average of those it covers, by how much of each, and as opaque as they are.
fn averaged(pixels: &[u8], from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    let (pixels, _) = pixels.as_chunks::<4>();
    let rows: Vec<&[[u8; 4]]> = pixels
        .chunks(usize::try_from(from.0).unwrap_or(usize::MAX).max(1))
        .collect();
    let (columns, lines) = (covered(from.0, to.0), covered(from.1, to.1));
    let mut made = Vec::with_capacity(columns.len() * lines.len() * 4);
    for line in &lines {
        for column in &columns {
            let (mut sums, mut opaque, mut whole) = ([0_u64; 3], 0_u64, 0_u64);
            for (y, high) in line {
                let row = rows.get(*y).copied().unwrap_or_default();
                for (x, wide) in column {
                    let [colors @ .., alpha] = row.get(*x).copied().unwrap_or_default();
                    let part = high * wide;
                    let seen = part * u64::from(alpha);
                    for (sum, color) in sums.iter_mut().zip(colors) {
                        *sum += u64::from(color) * seen;
                    }
                    opaque += seen;
                    whole += part;
                }
            }
            made.extend(sums.map(|sum| psd::mean(sum, opaque.max(1))));
            made.push(psd::mean(opaque, whole.max(1)));
        }
    }
    made
}

/// For each of `to` pixels that a line of `from` is made into, the ones it covers, and how much of each in `to`ths.
fn covered(from: u32, to: u32) -> Vec<Vec<(usize, u64)>> {
    let (from, to) = (u64::from(from), u64::from(to.max(1)));
    let of = |at: u64| {
        let (start, end) = (at * from, (at + 1) * from);
        (start / to..end.div_ceil(to))
            .map(|pixel| {
                let part = end.min((pixel + 1) * to) - start.max(pixel * to);
                (usize::try_from(pixel).unwrap_or(usize::MAX), part)
            })
            .collect()
    };
    (0..to).map(of).collect()
}

/// The sides of a picture made to fit in `size`. One that fits already stays as it is.
pub(super) fn scaled(width: u32, height: u32, size: u32) -> (u32, u32) {
    let long = width.max(height);
    if long <= size {
        return (width, height);
    }
    let shorter = |side: u32| {
        let exact = nearest_f64(side) * nearest_f64(size) / nearest_f64(long);
        saturating_u32(exact.round()).max(1)
    };
    (shorter(width), shorter(height))
}

/// What a picture inside a file is.
#[derive(Clone, Copy, Debug)]
pub(super) enum Kind {
    Jpeg,
    Png,
    Tiff,
}

/// The picture that `png` is, at most `size` pixels on its long side.
///
/// # Errors
///
/// When Windows can't read it.
pub(crate) fn decoded_png(png: &[u8], size: u32) -> windows::core::Result<Pixels> {
    decoded(png, Kind::Png, size)
}

/// The picture that `bytes` are, at most `size` pixels on its long side, read by Windows' own codec for its kind, on a
/// thread of the multithreaded apartment, where its async calls are waited for.
///
/// # Errors
///
/// When Windows can't read it.
fn decoded(bytes: &[u8], kind: Kind, size: u32) -> windows::core::Result<Pixels> {
    let as_saved = ExifOrientationMode::IgnoreExifOrientation;
    let sides = |width, height| scaled(width, height, size);
    read(bytes, kind, sides, as_saved, ColorManagementMode::DoNotColorManage)
}

/// The same for a small picture of a photo that has these `sides`, at most `size` pixels on its long side: with the photo's
/// proportions, upright however the camera was held, and in the colors of a usual display.
///
/// # Errors
///
/// When Windows can't read it.
pub(super) fn upright(bytes: &[u8], kind: Kind, sides: (u32, u32), size: u32) -> windows::core::Result<Pixels> {
    let turned = ExifOrientationMode::RespectExifOrientation;
    let sides = |_, _| scaled(sides.0, sides.1, size);
    read(bytes, kind, sides, turned, ColorManagementMode::ColorManageToSRgb)
}

/// The picture that `bytes` are, with the sides that `sides` makes of its own, turned and in the colors as these say.
///
/// # Errors
///
/// When Windows can't read it.
fn read(
    bytes: &[u8],
    kind: Kind,
    sides: impl Fn(u32, u32) -> (u32, u32) + Sync,
    orientation: ExifOrientationMode,
    colors: ColorManagementMode,
) -> windows::core::Result<Pixels> {
    let decode = || -> windows::core::Result<Pixels> {
        glint_win::com::mta();
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(bytes)?;
        writer.StoreAsync()?.join()?;
        writer.FlushAsync()?.join()?;
        let codec = match kind {
            Kind::Jpeg => BitmapDecoder::JpegDecoderId()?,
            Kind::Png => BitmapDecoder::PngDecoderId()?,
            Kind::Tiff => BitmapDecoder::TiffDecoderId()?,
        };
        let decoder = BitmapDecoder::CreateWithIdAsync(codec, &stream)?.join()?;
        let own = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        // It is made smaller before it is turned.
        let (width, height) = sides(own.0, own.1);
        let is_on_its_side = orientation == ExifOrientationMode::RespectExifOrientation
            && own != (decoder.OrientedPixelWidth()?, decoder.OrientedPixelHeight()?);
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(width)?;
        transform.SetScaledHeight(height)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Straight,
                &transform,
                orientation,
                colors,
            )?
            .join()?;
        let bgra = pixels.DetachPixelData()?.to_vec();
        let (width, height) = if is_on_its_side {
            (height, width)
        } else {
            (width, height)
        };
        Ok(Pixels { width, height, bgra })
    };
    std::thread::scope(|scope| scope.spawn(decode).join().unwrap_or_else(|_| Err(E_FAIL.into())))
}

#[cfg(test)]
pub(super) mod testing {
    /// A Photoshop document of 40 x 20 pixels of one color, a channel at a time, and no small JPEG.
    pub(crate) fn document() -> Vec<u8> {
        let mut document = b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\0\x14\0\0\0\x28\0\x08\0\x03".to_vec();
        document.extend([0; 4 + 4 + 4 + 2]);
        document.extend([200_u8, 100, 50].iter().flat_map(|color| [*color; 800]));
        document
    }
}

#[cfg(test)]
mod tests {
    use super::testing::document;
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use crate::postscript::file::testing::{in_parts, with_metadata};

    /// A JPEG of 16 x 8 pixels, all of one gray, in base64.
    const JPEG: &str = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDABALDA4MChAODQ4SERATGCgaGBYWGDEjJR0oOjM9PDkzODdASFxOQERXRTc4\
        UG1RV19iZ2hnPk1xeXBkeFxlZ2P/wAALCAAIABABAREA/8QAFQABAQAAAAAAAAAAAAAAAAAAAAX/xAAUEAEAAAAAAAAAAAAAAAAAAAAA/9oACAEB\
        AAA/AJg//9k=";

    /// A TIFF of `width` x `height` pixels, all `color`.
    fn tiff(width: u16, height: u16, color: [u8; 3]) -> Vec<u8> {
        let pixels = color.repeat(usize::from(width) * usize::from(height));
        let count = u32::try_from(pixels.len()).expect("it is small");
        // Its fields: which, of what type (3 is a short, 4 a long), how many, and the value or where it is.
        let fields: [(u16, u16, u32, u32); 9] = [
            (256, 3, 1, width.into()),
            (257, 3, 1, height.into()),
            (258, 3, 3, 122),
            (259, 3, 1, 1),
            (262, 3, 1, 2),
            (273, 4, 1, 128),
            (277, 3, 1, 3),
            (278, 3, 1, height.into()),
            (279, 4, 1, count),
        ];
        let mut file = b"II\x2a\0\x08\0\0\0\x09\0".to_vec();
        for (tag, kind, many, value) in fields {
            file.extend(tag.to_le_bytes());
            file.extend(kind.to_le_bytes());
            file.extend(many.to_le_bytes());
            file.extend(value.to_le_bytes());
        }
        file.extend([0; 4]);
        file.extend([8, 0, 8, 0, 8, 0]);
        file.extend(pixels);
        file
    }

    #[test]
    fn an_eps_drawing_shows_the_small_picture_saved_in_it() {
        let dir = Scratch::new("thumbs-eps");
        let path = dir.join("logo.eps");
        let drawing = b"%!PS-Adobe-3.0 EPSF-3.0\n";
        std::fs::write(&path, in_parts(drawing, &tiff(40, 20, [200, 100, 50]))).expect("it is written");
        let small = postscript(&path, 20).expect("it has a picture");
        assert_eq!((small.width, small.height), (20, 10));
        assert_eq!(small.bgra, [50, 100, 200, 255].repeat(200));
        // It is never made larger than it is.
        let whole = postscript(&path, 256).expect("it has a picture");
        assert_eq!((whole.width, whole.height), (40, 20));
        let of_the_drawing = Drawing::open(&path).expect("it is read").small();
        assert_eq!(of_the_drawing.map(|small| small.bgra), Some(whole.bgra));
    }

    #[test]
    fn a_photoshop_document_shows_its_layers_together_at_any_size() {
        let dir = Scratch::new("thumbs-psd");
        let path = dir.join("poster.psd");
        std::fs::write(&path, document()).expect("it is written");
        for (size, sides) in [(20, (20, 10)), (256, (40, 20))] {
            let made = photoshop(&path, size).expect("it has a picture");
            assert_eq!((made.width, made.height), sides);
            assert!(
                made.bgra
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| *pixel == [50, 100, 200, 255])
            );
        }
    }

    /// Illustrator writes one in the drawing's metadata too, which is all there is in one saved without a "Preview".
    #[test]
    fn an_eps_drawing_shows_the_small_picture_in_its_metadata() {
        let dir = Scratch::new("thumbs-eps-metadata");
        let path = dir.join("logo.eps");
        let drawing = with_metadata(JPEG);
        // A picture beside the drawing that can't be read is as good as none.
        for file in [drawing.clone(), in_parts(&drawing, b"II* and no more")] {
            std::fs::write(&path, file).expect("it is written");
            let small = postscript(&path, 256).expect("it has a picture");
            assert_eq!((small.width, small.height), (16, 8));
            assert!(small.bgra.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
        }
        std::fs::write(&path, b"%!PS-Adobe-3.0 EPSF-3.0\n").expect("it is written");
        assert!(matches!(postscript(&path, 256), Err(Error::NoPicture)));
    }

    #[test]
    fn a_pixel_made_smaller_is_the_average_of_what_it_stands_for() {
        let picture = |width, height, rgba: &[[u8; 4]]| psd::Pixels {
            own: (width, height),
            width,
            height,
            rgba: rgba.concat(),
        };
        // What can't be seen doesn't color what can.
        let half = picture(2, 1, &[[200, 100, 0, 255], [0, 0, 0, 0]]);
        let one = fitted(&half, 1);
        assert_eq!((one.width, one.height, one.bgra), (1, 1, vec![0, 100, 200, 128]));
        let same = fitted(&half, 2);
        assert_eq!((same.width, same.height), (2, 1));
        assert_eq!(same.bgra, [0, 100, 200, 255, 0, 0, 0, 0]);
        // 3 to 2: half of the one in the middle counts for each.
        let three = picture(3, 1, &[[0, 0, 0, 255], [90, 0, 0, 255], [180, 0, 0, 255]]);
        assert_eq!(fitted(&three, 2).bgra, [0, 0, 30, 255, 0, 0, 150, 255]);
        // The same for one whose colors come the other way round.
        let turned = |pixels: psd::Pixels| Pixels {
            width: pixels.width,
            height: pixels.height,
            bgra: pixels.rgba,
        };
        assert_eq!(smaller(turned(three), 2).bgra, [30, 0, 0, 255, 150, 0, 0, 255]);
        assert_eq!(smaller(turned(half), 2).bgra, [200, 100, 0, 255, 0, 0, 0, 0]);
        // A long thin one keeps a pixel of its short side.
        assert_eq!(scaled(10_000, 3, 256), (256, 1));
    }
}
