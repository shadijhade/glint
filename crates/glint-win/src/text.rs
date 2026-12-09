//! Text as Windows takes it, UTF-16 ending in a zero, and as Windows gives it.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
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
/// long-path aware, so Windows' calls take a path past `MAX_PATH` only with the prefix. A device path (`\\.\`) keeps
/// its own.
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

/// A path's `units` ending in a zero, with the `\\?\` prefix when they are long and have no prefix of their own. A long
/// path given here is absolute.
fn prefixed(units: Vec<u16>) -> Vec<u16> {
    let has_prefix = starts_with(&units, r"\\?\") || starts_with(&units, r"\\.\");
    let mut wide: Vec<u16> = if units.len() < LONG_PATH || has_prefix {
        units
    } else if starts_with(&units, r"\\") {
        r"\\?\UNC".encode_utf16().chain(units.into_iter().skip(1)).collect()
    } else {
        r"\\?\".encode_utf16().chain(units).collect()
    };
    wide.push(0);
    wide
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

    /// What reading a name costs, as it was and as it is, over 100,000 ASCII names and 100,000 accented ones. Prints the
    /// numbers.
    #[test]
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
