//! A file's name without its extension, as lists show it where Settings say so.

use crate::disguise::TURNS;
use crate::entries::FileEntry;
use crate::file_types::{is_known_extension, is_known_type};
use crate::paths::split_extension;

/// The name of `entry` without its extension, or all of it where the rest alone would mislead: for a type that nobody
/// knows, neither Glint nor `has_type` ("Version 1.2" has no extension), and where the rest reads as a file of another
/// type, as "invoice.pdf" would of `invoice.pdf.exe`.
#[must_use]
pub fn without_extension(entry: &FileEntry, has_type: impl Fn(&str) -> bool) -> &str {
    let whole = entry.name.as_str();
    let (rest, extension) = split_extension(whole, entry.dir);
    // A character can turn the letters after it around, and blanks can push the extension out of sight.
    if extension.is_empty() || rest.trim().is_empty() || whole.contains(TURNS) {
        return whole;
    }
    let ending = split_extension(rest.trim_end(), false).1.to_lowercase();
    let misleads = !ending.is_empty() && (is_known_extension(&ending) || has_type(&ending));
    if misleads || !(is_known_type(entry) || has_type(entry.ext())) {
        return whole;
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::entry;

    fn shown(name: &str) -> String {
        without_extension(&entry(name), |extension| extension == "dwg").to_owned()
    }

    #[test]
    fn a_name_is_shown_without_the_extension_of_a_known_type() {
        for (name, rest) in [
            ("report.pdf", "report"),
            ("IMG_0042.JPG", "IMG_0042"),
            ("Setup.exe", "Setup"),
            ("Report 1.2.docx", "Report 1.2"),
            ("jquery.min.js", "jquery.min"),
            ("README.md", "README"),
            ("backup.tar.gz", "backup"),
            ("تقرير.docx", "تقرير"),
            // One that only Windows knows.
            ("plan.DWG", "plan"),
        ] {
            assert_eq!(shown(name), rest);
        }
    }

    #[test]
    fn a_name_that_would_mislead_without_its_extension_is_shown_whole() {
        for name in [
            "Version 1.2",
            "model.xyz",
            ".gitignore",
            "LICENSE",
            "invoice.pdf.exe",
            "invoice.PDF                    .exe",
            "holiday\u{202E}gpj.exe",
            "report.pdf.lnk",
            "plan.dwg.scr",
            " .txt",
            "pictures.png/",
            "",
        ] {
            assert_eq!(shown(name), name.trim_end_matches('/'), "{name:?}");
        }
    }
}
