//! Stand-ins for unpaired surrogates, so that a rule of `paths`, which takes text, can run on a path that isn't valid
//! Unicode and give back every unit of it.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::ops::RangeInclusive;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};

/// The private-use characters, which stand-ins are picked from. The rules of `paths` treat one as any other character
/// of a name, since it isn't ASCII, a separator or a line break, and it has no case.
const PRIVATE_USE: [RangeInclusive<u32>; 3] = [0xE000..=0xF8FF, 0xF_0000..=0xF_FFFD, 0x10_0000..=0x10_FFFD];

/// The unpaired surrogates of some paths, each with the private-use character that stands for it in their text.
pub(super) struct StandIns {
    swaps: Vec<(u16, char)>,
}

impl StandIns {
    /// Stand-ins for the unpaired surrogates of `paths`, each a private-use character that none of them holds.
    ///
    /// There are 137,468 private-use characters. When the paths hold so many that none is free, which takes paths far
    /// longer than Windows allows, a surrogate stands as U+FFFD and comes back as U+FFFD.
    pub(super) fn new(paths: &[&OsStr]) -> StandIns {
        if paths.iter().all(|path| path.to_str().is_some()) {
            return StandIns { swaps: Vec::new() };
        }
        let mut held = HashSet::new();
        let mut surrogates = Vec::new();
        for unit in paths.iter().flat_map(|path| char::decode_utf16(path.encode_wide())) {
            match unit {
                Ok(c) => {
                    held.insert(c);
                }
                Err(lone) => surrogates.push(lone.unpaired_surrogate()),
            }
        }
        surrogates.sort_unstable();
        surrogates.dedup();
        let free = PRIVATE_USE
            .into_iter()
            .flatten()
            .filter_map(char::from_u32)
            .filter(|c| !held.contains(c));
        StandIns {
            swaps: surrogates.into_iter().zip(free).collect(),
        }
    }

    /// The text of `path`, with each unpaired surrogate replaced by its stand-in.
    pub(super) fn text<'a>(&self, path: &'a OsStr) -> Cow<'a, str> {
        match path.to_str() {
            Some(text) => Cow::Borrowed(text),
            None => Cow::Owned(
                char::decode_utf16(path.encode_wide())
                    .map(|unit| unit.unwrap_or_else(|lone| self.stand_in(lone.unpaired_surrogate())))
                    .collect(),
            ),
        }
    }

    /// `text` with each stand-in replaced by the surrogate it stands for.
    pub(super) fn restore(&self, text: String) -> OsString {
        if self.swaps.is_empty() {
            return text.into();
        }
        let mut units = Vec::with_capacity(text.len());
        let mut buffer = [0; 2];
        for c in text.chars() {
            match self.swaps.iter().find(|&&(_, stand_in)| stand_in == c) {
                Some(&(surrogate, _)) => units.push(surrogate),
                None => units.extend_from_slice(c.encode_utf16(&mut buffer)),
            }
        }
        OsString::from_wide(&units)
    }

    /// The stand-in for `surrogate`, or U+FFFD when it has none.
    fn stand_in(&self, surrogate: u16) -> char {
        self.swaps
            .iter()
            .find(|&&(unit, _)| unit == surrogate)
            .map_or(char::REPLACEMENT_CHARACTER, |&(_, c)| c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(units: &[u16]) -> OsString {
        OsString::from_wide(units)
    }

    #[test]
    fn valid_text_needs_no_stand_ins() {
        let path = OsStr::new(r"C:\Dö\😀");
        let stand_ins = StandIns::new(&[path]);
        assert_eq!(stand_ins.swaps, []);
        assert!(matches!(stand_ins.text(path), Cow::Borrowed(_)));
        // A high and a low surrogate in a row are one character, not two unpaired ones.
        assert_eq!(wide(&[0xD83D, 0xDE00]), OsStr::new("😀"));
    }

    #[test]
    fn each_surrogate_stands_as_a_character_no_path_holds() {
        let held = "\u{E000}\u{E002}";
        let first = wide(&[0xDC00, 0x5C, 0xD800, 0x61, 0xDC00]);
        let second = OsString::from(format!(r"C:\{held}"));
        let stand_ins = StandIns::new(&[&first, &second]);
        assert_eq!(stand_ins.swaps, [(0xD800, '\u{E001}'), (0xDC00, '\u{E003}')]);
        assert_eq!(stand_ins.text(&first), "\u{E003}\\\u{E001}a\u{E003}");
        assert_eq!(stand_ins.restore(stand_ins.text(&first).into_owned()), first);
        assert_eq!(stand_ins.restore(held.to_string()), OsStr::new(held));
    }

    #[test]
    fn a_surrogate_with_no_free_character_comes_back_as_u_fffd() {
        let mut units: Vec<u16> = PRIVATE_USE
            .into_iter()
            .flatten()
            .filter_map(char::from_u32)
            .flat_map(|c| c.encode_utf16(&mut [0; 2]).to_vec())
            .collect();
        units.push(0xD800);
        let path = wide(&units);
        let stand_ins = StandIns::new(&[&path]);
        let text = stand_ins.text(&path).into_owned();
        assert!(text.ends_with(char::REPLACEMENT_CHARACTER));
        let restored = stand_ins.restore(text);
        assert_eq!(restored.encode_wide().last(), Some(0xFFFD));
    }
}
