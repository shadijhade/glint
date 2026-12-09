//! What Windows has registered for a file type, which a call names by its extension, with the dot, or its `ProgID`.

use std::ffi::OsStr;
use std::path::PathBuf;
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR, ASSOCSTR_EXECUTABLE, ASSOCSTR_FRIENDLYAPPNAME, ASSOCSTR_FRIENDLYDOCNAME, ASSOCSTR_PROGID,
    ASSOCSTR_SHELLEXTENSION, AssocQueryStringW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// The `ProgID` of the app that opens files of type `assoc`.
#[must_use]
pub fn prog_id(assoc: &OsStr) -> Option<String> {
    text(ASSOCSTR_PROGID, assoc, None, 128)
}

/// The path of the program that opens files of type `assoc`.
#[must_use]
pub fn executable(assoc: &OsStr) -> Option<PathBuf> {
    query(ASSOCSTR_EXECUTABLE, assoc, None, 1024).map(|units| PathBuf::from(crate::text::from_wide(&units)))
}

/// The name of the app that opens files of type `assoc`, such as "Notepad".
#[must_use]
pub fn app_name(assoc: &OsStr) -> Option<String> {
    text(ASSOCSTR_FRIENDLYAPPNAME, assoc, None, 1024)
}

/// The name of the type `assoc`, as File Explorer's Type column shows it, such as "Microsoft Word Document".
#[must_use]
pub fn type_name(assoc: &OsStr) -> Option<String> {
    text(ASSOCSTR_FRIENDLYDOCNAME, assoc, None, 512).filter(|name| !name.is_empty())
}

/// The CLSID, in braces, of the shell extension registered for the type `assoc` as the handler that `interface`
/// names, such as `IThumbnailProvider`'s IID in braces.
#[must_use]
pub fn shell_extension(assoc: &OsStr, interface: &str) -> Option<String> {
    text(ASSOCSTR_SHELLEXTENSION, assoc, Some(interface), 64)
}

/// [`query`]'s answer as text, for the strings that are names: a `ProgID`, an app's or a type's name, or a CLSID.
#[expect(clippy::disallowed_methods, reason = "these answers are names, which are text")]
fn text(what: ASSOCSTR, assoc: &OsStr, extra: Option<&str>, units: usize) -> Option<String> {
    query(what, assoc, extra, units).map(|units| String::from_utf16_lossy(&units))
}

/// The string `what` of the type `assoc` up to its first NUL, read into a buffer of `units` UTF-16 units; `None` when
/// the type has none, or it doesn't fit.
fn query(what: ASSOCSTR, assoc: &OsStr, extra: Option<&str>, units: usize) -> Option<Vec<u16>> {
    let assoc = HSTRING::from(assoc);
    let extra = extra.map(HSTRING::from);
    let mut out = vec![0u16; units];
    let mut len = u32::try_from(out.len()).unwrap_or(u32::MAX);
    // SAFETY: the names are NUL-terminated `HSTRING`s that live until the call returns, and `len` says how many units
    // `out` holds.
    unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            what,
            &assoc,
            extra.as_ref().map_or(PCWSTR::null(), |extra| PCWSTR(extra.as_ptr())),
            Some(PWSTR(out.as_mut_ptr())),
            &raw mut len,
        )
    }
    .ok()
    .ok()?;
    let end = out.iter().position(|&unit| unit == 0).unwrap_or(0);
    out.truncate(end);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_windows_ships_have_a_prog_id_a_name_and_a_thumbnail_handler() {
        // `IThumbnailProvider`'s IID.
        let thumbnails = "{e357fccd-a995-4576-b01f-234630154e96}";
        assert!(prog_id(OsStr::new(".txt")).is_some_and(|id| !id.is_empty()));
        assert!(type_name(OsStr::new(".txt")).is_some_and(|name| !name.is_empty()));
        assert!(executable(OsStr::new(".exe")).is_some_and(|program| !program.as_os_str().is_empty()));
        assert!(shell_extension(OsStr::new(".jpg"), thumbnails).is_some_and(|clsid| clsid.starts_with('{')));
        assert_eq!(shell_extension(OsStr::new(".glint-no-such-type"), thumbnails), None);
    }
}
