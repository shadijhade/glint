//! Pictures set as the desktop wallpaper or turned a quarter in place.

use super::super::{Error, QuarterTurn};
use glint_win::shell::{Properties, PropertyKey};
use std::path::Path;
use windows::core::HSTRING;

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
    use windows::Graphics::Imaging::{
        BitmapDecoder, BitmapEncoder, BitmapPropertySet, BitmapRotation, BitmapTypedValue,
    };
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
