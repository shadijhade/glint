//! What Windows has registered for a file type, which a call names by its extension, with the dot, or its `ProgID`, and
//! what it calls a program.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::E_POINTER;
use windows::Win32::UI::Shell::{
    ASSOCF, ASSOCF_INIT_BYEXENAME, ASSOCF_NOTRUNCATE, ASSOCSTR, ASSOCSTR_DEFAULTICON, ASSOCSTR_EXECUTABLE,
    ASSOCSTR_FRIENDLYAPPNAME, ASSOCSTR_FRIENDLYDOCNAME, ASSOCSTR_PROGID, ASSOCSTR_SHELLEXTENSION, AssocQueryStringW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows_registry::CLASSES_ROOT;

/// The `ProgID` of the app that opens files of type `assoc`.
#[must_use]
pub fn prog_id(assoc: &OsStr) -> Option<String> {
    text(ASSOCSTR_PROGID, assoc, None, 128)
}

/// The path of the program that opens files of type `assoc`.
#[must_use]
pub fn executable(assoc: &OsStr) -> Option<PathBuf> {
    query(ASSOCF(0), ASSOCSTR_EXECUTABLE, assoc, None, 1024).map(|units| PathBuf::from(crate::text::from_wide(&units)))
}

/// The name of the app that opens files of type `assoc`, such as "Notepad".
#[must_use]
pub fn app_name(assoc: &OsStr) -> Option<String> {
    text(ASSOCSTR_FRIENDLYAPPNAME, assoc, None, 1024)
}

/// What the program at `program` calls itself, such as "Google Chrome" for `chrome.exe`: what File Explorer's Open with
/// menu says. The program is read for it, so this isn't work for a thread that draws.
#[must_use]
pub fn program_title(program: &Path) -> Option<String> {
    named(
        ASSOCF_INIT_BYEXENAME,
        ASSOCSTR_FRIENDLYAPPNAME,
        program.as_os_str(),
        None,
        256,
    )
    .filter(|name| !name.is_empty())
}

/// The name of the type `assoc`, as File Explorer's Type column shows it, such as "Microsoft Word Document".
#[must_use]
pub fn type_name(assoc: &OsStr) -> Option<String> {
    text(ASSOCSTR_FRIENDLYDOCNAME, assoc, None, 512).filter(|name| !name.is_empty())
}

/// The extensions of all types that Windows has a class for, in lower case and without their dot, such as `txt`. It goes
/// through thousands of keys, so this isn't work for a thread that draws.
#[must_use]
pub fn extensions() -> HashSet<String> {
    let has_class = |key: &String| {
        let class = CLASSES_ROOT.open(key).and_then(|key| key.get_string(""));
        class.is_ok_and(|class| !class.is_empty())
    };
    let keys = CLASSES_ROOT.keys().into_iter().flatten();
    keys.filter(|key| key.starts_with('.') && has_class(key))
        .map(|key| key.trim_start_matches('.').to_lowercase())
        .collect()
}

/// Where the icon of the type `assoc` is: a file, and mostly a comma and which of its icons, as the program wrote it that
/// the type belongs to.
#[must_use]
pub fn default_icon(assoc: &OsStr) -> Option<String> {
    text(ASSOCSTR_DEFAULTICON, assoc, None, 512).filter(|place| !place.is_empty())
}

/// The CLSID, in braces, of the shell extension registered for the type `assoc` as the handler that `interface`
/// names, such as `IThumbnailProvider`'s IID in braces.
#[must_use]
pub fn shell_extension(assoc: &OsStr, interface: &str) -> Option<String> {
    text(ASSOCSTR_SHELLEXTENSION, assoc, Some(interface), 64)
}

/// Whether the shell extension with this CLSID, in braces, asked Windows to run it in each program that uses it, and not in
/// the process that Windows has for handlers of thumbnails and previews.
#[must_use]
pub fn runs_in_each_program(clsid: &str) -> bool {
    let key = CLASSES_ROOT.open(format!(r"CLSID\{clsid}"));
    let is_asked = key.and_then(|key| key.get_u32("DisableProcessIsolation"));
    is_asked.is_ok_and(|asked| asked != 0)
}

/// [`named`] for a type that `assoc` names by its extension or its `ProgID`.
fn text(what: ASSOCSTR, assoc: &OsStr, extra: Option<&str>, units: usize) -> Option<String> {
    named(ASSOCF(0), what, assoc, extra, units)
}

/// [`query`]'s answer as text, for the strings that are names: a `ProgID`, an app's or a type's name, or a CLSID.
#[expect(clippy::disallowed_methods, reason = "these answers are names, which are text")]
fn named(by: ASSOCF, what: ASSOCSTR, assoc: &OsStr, extra: Option<&str>, units: usize) -> Option<String> {
    query(by, what, assoc, extra, units).map(|units| String::from_utf16_lossy(&units))
}

/// The string `what` of `assoc` up to its first NUL, whole; `None` when it has none. `assoc` is a type, or what `by` says
/// it is. The string is read into a buffer of `units` UTF-16 units first, and again into one of the size Windows asks
/// for when that is too small.
fn query(by: ASSOCF, what: ASSOCSTR, assoc: &OsStr, extra: Option<&str>, units: usize) -> Option<Vec<u16>> {
    let assoc = HSTRING::from(assoc);
    let extra = extra.map(HSTRING::from);
    let mut out = vec![0u16; units];
    // The size asked for fits, unless the value grows in between: a few tries are enough.
    for _ in 0..3 {
        let mut len = u32::try_from(out.len()).unwrap_or(u32::MAX);
        // SAFETY: the names are NUL-terminated `HSTRING`s that live until the call returns, and `len` says how many
        // units `out` holds.
        let read = unsafe {
            AssocQueryStringW(
                // Without it, Windows cuts a string that doesn't fit and says it read it.
                ASSOCF_NOTRUNCATE | by,
                what,
                &assoc,
                extra.as_ref().map_or(PCWSTR::null(), |extra| PCWSTR(extra.as_ptr())),
                Some(PWSTR(out.as_mut_ptr())),
                &raw mut len,
            )
        };
        if read == E_POINTER {
            // Too small: `len` is the size the string needs.
            let needed = usize::try_from(len).unwrap_or(usize::MAX);
            out.resize(needed.max(out.len() * 2), 0);
            continue;
        }
        read.ok().ok()?;
        let end = out.iter().position(|&unit| unit == 0).unwrap_or(0);
        out.truncate(end);
        return Some(out);
    }
    None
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

    /// All of these are Windows' own.
    #[test]
    fn a_shortcuts_handler_runs_in_each_program_and_a_photos_does_not() {
        assert!(runs_in_each_program("{00021401-0000-0000-C000-000000000046}"));
        assert!(!runs_in_each_program("{C7657C4A-9F68-40fa-A4DF-96BC08EB3551}"));
        assert!(!runs_in_each_program("{no such class}"));
    }

    #[test]
    fn the_types_windows_ships_are_among_its_extensions() {
        let known = extensions();
        assert!(["txt", "exe", "zip"].iter().all(|extension| known.contains(*extension)));
        assert!(!known.contains("glint-no-such-type") && !known.contains(""));
    }

    /// A string longer than the buffer it is first read into comes back whole. It came back cut, or not at all.
    #[test]
    fn a_string_that_doesnt_fit_is_read_again_whole() {
        let txt = OsStr::new(".txt");
        let read = |units| query(ASSOCF(0), ASSOCSTR_FRIENDLYDOCNAME, txt, None, units);
        let name = read(512).expect("text files have a type name");
        assert!(name.len() > 2, "{name:?}");
        assert_eq!(read(2), Some(name));
    }

    #[test]
    fn a_program_says_what_it_calls_itself() {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        let title = program_title(&windows.join("explorer.exe")).expect("File Explorer has a name");
        assert!(!title.to_lowercase().contains(".exe"), "{title}");
        assert_eq!(program_title(&windows.join("no such program.exe")), None);
    }
}
