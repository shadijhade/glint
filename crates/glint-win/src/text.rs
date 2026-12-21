//! Text as Windows takes it, UTF-16 ending in a zero, and as Windows gives it.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// The length from which a path gets the `\\?\` prefix: `MAX_PATH` (260) less room for an 8.3 name, the most a
/// folder's path may have without it.
const LONG_PATH: usize = 248;

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const DOT: u16 = b'.' as u16;
const SPACE: u16 = b' ' as u16;

/// `text` as UTF-16 ending in a zero, every unit kept: a name may hold an unpaired surrogate, which a `String` can't.
#[must_use]
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

/// `path` as [`wide`] gives it, with the `\\?\` prefix (`\\?\UNC\` for a share) when it is long or a name in it ends
/// in a dot or a space. This process isn't long-path aware, so Windows' calls take a path past `MAX_PATH` only with the
/// prefix, and without it they drop those dots and spaces and act on another item. Such a path is cleaned up first
/// (separators, `.` and `..`), as Windows cleans up any other, but its names keep the dots and spaces at their end. A
/// device path (`\\.\`) keeps its own prefix.
#[must_use]
pub fn wide_path(path: &Path) -> Vec<u16> {
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    if units.len() < LONG_PATH || !path.is_relative() {
        return prefixed(units);
    }
    // Windows never reads a prefixed path against the current folder, so a long relative path is made absolute first.
    // One that can't be keeps no prefix, and fails as any long path without it does.
    match std::path::absolute(path) {
        Ok(absolute) => prefixed(absolute.as_os_str().encode_wide().collect()),
        Err(_) => units.into_iter().chain(Some(0)).collect(),
    }
}

/// A path's `units` ending in a zero, with the `\\?\` prefix when they are long, or a name in them ends in a dot
/// or a space, and they have no prefix of their own. A long path given here is absolute.
fn prefixed(units: Vec<u16>) -> Vec<u16> {
    let has_prefix = starts_with(&units, r"\\?\") || starts_with(&units, r"\\.\");
    let mut wide: Vec<u16> = if has_prefix || (units.len() < LONG_PATH && !has_loose_ending(&units)) {
        units
    } else {
        // Windows doesn't clean up a path with the prefix. `GetFullPathNameW` would, but it drops the dots and spaces
        // that end a name, which the prefix is there to keep.
        let units = cleaned(&units);
        if starts_with(&units, r"\\") {
            r"\\?\UNC".encode_utf16().chain(units.into_iter().skip(1)).collect()
        } else {
            r"\\?\".encode_utf16().chain(units).collect()
        }
    };
    wide.push(0);
    wide
}

/// Whether a name in the absolute path of `units` ends in a dot or a space. `false` for a path that isn't absolute, or
/// that has the `\\?\` or `\\.\` prefix.
fn has_loose_ending(units: &[u16]) -> bool {
    let absolute = match units {
        [first, second, ..] if is_separator(*first) && is_separator(*second) => true,
        [_, colon, separator, ..] => *colon == u16::from(b':') && is_separator(*separator),
        _ => false,
    };
    absolute
        && !starts_with(units, r"\\?\")
        && !starts_with(units, r"\\.\")
        && units
            .get(root_length(units)..)
            .unwrap_or_default()
            .split(|&unit| is_separator(unit))
            .any(|name| !matches!(name, [DOT] | [DOT, DOT]) && matches!(name.last(), Some(&(DOT | SPACE))))
}

/// `path` for a call that takes a path as it is, such as the standard library's: with the `\\?\` prefix when a name in
/// it ends in a dot or a space, which Windows would drop.
#[must_use]
pub fn exact_path(path: &Path) -> Cow<'_, Path> {
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    if !has_loose_ending(&units) {
        return Cow::Borrowed(path);
    }
    let wide = prefixed(units);
    Cow::Owned(PathBuf::from(from_wide(until_zero(&wide))))
}

/// `path` made absolute as [`std::path::absolute`] makes it, but its names keep the dots and spaces at their end.
///
/// # Errors
///
/// When the absolute path can't be made, as when `path` is empty.
pub fn absolute(path: &Path) -> io::Result<PathBuf> {
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    if has_loose_ending(&units) {
        Ok(PathBuf::from(from_wide(&cleaned(&units))))
    } else {
        std::path::absolute(path)
    }
}

/// Whether Windows, given `path` without the `\\?\` prefix, looks for another item: it drops the dots and spaces that
/// end the path, and a dot that ends the name of a folder in it. The shell takes no path with the prefix, so it can't be
/// given such a path.
#[must_use]
pub fn is_misread(path: &Path) -> bool {
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    has_loose_ending(&units)
        && std::path::absolute(path).map_or(true, |read| !read.as_os_str().encode_wide().eq(cleaned(&units)))
}

/// `units` as an `OsString`, every unit kept, as `OsString::from_wide` gives it but faster for the names Windows lists.
/// Nearly every name is ASCII, and its units are its bytes, which are copied as they are without decoding each unit
/// as a character. Other text is decoded by `String::from_utf16`, which is faster than `OsString::from_wide`, and only
/// text with an unpaired surrogate is read unit by unit.
#[must_use]
pub fn from_wide(units: &[u16]) -> OsString {
    if units.iter().all(|&unit| unit < 0x80) {
        // `unit < 0x80` above, so the low byte is all of it.
        let bytes: Vec<u8> = units.iter().map(|&unit| unit.to_le_bytes()[0]).collect();
        // SAFETY: every byte is below 0x80, so the bytes are valid UTF-8.
        OsString::from(unsafe { String::from_utf8_unchecked(bytes) })
    } else {
        String::from_utf16(units).map_or_else(|_| OsString::from_wide(units), OsString::from)
    }
}

/// The units of `buffer` before its first zero, or all of them when it has none.
pub(crate) fn until_zero(buffer: &[u16]) -> &[u16] {
    buffer.split(|&unit| unit == 0).next().unwrap_or_default()
}

/// A path's `units` with `/` as `\`, no `.` component, and each `..` taking off the component before it, never past
/// the drive or the share, as Windows cleans up a path without the `\\?\` prefix. Every other component stays as
/// written, with the dots and spaces at its end, which Windows' own clean-up drops.
fn cleaned(units: &[u16]) -> Vec<u16> {
    let (root, rest) = units.split_at(root_length(units));
    let mut names: Vec<&[u16]> = Vec::new();
    for name in rest.split(|&unit| is_separator(unit)) {
        match name {
            [] | [DOT] => {}
            [DOT, DOT] => {
                names.pop();
            }
            name => names.push(name),
        }
    }
    let mut out: Vec<u16> = root
        .iter()
        .map(|&unit| if unit == SLASH { BACKSLASH } else { unit })
        .collect();
    out.extend(names.join(&BACKSLASH));
    if !names.is_empty() && rest.last().is_some_and(|&unit| is_separator(unit)) {
        out.push(BACKSLASH);
    }
    out
}

/// How many of an absolute path's `units` are its root, which `..` doesn't go past: a share's `\\server\share\`, or a
/// drive's `C:\`.
fn root_length(units: &[u16]) -> usize {
    if let [first, second, ..] = units
        && is_separator(*first)
        && is_separator(*second)
    {
        // Through the separator after the share, or the whole path when nothing follows the share.
        return units
            .iter()
            .enumerate()
            .skip(2)
            .filter(|&(_, &unit)| is_separator(unit))
            .nth(1)
            .map_or(units.len(), |(at, _)| at + 1);
    }
    units.len().min(3)
}

/// Whether `unit` separates a path's components, as `\` and `/` both do in a path without the `\\?\` prefix.
fn is_separator(unit: u16) -> bool {
    unit == BACKSLASH || unit == SLASH
}

/// Whether `units` start with the UTF-16 of `prefix`.
fn starts_with(units: &[u16], prefix: &str) -> bool {
    prefix
        .encode_utf16()
        .enumerate()
        .all(|(i, unit)| units.get(i) == Some(&unit))
}

/// Copies `text` into `buffer` as UTF-16 ending in a zero, cut short to fit, but never between the two halves of a
/// character. An empty buffer is left as it is.
pub(crate) fn fill(buffer: &mut [u16], text: &str) {
    let Some(room) = buffer.len().checked_sub(1) else {
        return;
    };
    let mut length = 0;
    for character in text.chars() {
        let end = length + character.len_utf16();
        if end > room {
            break;
        }
        character.encode_utf16(&mut buffer[length..end]);
        length = end;
    }
    buffer[length] = 0;
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use std::time::Instant;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn names_from_units_keep_every_unit() {
        let samples = [
            "",
            "a",
            "Report_2026.PDF",
            ".gitignore",
            "a b (2).txt",
            "é",
            "日本語.txt",
            "\u{1F600} x",
            "mixed é ascii",
        ];
        for sample in samples {
            assert_eq!(from_wide(&units(sample)), sample, "{sample:?}");
        }
        // Windows allows an unpaired surrogate in a name, which a `String` can't hold: it is kept.
        let lone = [u16::from(b'a'), 0xD800, u16::from(b'b')];
        assert_eq!(from_wide(&lone).encode_wide().collect::<Vec<u16>>(), lone);
    }

    /// What reading a name costs, as it was and as it is, over 100,000 ASCII names and 100,000 accented ones.
    /// Prints the numbers.
    #[test]
    #[ignore = "a measurement"]
    fn names_from_units_cost_little() {
        for (kind, names) in [
            (
                "ASCII",
                (0..100_000)
                    .map(|i| format!("IMG_{i:06}_holiday.JPG"))
                    .collect::<Vec<_>>(),
            ),
            (
                "accented",
                (0..100_000).map(|i| format!("Été_{i:06}_à_Noël.JPG")).collect(),
            ),
        ] {
            let names: Vec<Vec<u16>> = names.iter().map(|name| units(name)).collect();
            let time = |convert: &dyn Fn(&[u16]) -> usize| {
                let mut best = f64::MAX;
                for _ in 0..9 {
                    let started = Instant::now();
                    let total: usize = names.iter().map(|units| convert(units)).sum();
                    std::hint::black_box(total);
                    best = best.min(started.elapsed().as_secs_f64() * 1000.0);
                }
                best
            };
            let lossy = time(&|units| String::from_utf16_lossy(units).len());
            let kept = time(&|units| from_wide(units).len());
            println!("100,000 {kind} names: String::from_utf16_lossy {lossy:.2} ms, from_wide {kept:.2} ms");
        }
    }

    #[test]
    fn a_buffer_ends_at_its_first_zero() {
        assert_eq!(until_zero(&[0x61, 0x62, 0, 0x63, 0]), [0x61, 0x62]);
        assert_eq!(until_zero(&[0x61, 0x62]), [0x61, 0x62], "no zero");
        assert_eq!(until_zero(&[0, 0x61]), [0u16; 0]);
        assert_eq!(until_zero(&[]), [0u16; 0]);
    }

    #[test]
    fn text_ends_in_a_zero_with_every_unit_kept() {
        assert_eq!(wide(""), [0]);
        let lone = [0x0061, 0xD800, 0x0062];
        assert_eq!(wide(OsString::from_wide(&lone)), [0x0061, 0xD800, 0x0062, 0]);
    }

    #[test]
    fn only_a_long_path_gets_the_prefix() {
        let short = format!(r"C:\{}", "a".repeat(LONG_PATH - 4));
        assert_eq!(wide_path(Path::new(&short)), wide(&short));
        let long = format!(r"C:\{}", "a".repeat(LONG_PATH - 3));
        assert_eq!(wide_path(Path::new(&long)), wide(format!(r"\\?\{long}")));
    }

    #[test]
    fn a_long_share_path_gets_the_unc_prefix_and_a_prefixed_one_none() {
        let share = format!(r"\\server\share\{}", "a".repeat(LONG_PATH));
        let tail = share.strip_prefix(r"\\").unwrap_or_default();
        assert_eq!(wide_path(Path::new(&share)), wide(format!(r"\\?\UNC\{tail}")));
        let prefixed = format!(r"\\?\C:\{}", "a".repeat(LONG_PATH));
        assert_eq!(wide_path(Path::new(&prefixed)), wide(&prefixed));
    }

    #[test]
    fn a_long_device_path_keeps_its_own_prefix() {
        let device = format!(r"\\.\C:\{}", "a".repeat(LONG_PATH));
        assert_eq!(wide_path(Path::new(&device)), wide(&device));
    }

    #[test]
    fn a_long_relative_path_is_made_absolute_before_it_gets_the_prefix() {
        let relative = "a".repeat(LONG_PATH);
        let absolute = std::env::current_dir().expect("a current folder").join(&relative);
        let made = wide_path(Path::new(&relative));
        assert!(starts_with(&made, r"\\?\"));
        assert_eq!(made, wide_path(&absolute));
        let short = "a".repeat(LONG_PATH - 1);
        assert_eq!(
            wide_path(Path::new(&short)),
            wide(&short),
            "a short one is left as it is"
        );
    }

    #[test]
    fn a_long_path_is_cleaned_up_before_it_gets_the_prefix() {
        let long = "a".repeat(LONG_PATH);
        let path = format!("C:/{long}/./b/../c");
        assert_eq!(wide_path(Path::new(&path)), wide(format!(r"\\?\C:\{long}\c")));
    }

    #[test]
    fn a_long_path_keeps_the_dot_that_ends_its_last_name() {
        let path = format!(r"C:\{}\foo.", "a".repeat(LONG_PATH));
        assert_eq!(wide_path(Path::new(&path)), wide(format!(r"\\?\{path}")));
    }

    #[test]
    fn a_long_path_reaches_its_file_through_dots_slashes_and_a_dot_at_the_end() {
        let top = std::env::temp_dir().join(format!("glint-win-text-long-{}", std::process::id()));
        let folder = top.join("d".repeat(LONG_PATH));
        std::fs::create_dir_all(folder.join("sub")).expect("a long folder");
        std::fs::write(folder.join("file.txt"), b"four").expect("a file in it");
        // Made with the prefix, which keeps the dot.
        std::fs::write(format!(r"\\?\{}\dotted.", folder.display()), b"x").expect("a name ending in a dot");
        let messy = format!("{}/./sub/../file.txt", folder.display());
        let found = crate::files::metadata(Path::new(&messy)).map(|found| found.size);
        let dotted = crate::files::metadata(&folder.join("dotted."));
        let undotted = crate::files::metadata(&folder.join("dotted"));
        let _ = std::fs::remove_dir_all(&top);
        assert_eq!(found.ok(), Some(4));
        assert!(dotted.is_ok(), "{dotted:?}");
        assert!(undotted.is_err(), "the dot isn't dropped");
    }

    #[test]
    fn a_name_that_ends_in_a_dot_or_a_space_gets_the_prefix() {
        for (path, exact) in [
            (r"C:\a\foo ", r"\\?\C:\a\foo "),
            (r"C:\a\foo.", r"\\?\C:\a\foo."),
            ("C:/a/./foo /*", r"\\?\C:\a\foo \*"),
            (r"\\server\share\foo.\b", r"\\?\UNC\server\share\foo.\b"),
        ] {
            assert_eq!(wide_path(Path::new(path)), wide(exact));
            assert_eq!(exact_path(Path::new(path)), Path::new(exact));
        }
        for path in [
            r"C:\",
            r"C:\a b\.c\d.txt",
            r"C:\a\..\b\.",
            r"\\server\share",
            r"\\?\C:\foo ",
            r"\\.\C:\foo ",
            "foo ",
        ] {
            assert_eq!(wide_path(Path::new(path)), wide(path));
            assert_eq!(exact_path(Path::new(path)), Path::new(path));
        }
    }

    #[test]
    fn an_absolute_path_keeps_the_ends_of_its_names() {
        assert_eq!(
            absolute(Path::new("C:/a/../foo ")).ok(),
            Some(PathBuf::from(r"C:\foo "))
        );
        assert_eq!(absolute(Path::new("C:/a/../foo")).ok(), Some(PathBuf::from(r"C:\foo")));
    }

    #[test]
    fn a_path_windows_reads_as_another_is_told() {
        for misread in [r"C:\a\foo ", r"C:\a\foo.", r"C:\a\foo.\b"] {
            assert!(is_misread(Path::new(misread)), "{misread}");
        }
        // Windows keeps a space that ends a folder's name inside the path.
        for read in [r"C:\a\foo \b", r"C:\a\foo", r"C:\a\..\b", r"\\?\C:\foo "] {
            assert!(!is_misread(Path::new(read)), "{read}");
        }
    }

    #[test]
    fn a_path_is_cleaned_up_by_its_text_alone() {
        let clean = |path: &str| String::from_utf16_lossy(&cleaned(&units(path)));
        assert_eq!(clean("C:/a/./b/../c"), r"C:\a\c");
        assert_eq!(clean(r"C:\a\..\..\b"), r"C:\b", "never past the drive");
        assert_eq!(
            clean(r"\\server\share\..\..\b"),
            r"\\server\share\b",
            "nor past the share"
        );
        assert_eq!(clean("//server/share/a/"), r"\\server\share\a\");
        assert_eq!(clean(r"\\server\share"), r"\\server\share");
        assert_eq!(clean(r"C:\a\\b\."), r"C:\a\b");
        assert_eq!(
            clean(r"C:\name. \more  \...\*"),
            r"C:\name. \more  \...\*",
            "names as written"
        );
        let lone = [0x0043, 0x003A, 0x005C, 0xD800, 0x002F, 0x002E];
        assert_eq!(cleaned(&lone), [0x0043, 0x003A, 0x005C, 0xD800]);
    }

    #[test]
    fn a_long_path_keeps_an_unpaired_surrogate() {
        let mut long = units(r"C:\");
        long.extend([0xDC00].repeat(LONG_PATH));
        let mut expected = units(r"\\?\");
        expected.extend(&long);
        expected.push(0);
        assert_eq!(wide_path(Path::new(&OsString::from_wide(&long))), expected);
    }

    #[test]
    fn text_is_cut_short_between_characters_and_ends_in_a_zero() {
        let mut buffer = [0xFFFF; 4];
        fill(&mut buffer, "ab");
        assert_eq!(buffer, [0x61, 0x62, 0, 0xFFFF]);
        // The emoji takes two units, and only one is left before the zero.
        let mut buffer = [0xFFFF; 4];
        fill(&mut buffer, "ab\u{1F600}");
        assert_eq!(buffer, [0x61, 0x62, 0, 0xFFFF]);
        let mut buffer = [0xFFFF; 4];
        fill(&mut buffer, "a\u{1F600}b");
        assert_eq!(buffer, [0x61, 0xD83D, 0xDE00, 0]);
        let mut empty: [u16; 0] = [];
        fill(&mut empty, "a");
    }
}
