//! Pictures set as the desktop wallpaper or turned a quarter in place.

use super::super::Error;
use std::path::Path;
use windows::Win32::System::Com::IBindCtx;
use windows::core::{GUID, HSTRING};

/// Sets `path` as the desktop wallpaper.
///
/// # Errors
///
/// When Windows doesn't take it.
pub fn set_desktop_wallpaper(path: &Path) -> Result<(), Error> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };
    let wide: Vec<u16> = glint_model::paths::nul_terminated(path);
    // SAFETY: `wide` ends in a NUL and outlives the call, which only reads it for this action (the `*mut` is the
    // parameter's type).
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr().cast_mut().cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )?;
    }
    Ok(())
}

/// Turns a picture a quarter in place. A JPEG turns by its EXIF orientation, which Windows,
/// browsers and photo apps follow, so its pixels aren't encoded again (each time loses quality);
/// the others (PNG, BMP, TIFF) are lossless, and their pixels turn.
///
/// # Errors
///
/// When the picture can't be opened, decoded, turned or written back.
pub fn rotate_image(path: &Path, clockwise: bool) -> Result<(), Error> {
    use windows::Foundation::{PropertyType, PropertyValue};
    use windows::Graphics::Imaging::{
        BitmapDecoder, BitmapEncoder, BitmapPropertySet, BitmapRotation, BitmapTypedValue,
    };
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Storage::{FileAccessMode, StorageFile};

    let bytes = std::thread::scope(|scope| {
        scope
            .spawn(|| -> Result<Vec<u8>, Error> {
                glint_win::com::mta();
                let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
                let in_stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
                let decoder = BitmapDecoder::CreateAsync(&in_stream)?.join()?;
                let out_stream = InMemoryRandomAccessStream::new()?;
                let encoder = BitmapEncoder::CreateForTranscodingAsync(&out_stream, &decoder)?.join()?;
                if decoder.DecoderInformation()?.CodecId()? == BitmapDecoder::JpegDecoderId()? {
                    let next = turn(orientation(path), clockwise);
                    let turned = BitmapPropertySet::new()?;
                    turned.Insert(
                        &HSTRING::from("System.Photo.Orientation"),
                        &BitmapTypedValue::Create(&PropertyValue::CreateUInt16(next)?, PropertyType::UInt16)?,
                    )?;
                    encoder.BitmapProperties()?.SetPropertiesAsync(&turned)?.join()?;
                } else {
                    encoder.BitmapTransform()?.SetRotation(if clockwise {
                        BitmapRotation::Clockwise90Degrees
                    } else {
                        BitmapRotation::Clockwise270Degrees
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
            })
            .join()
            .map_err(|_| Error::RotationPanicked)
    })??;
    Ok(crate::replace_contents(path, &bytes)?)
}

/// A photo's EXIF orientation, as Windows' property system reads it: 1 (as taken) when it has none.
fn orientation(path: &Path) -> u16 {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::UI::Shell::PropertiesSystem::{GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName};
    const PKEY_PHOTO_ORIENTATION: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x14b81da1_0135_4d31_96d9_6cbfc9671a99),
        pid: 274,
    };
    // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns; this runs on
    // `rotate_image`'s thread, where COM is initialized (elsewhere the call fails).
    unsafe {
        SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(
            &HSTRING::from(path.as_os_str()),
            None::<&IBindCtx>,
            GPS_DEFAULT,
        )
    }
    // SAFETY: `store` is the live interface just made, on this thread, and the key is a constant.
    .and_then(|store| unsafe { store.GetValue(&PKEY_PHOTO_ORIENTATION) })
    .and_then(|value| u16::try_from(&value))
    .unwrap_or(1)
}

/// An EXIF orientation (1–4 turned, 5–8 mirrored and turned) after another quarter turn.
pub(in crate::shell) fn turn(orientation: u16, clockwise: bool) -> u16 {
    const CLOCKWISE: [u16; 8] = [6, 7, 8, 5, 2, 3, 4, 1];
    const BACK: [u16; 8] = [8, 5, 6, 7, 4, 1, 2, 3];
    let from = if (1..=8).contains(&orientation) { orientation } else { 1 };
    (if clockwise { CLOCKWISE } else { BACK })[from as usize - 1]
}
