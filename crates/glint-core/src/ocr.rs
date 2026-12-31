//! Text in pictures, read by Windows' own OCR (Windows.Media.Ocr, in the languages of the user's profile
//! that have it): Copy text in a picture's preview, the pages of a scanned PDF, and Text's Images too option for
//! Documents search, read in its workers (doctext.rs). On a thread of the multithreaded apartment, where its async
//! calls are waited for, as thumbs.rs reads PDFs.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::shell::WindowsError;
use crate::{avif, metafile, said};
use glint_model::english;
use glint_model::num::saturating_u32;
use glint_model::page_text::{Glyph, PageText, Vector};
use glint_model::paths::into_text;
use std::path::{Path, PathBuf};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode,
    SoftwareBitmap,
};
use windows::Media::Ocr::{OcrEngine, OcrResult};
use windows::Storage::Streams::DataWriter;
use windows::Storage::{FileAccessMode, StorageFile};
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

/// The pictures OCR reads: what Windows decodes (WebP and HEIC with Microsoft's extensions for them), and AVIF, which is
/// read here.
pub const PICTURES: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "jfif", "bmp", "gif", "tif", "tiff", "webp", "heic", "heif", "avif", "jxr",
];

/// The longest side of a picture that every version of Windows reads. Newer ones take larger pictures.
pub const LONGEST_SIDE: u32 = 2600;

/// The text in a picture, as Windows reads it, and where it is (turned as its EXIF says, made smaller first if
/// it's bigger than OCR takes).
///
/// # Errors
///
/// When the picture can't be opened or decoded, or Windows' OCR can't read it.
pub fn page(path: &Path) -> Result<PageText, Error> {
    recognize(|longest_side| by_glint(path, longest_side).unwrap_or_else(|| by_codecs(path, longest_side)))
}

/// The picture at `path` as Windows' codecs read it, its long side at most `longest_side`.
///
/// # Errors
///
/// When they can't.
fn by_codecs(path: &Path, longest_side: u32) -> windows::core::Result<SoftwareBitmap> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    let transform = BitmapTransform::new()?;
    if width.max(height) > longest_side {
        let scale = f64::from(longest_side) / f64::from(width.max(height));
        transform.SetScaledWidth(saturating_u32(f64::from(width) * scale).max(1))?;
        transform.SetScaledHeight(saturating_u32(f64::from(height) * scale).max(1))?;
    }
    decoder
        .GetSoftwareBitmapTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()
}

/// The picture at `path`, its long side at most `longest_side`, where it is an AVIF or a metafile. None where it is
/// neither, or can't be read.
fn by_glint(path: &Path, longest_side: u32) -> Option<windows::core::Result<SoftwareBitmap>> {
    let picture = avif::fitted(path, longest_side).or_else(|| metafile::fitted(path, longest_side)?.ok())?;
    Some(bitmap(&picture.bgra, picture.width, picture.height))
}

/// `bgra` as Windows takes a picture: the four bytes of each of its `width` by `height` pixels.
///
/// # Errors
///
/// When Windows has no memory for it, or it isn't as many bytes as that.
fn bitmap(bgra: &[u8], width: u32, height: u32) -> windows::core::Result<SoftwareBitmap> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bgra)?;
    let pixels = writer.DetachBuffer()?;
    let [width, height] = [width, height].map(|side| i32::try_from(side).unwrap_or(i32::MAX));
    SoftwareBitmap::CreateCopyFromBuffer(&pixels, BitmapPixelFormat::Bgra8, width, height)
}

/// The lines of [`page`].
///
/// # Errors
///
/// Any error from [`page`].
pub fn lines(path: &Path) -> Result<Vec<String>, Error> {
    Ok(page(path)?.as_str().lines().map(str::to_owned).collect())
}

/// The text in a picture of `width` by `height` pixels, and where it is. `bgra` has the four bytes of each pixel, row
/// after row from the top, and no side is over [`LONGEST_SIDE`].
///
/// # Errors
///
/// When Windows' OCR can't read it.
pub fn text_in(bgra: &[u8], width: u32, height: u32) -> Result<PageText, Error> {
    recognize(|_| bitmap(bgra, width, height))
}

/// Has Windows read `picture`, which is told how long its sides may be, on a thread of the multithreaded apartment.
///
/// # Errors
///
/// When Windows has no language to read it in, `picture` fails, or Windows can't read it.
fn recognize(picture: impl FnOnce(u32) -> windows::core::Result<SoftwareBitmap> + Send) -> Result<PageText, Error> {
    let read = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                glint_win::com::mta();
                let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() else {
                    return Ok(None);
                };
                let picture = picture(OcrEngine::MaxImageDimension()?.max(1))?;
                let read = engine.RecognizeAsync(&picture)?.join()?;
                let size = Vector::new(picture.PixelWidth()?.into(), picture.PixelHeight()?.into());
                text_of(&read, size).map(Some)
            })
            .join()
            .unwrap_or_else(|_| Err(E_FAIL.into()))
    });
    match read {
        Ok(Some(text)) => Ok(text),
        Ok(None) => Err(Error::NoLanguage),
        Err(e) => Err(Error::Unreadable(e.into())),
    }
}

/// The text that Windows has `read` in a picture of this size, and where it is.
///
/// # Errors
///
/// When Windows doesn't say.
fn text_of(read: &OcrResult, size: Vector) -> windows::core::Result<PageText> {
    // For text that stands at an angle, the words' boxes are those of the picture turned back about its middle.
    let angle = read.TextAngle().and_then(|angle| angle.Value()).unwrap_or(0.);
    let (sin, cos) = angle.to_radians().sin_cos();
    let (along, down, middle) = (Vector::new(cos, sin), Vector::new(-sin, cos), size * 0.5);
    let mut lines = Vec::new();
    for line in read.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            let place = word.BoundingRect()?;
            let corner = Vector::new(place.X.into(), place.Y.into()) - middle;
            let at = middle + along * corner.x + down * corner.y;
            let text = into_text(word.Text()?.to_os_string());
            words.push(Glyph::word(text, at, along, place.Width.into(), place.Height.into()));
        }
        lines.push(words);
    }
    Ok(PageText::read(lines, size))
}

/// [`page`], for Copy text.
///
/// # Errors
///
/// Any error from [`page`], or from the task that runs it.
pub async fn ocr_text(path: PathBuf) -> Result<PageText, Error> {
    spawn_blocking(move || page(&path)).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of 900 by 320 pixels, which Windows draws (GDI+ through PowerShell).
    struct Drawn(PathBuf);

    impl Drawn {
        /// What the PowerShell lines `draw` draw on white, where `Say` writes words at a place in letters 50 high. None
        /// where that fails.
        fn new(name: &str, draw: &str) -> Option<Self> {
            let dir = std::env::temp_dir().join(format!("glint-ocr-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let png = Self(dir.join("text.png"));
            let script = format!(
                "Add-Type -AssemblyName System.Drawing; $b = New-Object System.Drawing.Bitmap 900, 320; \
                 $g = [System.Drawing.Graphics]::FromImage($b); $g.Clear([System.Drawing.Color]::White); \
                 $f = New-Object System.Drawing.Font 'Segoe UI', 40; \
                 function Say($words, $x, $y) {{ $g.DrawString($words, $f, [System.Drawing.Brushes]::Black, $x, $y) }}; \
                 {draw}; $b.Save('{}')",
                png.0.display()
            );
            let made = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .status();
            made.is_ok_and(|status| status.success()).then_some(png)
        }

        /// The four bytes of each of its pixels, and its width and height.
        fn pixels(&self) -> (Vec<u8>, u32, u32) {
            let file = std::io::BufReader::new(std::fs::File::open(&self.0).unwrap());
            let mut png = png::Decoder::new(file).read_info().unwrap();
            let mut pixels = vec![0; png.output_buffer_size().unwrap()];
            let frame = png.next_frame(&mut pixels).unwrap();
            assert_eq!(frame.color_type, png::ColorType::Rgba);
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            (pixels, frame.width, frame.height)
        }
    }

    impl Drop for Drawn {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    /// What was read, or None where Windows has no language to read it in.
    fn read<T>(read: Result<T, Error>) -> Option<T> {
        match read {
            Ok(text) => Some(text),
            Err(e @ Error::NoLanguage) => {
                eprintln!("skipped: {e}");
                None
            }
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn reads_text_windows_draws() {
        let words = "Say 'Glint reads pictures' 20 20; Say 'Invoice 2026-10-24' 20 110";
        let Some(drawn) = Drawn::new("straight", words) else {
            return;
        };
        assert!(lines(&drawn.0.with_file_name("missing.png")).is_err());
        let Some(lines) = read(lines(&drawn.0)) else {
            return;
        };
        assert_eq!(lines, ["Glint reads pictures", "Invoice 2026-10-24"]);
        // The pixels alone say the same.
        let (bgra, width, height) = drawn.pixels();
        let text = text_in(&bgra, width, height).unwrap();
        assert_eq!(text.as_str().lines().collect::<Vec<_>>(), lines);
    }

    /// An AVIF has the same words where Windows has no codec for it.
    #[test]
    fn reads_the_text_in_an_avif_without_windows_codec() {
        let folder = crate::testing::Scratch::new("ocr-avif");
        let path = folder.path().join("words.avif");
        std::fs::write(&path, avif::testing::WORDS).unwrap();
        let by_glint = recognize(|longest_side| by_glint(&path, longest_side).expect("Glint reads it"));
        let Some(text) = read(by_glint) else {
            return;
        };
        assert_eq!(text.as_str(), "Glint reads AVIF");
        assert_eq!(lines(&path).unwrap(), ["Glint reads AVIF"]);
    }

    /// Where the words are said to be is where their letters are, also in a picture that was scanned at an angle.
    #[test]
    fn the_words_places_are_where_their_letters_are() {
        for turn in [0, 9, -9] {
            let words = format!(
                "$g.TranslateTransform(450, 160); $g.RotateTransform({turn}); Say 'Glint reads' -300 -90; Say 'pictures' 20 0"
            );
            let Some(drawn) = Drawn::new(&format!("turned{turn}"), &words) else {
                return;
            };
            let (bgra, width, height) = drawn.pixels();
            let Some(text) = read(text_in(&bgra, width, height)) else {
                return;
            };
            assert_eq!(text.as_str(), "Glint reads\npictures", "turned by {turn}");
            let words = ["Glint", "reads", "pictures"].map(|word| {
                let at = text.as_str().find(word).unwrap();
                at..at + word.len()
            });
            let [wide, high] = [width, height].map(glint_model::num::nearest_f32);
            let areas: Vec<_> = text
                .areas_of(words)
                .flatten()
                .map(|area| area.on_page(wide, high))
                .collect();
            let pixels = bgra.as_chunks::<4>().0.iter().zip(0_u32..);
            let dark = pixels.filter(|(pixel, _)| pixel[0] < 128).map(|(_, n)| {
                let [x, y] = [n % width, n / width].map(glint_model::num::nearest_f32);
                let is_in = |&[left, top, right, bottom]: &[f32; 4]| {
                    (left - 3.0..right + 3.0).contains(&x) && (top - 3.0..bottom + 3.0).contains(&y)
                };
                areas.iter().any(is_in)
            });
            let (covered, missed): (Vec<_>, Vec<_>) = dark.partition(|is_covered| *is_covered);
            assert!(
                covered.len() > 3000 && missed.len() * 50 < covered.len(),
                "turned by {turn}: {} of the letters' pixels are in {areas:?} and {} are not",
                covered.len(),
                missed.len()
            );
        }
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
