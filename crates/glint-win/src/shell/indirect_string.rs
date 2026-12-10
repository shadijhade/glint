//! Indirect strings: text named by the resource that keeps it, such as `@shell32.dll,-30397`, read in this PC's
//! language.

use crate::error::{CallError, Named};
use crate::text::until_zero;
use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::core::HSTRING;

/// The longest text read, in UTF-16 units with its NUL: a string table's entry, whose length is 16 bits, fits.
const LONGEST: usize = 1 << 16;

/// The text `source` names, such as `@shell32.dll,-30397`, or `source` itself when it doesn't start with `@`.
///
/// # Errors
///
/// When the resource `source` names can't be read, or its text is longer than 65,535 units
/// (`ERROR_INSUFFICIENT_BUFFER`).
#[expect(clippy::disallowed_methods, reason = "a resource string is text to show")]
pub fn indirect_string(source: &str) -> Result<String, CallError> {
    let source = HSTRING::from(source);
    let mut out = vec![0u16; 512];
    loop {
        // SAFETY: the source is a NUL-terminated `HSTRING` that lives until the call returns; the output goes as a
        // slice, with its length.
        unsafe { SHLoadIndirectString(&source, &mut out, None) }.named("SHLoadIndirectString")?;
        let text = until_zero(&out);
        // Windows cuts a text that doesn't fit without a word, so one that fills the buffer is read again into a
        // bigger one.
        if text.len() + 1 < out.len() {
            return Ok(String::from_utf16_lossy(text));
        }
        if out.len() >= LONGEST {
            return Err(windows::core::Error::from_hresult(
                ERROR_INSUFFICIENT_BUFFER.to_hresult(),
            ))
            .named("SHLoadIndirectString");
        }
        out.resize(out.len() * 2, 0);
    }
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

    /// A text longer than the first buffer, 512 units, comes back whole.
    #[test]
    fn a_long_text_reads_whole() {
        let long = "a long name ".repeat(100);
        assert_eq!(indirect_string(&long).expect("plain text"), long);
    }
}
