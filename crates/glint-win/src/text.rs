//! Text as Windows takes it: UTF-16 ending in a zero.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

/// The length from which a path gets the `\\?\` prefix: `MAX_PATH` (260) less room for an 8.3 name, the most a
/// folder's path may have without it.
const LONG_PATH: usize = 248;

/// `text` as UTF-16 ending in a zero, every unit kept: a name may hold an unpaired surrogate, which a `String` can't.
#[must_use]
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

/// `path` as [`wide`] gives it, with the `\\?\` prefix (`\\?\UNC\` for a share) when it is long. This process isn't
/// long-path aware, so Windows' calls take a path past `MAX_PATH` only with the prefix.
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

/// A path's `units` ending in a zero, with the `\\?\` prefix when they are long. A long path given here is absolute.
fn prefixed(units: Vec<u16>) -> Vec<u16> {
    let mut wide: Vec<u16> = if units.len() < LONG_PATH || starts_with(&units, r"\\?\") {
        units
    } else if starts_with(&units, r"\\") {
        r"\\?\UNC".encode_utf16().chain(units.into_iter().skip(1)).collect()
    } else {
        r"\\?\".encode_utf16().chain(units).collect()
    };
    wide.push(0);
    wide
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
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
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
