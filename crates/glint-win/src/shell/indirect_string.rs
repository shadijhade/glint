//! Indirect strings: text named by the resource that keeps it, such as `@shell32.dll,-30397`, read in this PC's
//! language.

use crate::error::{CallError, Named};
use crate::text::until_zero;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::core::HSTRING;

/// The text `source` names, such as `@shell32.dll,-30397`, or `source` itself when it doesn't start with `@`.
///
/// # Errors
///
/// When the resource `source` names can't be read.
#[expect(clippy::disallowed_methods, reason = "a resource string is text to show")]
pub fn indirect_string(source: &str) -> Result<String, CallError> {
    let mut out = [0u16; 512];
    // SAFETY: the source is a NUL-terminated `HSTRING` that lives until the call returns; the output goes as a slice,
    // with its length.
    unsafe { SHLoadIndirectString(&HSTRING::from(source), &mut out, None) }.named("SHLoadIndirectString")?;
    Ok(String::from_utf16_lossy(until_zero(&out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_indirect_string_reads_as_its_resource_and_other_text_as_itself() {
        let item = indirect_string("@shell32.dll,-30397").expect("a string shell32.dll keeps");
        assert!(!item.is_empty() && !item.starts_with('@'), "{item:?}");
        assert_eq!(indirect_string("plain").expect("plain text"), "plain");
        let missing = indirect_string("@glint-no-such-library.dll,-1").expect_err("a library that isn't there");
        assert_eq!(missing.call(), "SHLoadIndirectString");
    }
}
