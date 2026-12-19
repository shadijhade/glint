//! The font families that are installed, as DirectWrite knows them.

use crate::error::{CallError, Named};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWriteCreateFactory, IDWriteFactory, IDWriteFont1, IDWriteFontFamily, IDWriteLocalizedStrings,
};
use windows::core::{BOOL, HSTRING, Interface as _};

/// The language a font is asked for by its name in: nearly every one has a name in English.
const ENGLISH: &str = "en-us";

/// A font family that text can be written in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    /// The name it is asked for by.
    pub name: String,
    /// Its name in the language asked for, to show.
    pub title: String,
    /// Whether its characters are all as wide, as code is written.
    pub monospaced: bool,
}

/// The families installed that have Latin letters and digits, which a font of signs doesn't have, in no order. `language`
/// is the name of a locale, such as "de-DE", for their titles.
///
/// Opens a font of each, hundreds of them: not for the UI thread.
///
/// # Errors
///
/// When DirectWrite can't be started, or doesn't give the fonts.
pub fn families(language: &str) -> Result<Vec<Family>, CallError> {
    let mut collection = None;
    // SAFETY: the factory is asked for by its own interface, and fills in `collection`, which outlives the call.
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).named("DWriteCreateFactory")?;
        factory
            .GetSystemFontCollection(&raw mut collection, false)
            .named("IDWriteFactory::GetSystemFontCollection")?;
    }
    let Some(collection) = collection else {
        return Ok(Vec::new());
    };
    // SAFETY: the collection is alive, and each family is asked for by a number below how many it has.
    let families = unsafe { (0..collection.GetFontFamilyCount()).map(|nth| collection.GetFontFamily(nth)) };
    Ok(families.filter_map(|family| read(&family.ok()?, language)).collect())
}

/// What there is to know of `family`. None for a font of signs, and for one that can't be read (a damaged file's).
fn read(family: &IDWriteFontFamily, language: &str) -> Option<Family> {
    // SAFETY: the family is alive, and so is the font that it gives.
    unsafe {
        let font = family
            .GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )
            .ok()?;
        let has = |letter: char| font.HasCharacter(u32::from(letter)).is_ok_and(BOOL::as_bool);
        if font.IsSymbolFont().as_bool() || !(has('a') && has('0')) {
            return None;
        }
        let names = family.GetFamilyNames().ok()?;
        Some(Family {
            name: name_in(&names, ENGLISH)?,
            title: name_in(&names, language)?,
            monospaced: font
                .cast::<IDWriteFont1>()
                .is_ok_and(|font| font.IsMonospacedFont().as_bool()),
        })
    }
}

/// The one of `names` in `language`, else the one in English, else the first.
fn name_in(names: &IDWriteLocalizedStrings, language: &str) -> Option<String> {
    let place = |language: &str| {
        let (mut nth, mut exists) = (0, BOOL::default());
        // SAFETY: the name is a string that ends in a zero, and both answers are written while they are alive.
        let found = unsafe { names.FindLocaleName(&HSTRING::from(language), &raw mut nth, &raw mut exists) };
        (found.is_ok() && exists.as_bool()).then_some(nth)
    };
    let nth = place(language).or_else(|| place(ENGLISH)).unwrap_or(0);
    // SAFETY: `nth` is one of the names there are, and the buffer has room for it and the zero at its end.
    unsafe {
        let mut name = vec![0; names.GetStringLength(nth).ok()? as usize + 1];
        names.GetString(nth, &mut name).ok()?;
        name.pop();
        String::from_utf16(&name).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_fonts_of_windows_are_there_once_each_without_those_of_signs() {
        let families = families("en-US").expect("DirectWrite gives them");
        let find = |name: &str| families.iter().find(|family| family.name == name);
        assert!(find("Segoe UI").is_some_and(|family| !family.monospaced && family.title == "Segoe UI"));
        assert!(find("Consolas").is_some_and(|family| family.monospaced));
        for signs in ["Webdings", "Wingdings", "Segoe MDL2 Assets", "Symbol"] {
            assert_eq!(find(signs), None, "nobody reads a list of files in it");
        }
        let names: HashSet<&str> = families.iter().map(|family| family.name.as_str()).collect();
        assert_eq!(names.len(), families.len());
        assert!(!names.contains(""));
    }

    /// Many fonts for Chinese have a name of their own in it, and are asked for by the one in English.
    #[test]
    fn a_font_is_shown_by_its_name_in_the_language() {
        let families = families("zh-CN").expect("DirectWrite gives them");
        let find = |name: &str| families.iter().find(|family| family.name == name);
        assert!(
            find("Segoe UI").is_some_and(|family| family.title == "Segoe UI"),
            "it has no other"
        );
        // Windows comes with this one in every language.
        if let Some(yahei) = find("Microsoft YaHei") {
            assert_eq!(yahei.title, "微软雅黑");
        }
    }
}
