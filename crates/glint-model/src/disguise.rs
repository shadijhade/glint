//! Programs whose name makes them look like something else: `invoice.pdf.exe`, which reads "invoice.pdf" wherever Windows
//! hides endings, and names with a hidden character that turns the letters after it around, so that `gpj.exe` is drawn as
//! `exe.jpg`.

use crate::paths::split_extension;

/// The endings of what Windows runs when it is opened. `js` and `ps1` aren't among them: an editor or Notepad opens those.
const RUNS: [&str; 14] = [
    "exe", "com", "scr", "pif", "bat", "cmd", "vbs", "vbe", "jse", "wsf", "wsh", "hta", "msi", "cpl",
];

/// The endings of what is opened without a second thought.
const HARMLESS: [&str; 28] = [
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "rtf", "odt", "txt", "jpg", "jpeg", "png", "gif", "bmp",
    "webp", "heic", "mp4", "mov", "avi", "mkv", "mp3", "wav", "m4a", "zip", "rar", "7z", "html",
];

/// The character after which every letter is drawn from right to left, whatever its language.
pub(crate) const TURNS: char = '\u{202E}';

/// What a program looks like, and what it is ([`disguise`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Disguise {
    /// The ending that its name seems to have, without the dot: `pdf`.
    pub looks: &'static str,
    /// The ending it has: `exe`.
    pub ending: &'static str,
}

/// `name` as it is drawn when a character in it turns the letters after it around.
fn turned(name: &str) -> Option<String> {
    let (before, after) = name.split_once(TURNS)?;
    Some(before.chars().chain(after.chars().rev()).collect())
}

/// What the name of a file hides, if it is a program and looks like a document, a picture, a video, a song or an archive.
#[must_use]
pub fn disguise(name: &str) -> Option<Disguise> {
    let one_of = |endings: &'static [&'static str], name: &str| {
        let (_, ending) = split_extension(name, false);
        endings.iter().copied().find(|known| ending.eq_ignore_ascii_case(known))
    };
    let ending = one_of(&RUNS, name)?;
    let looks = match turned(name) {
        Some(turned) => one_of(&HARMLESS, &turned),
        // Blanks can push the ending out of sight.
        None => one_of(&HARMLESS, split_extension(name, false).0.trim_end()),
    };
    Some(Disguise { looks: looks?, ending })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_looks_like_a_document_or_a_picture_is_seen_through() {
        for (name, looks, ending) in [
            ("invoice.pdf.exe", "pdf", "exe"),
            ("Holiday.JPG.Scr", "jpg", "scr"),
            ("invoice.pdf                    .exe", "pdf", "exe"),
            ("holiday\u{202E}gpj.exe", "jpg", "exe"),
            ("فاتورة.pdf.exe", "pdf", "exe"),
            ("backup.tar.zip.msi", "zip", "msi"),
        ] {
            assert_eq!(disguise(name), Some(Disguise { looks, ending }), "{name}");
        }
    }

    #[test]
    fn a_name_that_hides_nothing_is_left_alone() {
        for name in [
            "Setup.exe",
            "node-v20.11.0-x64.msi",
            "invoice.pdf",
            "invoice.exe.pdf",
            "report.pdf.lnk",
            "jquery.min.js",
            "archive.tar.gz",
            "pdf.exe",
            ".pdf",
            "صورة\u{200F}.exe",
            "\u{202E}txt",
            "",
        ] {
            assert_eq!(disguise(name), None, "{name}");
        }
    }
}
