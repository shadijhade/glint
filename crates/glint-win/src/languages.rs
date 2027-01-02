//! The names of languages in any of them. Windows has them in ICU: in `icuuc.dll` since Windows 10 1703, and in `icu.dll`
//! too since 1903. The function is looked up when first needed rather than linked.

use crate::com;
use std::ffi::{CString, c_char};
use std::sync::LazyLock;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{PCWSTR, s, w};

/// `uloc_getDisplayLanguage(locale, displayLocale, language, languageCapacity, status)`.
type DisplayLanguage = unsafe extern "C" fn(*const c_char, *const c_char, *mut u16, i32, *mut i32) -> i32;

type Found = unsafe extern "system" fn() -> isize;

/// What ICU says when it has no name and writes the language's code in its place.
const U_USING_DEFAULT_WARNING: i32 = -127;

/// The function, looked up once for the process: the DLL stays loaded for its life.
static DISPLAY_LANGUAGE: LazyLock<Option<DisplayLanguage>> = LazyLock::new(|| {
    display_language_in(w!("icu.dll")).or_else(|| {
        // The older DLL needs COM in the thread that calls it.
        com::mta();
        display_language_in(w!("icuuc.dll"))
    })
});

fn display_language_in(dll: PCWSTR) -> Option<DisplayLanguage> {
    // SAFETY: the name is a literal that ends in a zero. The DLL is one of Windows' own and stays loaded for the life of
    // the process. The function is looked up by its documented name and cast to its documented signature:
    // `int32_t uloc_getDisplayLanguage(const char*, const char*, UChar*, int32_t, UErrorCode*)`, by C's calling
    // convention.
    unsafe {
        let dll = LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let found = GetProcAddress(dll, s!("uloc_getDisplayLanguage"))?;
        Some(std::mem::transmute::<Found, DisplayLanguage>(found))
    }
}

/// What the language with the ISO 639 `code` ("de", "deu" or "ger") is called in the language `spoken` ("en", "pt-BR"):
/// "German". `None` for a code that Windows has no name for.
#[must_use]
pub fn name_of(code: &str, spoken: &str) -> Option<String> {
    let get = (*DISPLAY_LANGUAGE)?;
    let (code, spoken) = (CString::new(code).ok()?, CString::new(spoken).ok()?);
    // The longest name that ICU has is far shorter.
    let mut name = [0; 256];
    let mut status = 0;
    // SAFETY: the two texts end in a zero and live until the call returns. It writes at most as many units as it is told
    // that the live array has, and one number to a live local.
    let length = unsafe {
        get(
            code.as_ptr(),
            spoken.as_ptr(),
            name.as_mut_ptr(),
            i32::try_from(name.len()).ok()?,
            &raw mut status,
        )
    };
    // Above 0 is a fault, and below it a warning.
    if status > 0 || status == U_USING_DEFAULT_WARNING {
        return None;
    }
    let name = name.get(..usize::try_from(length).ok()?)?;
    String::from_utf16(name).ok().filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_has_its_name_in_another_one() {
        let names = |code| ["en", "de", "ar", "pt-BR", "zh-CN"].map(|spoken| name_of(code, spoken).unwrap_or_default());
        let german = ["German", "Deutsch", "الألمانية", "alemão", "德语"];
        // Video files have the longer codes, also the older one of two.
        for code in ["de", "deu", "ger", "GER"] {
            assert_eq!(names(code), german, "{code}");
        }
        assert_eq!(name_of("chi", "en").as_deref(), Some("Chinese"));
    }

    #[test]
    fn what_is_no_language_has_no_name() {
        for code in ["qqq", "zzz", "x\0y"] {
            assert_eq!(name_of(code, "en"), None, "{code:?}");
        }
    }

    #[test]
    fn the_older_dll_has_it_too() {
        com::mta();
        assert!(display_language_in(w!("icuuc.dll")).is_some());
    }
}
