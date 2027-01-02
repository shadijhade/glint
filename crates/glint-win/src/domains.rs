//! The names of servers with letters beyond English, as the network has them.

use crate::icu::{self, Found, Older};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::LazyLock;
use windows::Win32::Globalization::{
    UIDNA_CHECK_BIDI, UIDNA_CHECK_CONTEXTJ, UIDNA_ERROR_DOMAIN_NAME_TOO_LONG, UIDNA_ERROR_EMPTY_LABEL,
    UIDNA_ERROR_HYPHEN_3_4, UIDNA_ERROR_LABEL_TOO_LONG, UIDNA_ERROR_LEADING_HYPHEN, UIDNA_ERROR_TRAILING_HYPHEN,
    UIDNA_NONTRANSITIONAL_TO_ASCII, UIDNA_NONTRANSITIONAL_TO_UNICODE, UIDNAInfo,
};
use windows::core::{PCSTR, s};

type Open = unsafe extern "C" fn(u32, *mut i32) -> *mut c_void;
type Close = unsafe extern "C" fn(*mut c_void);
type ToAscii = unsafe extern "C" fn(*const c_void, *const u8, i32, *mut u8, i32, *mut UIDNAInfo, *mut i32) -> i32;

const NAMES: [PCSTR; 3] = [s!("uidna_openUTS46"), s!("uidna_close"), s!("uidna_nameToASCII_UTF8")];

/// What browsers look for in a name, and leave to the network: how long it is, and where it has a hyphen.
const LEFT_TO_THE_NETWORK: i32 = UIDNA_ERROR_EMPTY_LABEL
    | UIDNA_ERROR_LABEL_TOO_LONG
    | UIDNA_ERROR_DOMAIN_NAME_TOO_LONG
    | UIDNA_ERROR_LEADING_HYPHEN
    | UIDNA_ERROR_TRAILING_HYPHEN
    | UIDNA_ERROR_HYPHEN_3_4;

/// How browsers have them: <https://url.spec.whatwg.org/#concept-domain-to-ascii>.
const AS_BROWSERS: i32 =
    UIDNA_CHECK_BIDI | UIDNA_CHECK_CONTEXTJ | UIDNA_NONTRANSITIONAL_TO_ASCII | UIDNA_NONTRANSITIONAL_TO_UNICODE;

/// What ICU does for names of servers.
struct Functions {
    open: Open,
    close: Close,
    to_ascii: ToAscii,
}

static FUNCTIONS: LazyLock<Option<Functions>> = LazyLock::new(|| {
    let [open, close, to_ascii] = NAMES.map(|name| icu::function(name, Older::Common));
    Some(as_functions([open?, close?, to_ascii?]))
});

fn as_functions([open, close, to_ascii]: [Found; 3]) -> Functions {
    // SAFETY: each was looked up by the name that stands for it in `NAMES`, and these are their documented signatures, by C's
    // calling convention: `UIDNA* uidna_openUTS46(uint32_t, UErrorCode*)`, `void uidna_close(UIDNA*)` and
    // `int32_t uidna_nameToASCII_UTF8(const UIDNA*, const char*, int32_t, char*, int32_t, UIDNAInfo*, UErrorCode*)`.
    unsafe {
        Functions {
            open: std::mem::transmute::<Found, Open>(open),
            close: std::mem::transmute::<Found, Close>(close),
            to_ascii: std::mem::transmute::<Found, ToAscii>(to_ascii),
        }
    }
}

/// What reads the names, closed when dropped.
struct Reader(NonNull<c_void>, &'static Functions);

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: it was opened by `to_ascii` and is closed once, here.
        unsafe { (self.1.close)(self.0.as_ptr()) };
    }
}

/// The `name` of a server as the network has it: "xn--mnchen-3ya.example" for "München.example". `None` for what can be none,
/// and when Windows can't say.
#[must_use]
pub fn to_ascii(name: &str) -> Option<String> {
    let functions = FUNCTIONS.as_ref()?;
    let mut status = 0;
    // SAFETY: the call writes a number to a live local.
    let reader = unsafe { (functions.open)(AS_BROWSERS.cast_unsigned(), &raw mut status) };
    let reader = Reader(NonNull::new(reader)?, functions);
    let length = i32::try_from(name.len()).ok()?;
    let mut written = vec![0; name.len().saturating_mul(2).max(256)];
    loop {
        let mut info = UIDNAInfo {
            size: i16::try_from(size_of::<UIDNAInfo>()).ok()?,
            ..UIDNAInfo::default()
        };
        status = 0;
        // SAFETY: the reader is open. The call reads as many bytes as the live name has, writes at most as many as it is told
        // that the live buffer has, and fills two live locals.
        let needed = unsafe {
            (functions.to_ascii)(
                reader.0.as_ptr(),
                name.as_ptr(),
                length,
                written.as_mut_ptr(),
                i32::try_from(written.len()).ok()?,
                &raw mut info,
                &raw mut status,
            )
        };
        let needed = usize::try_from(needed).ok()?;
        if needed > written.len() {
            written.resize(needed, 0);
            continue;
        }
        let is_one = status <= 0 && info.errors & !LEFT_TO_THE_NETWORK.cast_unsigned() == 0;
        written.truncate(needed);
        return String::from_utf8(written).ok().filter(|_| is_one);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com;

    #[test]
    fn a_name_is_as_the_network_has_it() {
        for (name, ascii) in [
            ("example.com", "example.com"),
            ("Example.COM", "example.com"),
            ("München.example", "xn--mnchen-3ya.example"),
            // In German, and by the rules of today: not "strasse".
            ("straße.example", "xn--strae-oqa.example"),
            ("例え.テスト", "xn--r8jz45g.xn--zckzah"),
            (
                "موقع.وزارة-الاتصالات.مصر",
                "xn--4gbrim.xn----ymcbaaajlc6dj7bxne2c.xn--wgbh1c",
            ),
            ("xn--mnchen-3ya.example", "xn--mnchen-3ya.example"),
            // Wide letters, and the full stop of Chinese.
            ("ｅｘａｍｐｌｅ。com", "example.com"),
            ("a_b-.example", "a_b-.example"),
            ("a..b", "a..b"),
        ] {
            assert_eq!(to_ascii(name).as_deref(), Some(ascii), "{name}");
        }
        let long = format!("{}.example", "ü".repeat(600));
        assert!(to_ascii(&long).is_some_and(|name| name.starts_with("xn--")));
    }

    #[test]
    fn what_can_be_no_name_is_none() {
        for name in ["xn--\u{fc}", "xn--zzzzzzzzz99999.example", "a\u{200d}b", "\u{300}a"] {
            assert_eq!(to_ascii(name), None, "{name:?}");
        }
    }

    #[test]
    fn the_older_dll_has_it_too() {
        com::mta();
        for name in NAMES {
            assert!(icu::function_in(Older::Common.dll(), name).is_some());
        }
    }
}
