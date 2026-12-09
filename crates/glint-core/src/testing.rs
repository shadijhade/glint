//! Helpers for the tests of more than one module.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;

/// The name `before`, the UTF-16 `unit`, then `after`. With a lone surrogate for `unit`, it is a name that Windows
/// allows and a `String` can't hold.
pub(crate) fn name_with(before: &str, unit: u16, after: &str) -> OsString {
    let units: Vec<u16> = before
        .encode_utf16()
        .chain([unit])
        .chain(after.encode_utf16())
        .collect();
    OsString::from_wide(&units)
}

/// Makes a file `a\u{D800}b.txt` holding "kept" and a folder `dir\u{DC00}x` in `dir`, and gives their names.
pub(crate) fn surrogate_names(dir: &Path) -> (OsString, OsString) {
    let file = name_with("a", 0xD800, "b.txt");
    let folder = name_with("dir", 0xDC00, "x");
    std::fs::write(dir.join(&file), "kept").unwrap();
    std::fs::create_dir(dir.join(&folder)).unwrap();
    (file, folder)
}
