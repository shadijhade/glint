//! The order in which people of a language have names, as all browsers have it: by ICU. That isn't quite the order of
//! [`crate::locale`], in which Glint's own lists are.

use crate::icu::{self, Found, Older};
use std::ffi::{CString, c_char, c_void};
use std::ptr::NonNull;
use std::sync::LazyLock;
use windows::Win32::Globalization::{
    UCOL_NORMALIZATION_MODE, UCOL_NUMERIC_COLLATION, UCOL_ON, UCOL_PRIMARY, UCOL_STRENGTH, UColAttribute,
    UColAttributeValue,
};
use windows::core::{PCSTR, s};

type Open = unsafe extern "C" fn(*const c_char, *mut i32) -> *mut c_void;
type Close = unsafe extern "C" fn(*mut c_void);
type SetAttribute = unsafe extern "C" fn(*mut c_void, i32, i32, *mut i32);
type SortKey = unsafe extern "C" fn(*const c_void, *const u16, i32, *mut u8, i32) -> i32;

const NAMES: [PCSTR; 4] = [
    s!("ucol_open"),
    s!("ucol_close"),
    s!("ucol_setAttribute"),
    s!("ucol_getSortKey"),
];

/// What ICU does for the order of words.
struct Functions {
    open: Open,
    close: Close,
    set: SetAttribute,
    key: SortKey,
}

static FUNCTIONS: LazyLock<Option<Functions>> = LazyLock::new(|| {
    let [open, close, set, key] = NAMES.map(|name| icu::function(name, Older::Words));
    Some(as_functions([open?, close?, set?, key?]))
});

fn as_functions([open, close, set, key]: [Found; 4]) -> Functions {
    // SAFETY: each was looked up by the name that stands for it in `NAMES`, and these are their documented signatures, by C's
    // calling convention: `UCollator* ucol_open(const char*, UErrorCode*)`, `void ucol_close(UCollator*)`,
    // `void ucol_setAttribute(UCollator*, UColAttribute, UColAttributeValue, UErrorCode*)` and
    // `int32_t ucol_getSortKey(const UCollator*, const UChar*, int32_t, uint8_t*, int32_t)`.
    unsafe {
        Functions {
            open: std::mem::transmute::<Found, Open>(open),
            close: std::mem::transmute::<Found, Close>(close),
            set: std::mem::transmute::<Found, SetAttribute>(set),
            key: std::mem::transmute::<Found, SortKey>(key),
        }
    }
}

/// Puts names in order.
pub struct Collator {
    collator: NonNull<c_void>,
    functions: &'static Functions,
}

impl std::fmt::Debug for Collator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Collator")
    }
}

impl Collator {
    /// The order of people who speak `language` ("en", "pt-BR"). `None` when Windows doesn't have it.
    #[must_use]
    pub fn of(language: &str) -> Option<Self> {
        let functions = FUNCTIONS.as_ref()?;
        let language = CString::new(language.replace('-', "_")).ok()?;
        let mut status = 0;
        // SAFETY: the text ends in a zero and lives until the call returns, which writes a number to a live local.
        let collator = unsafe { (functions.open)(language.as_ptr(), &raw mut status) };
        let this = Self {
            collator: NonNull::new(collator)?,
            functions,
        };
        this.set(UCOL_NORMALIZATION_MODE, UCOL_ON, &mut status);
        // Above 0 is a fault, and below it a warning: that there is nothing special about the language, say.
        (status <= 0).then_some(this)
    }

    /// The same where the digits in a name are read as a number: "a2" comes before "a10".
    #[must_use]
    pub fn numeric(language: &str) -> Option<Self> {
        let (this, mut status) = (Self::of(language)?, 0);
        this.set(UCOL_NUMERIC_COLLATION, UCOL_ON, &mut status);
        (status <= 0).then_some(this)
    }

    /// The same by the letters alone: "a", "A" and "ä" have the same key, where they are one letter in the language.
    #[must_use]
    pub fn by_letters(self) -> Self {
        self.set(UCOL_STRENGTH, UCOL_PRIMARY, &mut 0);
        self
    }

    /// Sets one thing of it. After a fault that `status` tells of this does nothing, and leaves that there.
    fn set(&self, what: UColAttribute, value: UColAttributeValue, status: &mut i32) {
        // SAFETY: the collator is open, and only this thread has it. The call writes a number to a live local.
        unsafe { (self.functions.set)(self.collator.as_ptr(), what.0, value.0, status) };
    }

    /// What a name goes by. Names are in the order of their keys, and two with the same key have no order.
    #[must_use]
    pub fn key(&self, name: &str) -> Vec<u8> {
        let name: Vec<u16> = name.encode_utf16().collect();
        let Ok(length) = i32::try_from(name.len()) else {
            return Vec::new();
        };
        let mut key = vec![0; 64];
        loop {
            let room = i32::try_from(key.len()).unwrap_or(i32::MAX);
            // SAFETY: the collator is open. The call reads as many units as the live name has, and writes at most as many bytes
            // as it is told that the live buffer has.
            let needed =
                unsafe { (self.functions.key)(self.collator.as_ptr(), name.as_ptr(), length, key.as_mut_ptr(), room) };
            let needed = usize::try_from(needed).unwrap_or(0);
            let is_whole = needed <= key.len();
            key.resize(needed, 0);
            if is_whole {
                return key;
            }
        }
    }
}

impl Drop for Collator {
    fn drop(&mut self) {
        // SAFETY: the collator was opened by `of` and is closed once, here.
        unsafe { (self.functions.close)(self.collator.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com;

    fn in_order(language: &str, names: &[&str]) -> Vec<String> {
        let order = Collator::numeric(language).unwrap();
        let mut names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        names.sort_by_cached_key(|name| order.key(name));
        names
    }

    #[test]
    fn names_are_in_the_order_that_people_have_them_in() {
        let names = ["b.txt", "a10", "a2", "B.txt", "é", "e", "f", "_x", "1", "", "a 2", "Z"];
        assert_eq!(
            in_order("en", &names),
            ["", "_x", "1", "a 2", "a2", "a10", "b.txt", "B.txt", "e", "é", "f", "Z"]
        );
        let order = Collator::of("en").unwrap();
        assert!(order.key("a10") < order.key("a2") && order.key("a2") < order.key("b"));
        // One is as long as it likes.
        let long = "a".repeat(5_000);
        assert_eq!(in_order("en", &["b", &long]), [long.as_str(), "b"]);
    }

    #[test]
    fn each_language_has_an_order_of_its_own() {
        assert_eq!(in_order("en", &["z", "ä", "l", "ł", "m"]), ["ä", "l", "ł", "m", "z"]);
        assert_eq!(in_order("pl", &["z", "ł", "m", "lz"]), ["lz", "ł", "m", "z"]);
        assert_eq!(in_order("tr", &["ı", "i", "j", "h"]), ["h", "ı", "i", "j"]);
        // By how they are said, and before those of others.
        assert_eq!(in_order("zh-CN", &["中", "b", "阿"]), ["阿", "中", "b"]);
        // One that nobody speaks has that of all others.
        assert_eq!(in_order("qq-XX", &["b", "a"]), ["a", "b"]);
    }

    #[test]
    fn by_letters_alone_marks_and_capitals_make_no_difference() {
        let key = |language: &str, name: &str| Collator::numeric(language).unwrap().by_letters().key(name);
        for (one, other) in [("resume", "Résumé"), ("a2", "A2"), ("ß", "ss")] {
            assert_eq!(key("en", one), key("en", other), "{one}");
        }
        assert!(key("en", "a2") < key("en", "B1") && key("en", "a2") < key("en", "a10"));
        // In Swedish that is a letter of its own, behind z.
        assert!(key("sv", "ä") > key("sv", "z"));
    }

    #[test]
    fn the_older_dll_has_it_too() {
        com::mta();
        for name in NAMES {
            assert!(icu::function_in(Older::Words.dll(), name).is_some());
        }
    }
}
