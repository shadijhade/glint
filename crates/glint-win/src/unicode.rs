//! What Unicode says of letters, as regular expressions in browsers have it: by ICU. So `\p{Script=Greek}` and
//! `\p{Lowercase}` have a meaning, and letters that differ only in their case are known.

use crate::icu::{self, Found, Older};
use std::ffi::{CStr, CString, c_char};
use std::sync::LazyLock;
use windows::core::{PCSTR, s};

type PropertyOf = unsafe extern "C" fn(*const c_char) -> i32;
type NameOfProperty = unsafe extern "C" fn(i32, i32) -> *const c_char;
type ValueOf = unsafe extern "C" fn(i32, *const c_char) -> i32;
type NameOfValue = unsafe extern "C" fn(i32, i32, i32) -> *const c_char;
type HasProperty = unsafe extern "C" fn(i32, i32) -> i8;
type NumberOf = unsafe extern "C" fn(i32, i32) -> i32;
type HasScript = unsafe extern "C" fn(i32, i32) -> i8;
type Fold = unsafe extern "C" fn(i32, u32) -> i32;

const NAMES: [PCSTR; 8] = [
    s!("u_getPropertyEnum"),
    s!("u_getPropertyName"),
    s!("u_getPropertyValueEnum"),
    s!("u_getPropertyValueName"),
    s!("u_hasBinaryProperty"),
    s!("u_getIntPropertyValue"),
    s!("uscript_hasScript"),
    s!("u_foldCase"),
];

/// What ICU knows of letters.
struct Functions {
    property_of: PropertyOf,
    name_of_property: NameOfProperty,
    value_of: ValueOf,
    name_of_value: NameOfValue,
    has_property: HasProperty,
    number_of: NumberOf,
    has_script: HasScript,
    fold: Fold,
}

static FUNCTIONS: LazyLock<Option<Functions>> = LazyLock::new(|| {
    let mut found = NAMES.map(|name| icu::function(name, Older::Common)).into_iter();
    let mut next = || found.next().flatten();
    Some(as_functions([
        next()?,
        next()?,
        next()?,
        next()?,
        next()?,
        next()?,
        next()?,
        next()?,
    ]))
});

fn as_functions(all: [Found; 8]) -> Functions {
    let [
        property_of,
        name_of_property,
        value_of,
        name_of_value,
        has_property,
        number_of,
        has_script,
        fold,
    ] = all;
    // SAFETY: each was looked up by the name that stands for it in `NAMES`, and these are their documented signatures, by C's
    // calling convention, where enumerations and `UChar32` are `int32_t` and `UBool` is `int8_t`:
    // `UProperty u_getPropertyEnum(const char*)`, `const char* u_getPropertyName(UProperty, UPropertyNameChoice)`,
    // `int32_t u_getPropertyValueEnum(UProperty, const char*)`,
    // `const char* u_getPropertyValueName(UProperty, int32_t, UPropertyNameChoice)`,
    // `UBool u_hasBinaryProperty(UChar32, UProperty)`, `int32_t u_getIntPropertyValue(UChar32, UProperty)`,
    // `UBool uscript_hasScript(UChar32, UScriptCode)` and `UChar32 u_foldCase(UChar32, uint32_t)`.
    unsafe {
        Functions {
            property_of: std::mem::transmute::<Found, PropertyOf>(property_of),
            name_of_property: std::mem::transmute::<Found, NameOfProperty>(name_of_property),
            value_of: std::mem::transmute::<Found, ValueOf>(value_of),
            name_of_value: std::mem::transmute::<Found, NameOfValue>(name_of_value),
            has_property: std::mem::transmute::<Found, HasProperty>(has_property),
            number_of: std::mem::transmute::<Found, NumberOf>(number_of),
            has_script: std::mem::transmute::<Found, HasScript>(has_script),
            fold: std::mem::transmute::<Found, Fold>(fold),
        }
    }
}

// The numbers of ICU's `UProperty` that have a value, and that of no property.
const CATEGORY: i32 = 0x1005;
const CATEGORIES: i32 = 0x2000;
const SCRIPT: i32 = 0x100a;
const SCRIPTS: i32 = 0x7000;
const NONE: i32 = -1;

/// Those that a letter has or has not, and that JavaScript has names for. The others are ICU's own or no longer used.
const OF_LETTERS: [std::ops::RangeInclusive<i32>; 8] =
    [0..=8, 10..=11, 13..=13, 15..=33, 35..=36, 42..=43, 49..=62, 64..=64];

/// What a letter can be: `\p{Lu}`, `\p{Script=Greek}`, `\p{Emoji}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Property {
    property: i32,
    value: i32,
}

/// Whether `name` is one of those that `name_at` gives, letter for letter. ICU itself takes "latin" for "Latin".
fn is_one_of(name: &CStr, name_at: impl Fn(i32) -> *const c_char) -> bool {
    /// More names than anything has.
    const MOST: i32 = 32;
    // The first is a short one, and can be missing where there is a long one.
    (0..MOST).any(|choice| {
        let own = name_at(choice);
        // SAFETY: what isn't null is a text of ICU's own that ends in a zero and lives as long as its DLL, which stays loaded.
        !own.is_null() && unsafe { CStr::from_ptr(own) } == name
    })
}

impl Functions {
    fn property(&self, name: &CStr) -> Option<i32> {
        // SAFETY: the name ends in a zero and lives until the call returns.
        let property = unsafe { (self.property_of)(name.as_ptr()) };
        // SAFETY: the call takes any numbers, and gives null for those that stand for nothing.
        let is_right =
            property != NONE && is_one_of(name, |choice| unsafe { (self.name_of_property)(property, choice) });
        is_right.then_some(property)
    }

    fn value(&self, property: i32, name: &CStr) -> Option<i32> {
        // SAFETY: the name ends in a zero and lives until the call returns.
        let value = unsafe { (self.value_of)(property, name.as_ptr()) };
        let name_at = |choice| {
            // SAFETY: the call takes any numbers, and gives null for those that stand for nothing.
            unsafe { (self.name_of_value)(property, value, choice) }
        };
        (value != NONE && is_one_of(name, name_at)).then_some(value)
    }
}

impl Property {
    /// The one that JavaScript calls so in `\p{name}` or `\p{name=value}`. `None` when there is none, or no ICU.
    #[must_use]
    pub fn of(name: &str, value: Option<&str>) -> Option<Self> {
        let functions = FUNCTIONS.as_ref()?;
        let name = CString::new(name).ok()?;
        let Some(value) = value else {
            if let Some(value) = functions.value(CATEGORIES, &name) {
                return Some(Self {
                    property: CATEGORIES,
                    value,
                });
            }
            let property = functions.property(&name)?;
            let is_known = OF_LETTERS.iter().any(|some| some.contains(&property));
            return is_known.then_some(Self { property, value: 1 });
        };
        let (property, value) = (functions.property(&name)?, CString::new(value).ok()?);
        // The names of scripts are the same where a letter can have several.
        let (property, named) = match property {
            CATEGORY => (CATEGORIES, CATEGORIES),
            SCRIPT | SCRIPTS => (property, SCRIPT),
            _ => return None,
        };
        let value = functions.value(named, &value)?;
        Some(Self { property, value })
    }

    /// Whether the letter with this number has it.
    #[must_use]
    pub fn is_of(self, letter: u32) -> bool {
        let (Some(functions), Ok(letter)) = (FUNCTIONS.as_ref(), i32::try_from(letter)) else {
            return false;
        };
        // SAFETY: these take any numbers, and say no for those that stand for no letter.
        unsafe {
            match self.property {
                CATEGORIES => {
                    let own = (functions.number_of)(letter, CATEGORY);
                    1_i32
                        .checked_shl(own.cast_unsigned())
                        .is_some_and(|own| own & self.value != 0)
                }
                SCRIPT => (functions.number_of)(letter, SCRIPT) == self.value,
                SCRIPTS => (functions.has_script)(letter, self.value) != 0,
                property => (functions.has_property)(letter, property) != 0,
            }
        }
    }
}

/// The letter that stands for all that differ from this one only in their case: "k" for "K" and for the sign of Kelvin.
#[must_use]
pub fn folded(letter: u32) -> u32 {
    let own = FUNCTIONS.as_ref().zip(i32::try_from(letter).ok());
    // SAFETY: the call takes any number, and gives those back that stand for no letter. 0 is its usual way.
    let folded = own.map(|(functions, letter)| unsafe { (functions.fold)(letter, 0) });
    folded.and_then(|folded| u32::try_from(folded).ok()).unwrap_or(letter)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(name: &str, value: Option<&str>, letter: char) -> bool {
        let property = Property::of(name, value).unwrap_or_else(|| panic!("no {name} {value:?}"));
        property.is_of(letter.into())
    }

    #[test]
    fn letters_are_what_unicode_says_of_them() {
        assert!(is("Lu", None, 'A') && !is("Lu", None, 'a') && is("Uppercase_Letter", None, 'Ä'));
        assert!(is("L", None, 'ß') && is("Letter", None, 'ש') && !is("L", None, '1'));
        assert!(is("N", None, '٣') && is("Nd", None, '٣') && !is("Nd", None, '½'));
        assert!(is("General_Category", Some("Lo"), 'ع') && is("gc", Some("Other_Letter"), '字'));
        assert!(is("Script", Some("Greek"), 'Ω') && is("sc", Some("Grek"), 'ω') && !is("Script", Some("Latin"), 'Ω'));
        assert!(is("Emoji", None, '😀') && is("White_Space", None, '\u{3000}') && is("Alphabetic", None, 'ª'));
        // A sign that several scripts share.
        assert!(is("Script_Extensions", Some("Arabic"), '،') && !is("Script", Some("Arabic"), '،'));
    }

    #[test]
    fn a_name_has_to_be_written_as_it_is() {
        for (name, value) in [
            ("lu", None),
            ("letter", None),
            ("Greek", None),
            ("Script", None),
            ("Script", Some("greek")),
            ("script", Some("Greek")),
            ("Script", Some("Gree\0k")),
            ("Block", Some("Arrows")),
            ("Lowercase", Some("Yes")),
            ("NFD_Inert", None),
            ("Hyphen", None),
            ("", None),
        ] {
            assert_eq!(Property::of(name, value), None, "{name} {value:?}");
        }
    }

    #[test]
    fn letters_that_differ_in_their_case_are_one() {
        let folded = |letter: char| char::from_u32(folded(letter.into())).unwrap();
        assert_eq!("Kk\u{212a}ſSΣςß".chars().map(folded).collect::<String>(), "kkkssσσß");
        assert_eq!(folded('\u{1e9e}'), 'ß');
        assert_eq!(super::folded(0xd800), 0xd800);
    }
}
