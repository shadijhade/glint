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

/// `picture` with its long side at most `size`: each pixel is the average of those it stands for, as opaque as they are.
fn fitted(picture: &psd::Pixels, size: u32) -> Pixels {
    let (width, height) = scaled(picture.width, picture.height, size);
    let [from_wide, from_high, wide, high] =
        [picture.width, picture.height, width, height].map(|side| usize::try_from(side).unwrap_or(usize::MAX));
    let (pixels, _) = picture.rgba.as_chunks::<4>();
    let rows: Vec<&[[u8; 4]]> = pixels.chunks(from_wide.max(1)).collect();
    // The pixels a new one stands for, along one side.
    let span = |at: usize, from: usize, to: usize| (at * from / to)..((at + 1) * from).div_ceil(to);
    let mut bgra = Vec::with_capacity(wide * high * 4);
    for y in 0..high {
        let rows = rows.get(span(y, from_high, high)).unwrap_or_default();
        for x in 0..wide {
            let (mut sums, mut opaque, mut count) = ([0_u64; 3], 0_u64, 0_u64);
            for [r, g, b, a] in rows
                .iter()
                .flat_map(|row| row.get(span(x, from_wide, wide)).unwrap_or_default())
            {
                let alpha = u64::from(*a);
                for (sum, color) in sums.iter_mut().zip([b, g, r]) {
                    *sum += u64::from(*color) * alpha;
                }
                opaque += alpha;
                count += 1;
            }
            bgra.extend(sums.map(|sum| psd::mean(sum, opaque.max(1))));
            bgra.push(psd::mean(opaque, count.max(1)));
        }
    }
    Pixels { width, height, bgra }
}

/// The sides of a picture made to fit in `size`. One that fits already stays as it is.
fn scaled(width: u32, height: u32, size: u32) -> (u32, u32) {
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
enum Kind {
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
        let (width, height) = scaled(decoder.PixelWidth()?, decoder.PixelHeight()?, size);
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(width)?;
        transform.SetScaledHeight(height)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Straight,
                &transform,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?;
        let bgra = pixels.DetachPixelData()?.to_vec();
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
        // 3 to 2: the one in the middle counts for both.
        let three = picture(3, 1, &[[0, 0, 0, 255], [100, 0, 0, 255], [200, 0, 0, 255]]);
        assert_eq!(fitted(&three, 2).bgra, [0, 0, 50, 255, 0, 0, 150, 255]);
        // A long thin one keeps a pixel of its short side.
        assert_eq!(scaled(10_000, 3, 256), (256, 1));
    }
}
