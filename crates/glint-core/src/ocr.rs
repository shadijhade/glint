//! Text in pictures, read by Windows' own OCR (Windows.Media.Ocr, in the languages of the user's profile
//! that have it): Copy text in a picture's preview, and Text's Images too option for Documents search,
//! read in its workers (doctext.rs). On a thread of the multithreaded apartment, where its async calls
//! are waited for, as thumbs.rs reads PDFs.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::said;
use crate::shell::WindowsError;
use glint_model::english;
use glint_model::num::saturating_u32;
use glint_model::paths::into_text;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::E_FAIL;
use windows::core::HSTRING;

/// Why the text in a picture couldn't be read, said in the interface's language with Windows' words in it as Windows
/// gives them.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No OCR language is installed for the user's profile.
    #[error(
        "{}",
        said(english!("Windows has no OCR language installed: Settings → Time & language → Language & region adds one with a language"), &[])
    )]
    NoLanguage,
    /// Windows' OCR engine couldn't read the picture.
    #[error("{}", said(english!("Windows couldn't read this picture: {error}"), &[("error", &.0.to_string())]))]
    Unreadable(WindowsError),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// The pictures OCR reads: what Windows decodes (WebP, HEIC and AVIF with Microsoft's extensions for them).
pub const PICTURES: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "jfif", "bmp", "gif", "tif", "tiff", "webp", "heic", "heif", "avif", "jxr",
];

/// The lines of text in a picture, as Windows reads them (turned as its EXIF says, made smaller first if
/// it's bigger than OCR takes).
///
/// # Errors
///
/// When the picture can't be opened or decoded, or Windows' OCR can't read it.
pub fn lines(path: &Path) -> Result<Vec<String>, Error> {
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode,
    };
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};
    let path = HSTRING::from(path);
    let read = std::thread::scope(|scope| {
        scope
            .spawn(|| -> windows::core::Result<Option<Vec<String>>> {
                glint_win::com::mta();
                let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else {
                    return Ok(None);
                };
                let file = StorageFile::GetFileFromPathAsync(&path)?.join()?;
                let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
                let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
                let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
                let largest = OcrEngine::MaxImageDimension()?.max(1);
                let transform = BitmapTransform::new()?;
                if width.max(height) > largest {
                    let scale = f64::from(largest) / f64::from(width.max(height));
                    transform.SetScaledWidth(saturating_u32(f64::from(width) * scale).max(1))?;
                    transform.SetScaledHeight(saturating_u32(f64::from(height) * scale).max(1))?;
                }
                let bitmap = decoder
                    .GetSoftwareBitmapTransformedAsync(
                        BitmapPixelFormat::Bgra8,
                        BitmapAlphaMode::Premultiplied,
                        &transform,
                        ExifOrientationMode::RespectExifOrientation,
                        ColorManagementMode::DoNotColorManage,
                    )?
                    .join()?;
                let result = engine.RecognizeAsync(&bitmap)?.join()?;
                Ok(Some(
                    result
                        .Lines()?
                        .into_iter()
                        .filter_map(|line| line.Text().ok())
                        .map(|text| into_text(text.to_os_string()))
                        .filter(|text| !text.trim().is_empty())
                        .collect(),
                ))
            })
            .join()
            .unwrap_or_else(|_| Err(E_FAIL.into()))
    });
    match read {
        Ok(Some(lines)) => Ok(lines),
        Ok(None) => Err(Error::NoLanguage),
        Err(e) => Err(Error::Unreadable(e.into())),
    }
}

/// A picture's text, a line each, for Copy text.
///
/// # Errors
///
/// Any error from [`lines`], or from the task that runs it.
pub async fn ocr_text(path: PathBuf) -> Result<Vec<String>, Error> {
    spawn_blocking(move || lines(&path)).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG with text drawn on it by Windows (GDI+ through PowerShell), read back. Skipped where
    /// Windows has no OCR language.
    #[test]
    fn reads_text_windows_draws() {
        let dir = std::env::temp_dir().join(format!("glint-ocr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("text.png");
        let script = format!(
            "Add-Type -AssemblyName System.Drawing; $b = New-Object System.Drawing.Bitmap 900, 220; $g = [System.Drawing.Graphics]::FromImage($b); $g.Clear([System.Drawing.Color]::White); \
             $g.DrawString('Glint reads pictures', (New-Object System.Drawing.Font 'Segoe UI', 40), [System.Drawing.Brushes]::Black, 20, 20); \
             $g.DrawString('Invoice 2026-10-24', (New-Object System.Drawing.Font 'Segoe UI', 40), [System.Drawing.Brushes]::Black, 20, 110); $b.Save('{}')",
            png.display()
        );
        let made = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        match lines(&png) {
            Ok(lines) => assert_eq!(lines, ["Glint reads pictures", "Invoice 2026-10-24"]),
            Err(e @ Error::NoLanguage) => eprintln!("skipped: {e}"),
            Err(e) => panic!("{e}"),
        }
        assert!(lines(&dir.join("missing.png")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Why a picture's text couldn't be read is said in the interface's language; Windows' words go in as Windows
    /// gives them.
    #[test]
    fn why_a_pictures_text_was_not_read_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let unreadable = || {
            Error::Unreadable(WindowsError {
                code: E_FAIL,
                message: "Unspecified error".into(),
            })
        };
        let said = speaking(Language::Pseudo, || {
            [Error::NoLanguage, unreadable()].map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[1].contains("Unspecified error"), "{}", said[1]);
        // Windows 11's page is "Language & region", not "Language".
        let no_language = speaking(Language::En, || Error::NoLanguage.to_string());
        assert!(
            no_language.contains("Time & language → Language & region"),
            "{no_language}"
        );
    }
}
