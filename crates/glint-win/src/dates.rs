//! How people of a region write from when to when something is, as ICU knows it. Single dates are Windows' own:
//! [`crate::locale`].

use crate::icu::{self, Found, Older};
use std::ffi::{CString, c_char, c_void};
use std::ptr::{self, NonNull};
use std::sync::LazyLock;
use windows::core::{PCSTR, s};

type Status = *mut i32;
type ForLanguageTag = unsafe extern "C" fn(*const c_char, *mut c_char, i32, *mut i32, Status) -> i32;
type Close = unsafe extern "C" fn(*mut c_void);
type OpenDate = unsafe extern "C" fn(i32, i32, *const c_char, *const u16, i32, *const u16, i32, Status) -> *mut c_void;
type ToPattern = unsafe extern "C" fn(*const c_void, i8, *mut u16, i32, Status) -> i32;
type WriteDate = unsafe extern "C" fn(*const c_void, f64, *mut u16, i32, *mut c_void, Status) -> i32;
type OpenPatterns = unsafe extern "C" fn(*const c_char, Status) -> *mut c_void;
type Skeleton = unsafe extern "C" fn(*mut c_void, *const u16, i32, *mut u16, i32, Status) -> i32;
type BestPattern = unsafe extern "C" fn(*mut c_void, *const u16, i32, i32, *mut u16, i32, Status) -> i32;
type OpenSpan = unsafe extern "C" fn(*const c_char, *const u16, i32, *const u16, i32, Status) -> *mut c_void;
type WriteSpan = unsafe extern "C" fn(*const c_void, f64, f64, *mut u16, i32, *mut c_void, Status) -> i32;

/// The functions, in the order of [`Functions`], and which of the older DLLs has each.
const NAMES: [(PCSTR, Older); 12] = [
    (s!("uloc_forLanguageTag"), Older::Common),
    (s!("udat_open"), Older::Words),
    (s!("udat_close"), Older::Words),
    (s!("udat_toPattern"), Older::Words),
    (s!("udat_format"), Older::Words),
    (s!("udatpg_open"), Older::Words),
    (s!("udatpg_close"), Older::Words),
    (s!("udatpg_getSkeleton"), Older::Words),
    (s!("udatpg_getBestPatternWithOptions"), Older::Words),
    (s!("udtitvfmt_open"), Older::Words),
    (s!("udtitvfmt_close"), Older::Words),
    (s!("udtitvfmt_format"), Older::Words),
];

/// What ICU does for dates.
struct Functions {
    for_language_tag: ForLanguageTag,
    open_date: OpenDate,
    close_date: Close,
    to_pattern: ToPattern,
    write_date: WriteDate,
    open_patterns: OpenPatterns,
    close_patterns: Close,
    skeleton: Skeleton,
    best_pattern: BestPattern,
    open_span: OpenSpan,
    close_span: Close,
    write_span: WriteSpan,
}

static FUNCTIONS: LazyLock<Option<Functions>> = LazyLock::new(|| {
    let mut found = NAMES.iter().map(|(name, older)| icu::function(*name, *older));
    as_functions(|| found.next().flatten())
});

/// The functions, as `next` gives them in the order of [`NAMES`].
fn as_functions(mut next: impl FnMut() -> Option<Found>) -> Option<Functions> {
    // SAFETY: each was looked up by the name that stands for it in `NAMES`, and the types are their documented signatures, by
    // C's calling convention: <https://unicode-org.github.io/icu-docs/apidoc/released/icu4c/>.
    unsafe {
        Some(Functions {
            for_language_tag: std::mem::transmute::<Found, ForLanguageTag>(next()?),
            open_date: std::mem::transmute::<Found, OpenDate>(next()?),
            close_date: std::mem::transmute::<Found, Close>(next()?),
            to_pattern: std::mem::transmute::<Found, ToPattern>(next()?),
            write_date: std::mem::transmute::<Found, WriteDate>(next()?),
            open_patterns: std::mem::transmute::<Found, OpenPatterns>(next()?),
            close_patterns: std::mem::transmute::<Found, Close>(next()?),
            skeleton: std::mem::transmute::<Found, Skeleton>(next()?),
            best_pattern: std::mem::transmute::<Found, BestPattern>(next()?),
            open_span: std::mem::transmute::<Found, OpenSpan>(next()?),
            close_span: std::mem::transmute::<Found, Close>(next()?),
            write_span: std::mem::transmute::<Found, WriteSpan>(next()?),
        })
    }
}

/// Something of ICU's that is closed when dropped.
struct Opened {
    pointer: NonNull<c_void>,
    close: Close,
}

impl Opened {
    /// Takes over what a function has opened. Above 0 its `status` is a fault, and below it a warning: that there is nothing
    /// special about the region, say.
    ///
    /// # Safety
    ///
    /// `pointer` is what ICU has just opened, or null, and `close` is the function that closes such a thing.
    unsafe fn new(pointer: *mut c_void, close: Close, status: i32) -> Option<Self> {
        let this = Self {
            pointer: NonNull::new(pointer)?,
            close,
        };
        (status <= 0).then_some(this)
    }

    const fn get(&self) -> *mut c_void {
        self.pointer.as_ptr()
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: by `new`'s contract it is open and this is what closes it, once, here.
        unsafe { (self.close)(self.pointer.as_ptr()) };
    }
}

/// The text that `write` writes into the room that it gets, whose length it says.
fn written(mut write: impl FnMut(*mut u16, i32, Status) -> i32) -> Option<Vec<u16>> {
    let mut text = vec![0; 128];
    loop {
        let mut status = 0;
        let needed = write(text.as_mut_ptr(), i32::try_from(text.len()).ok()?, &raw mut status);
        let needed = usize::try_from(needed).ok()?;
        if needed > text.len() {
            text.resize(needed, 0);
            continue;
        }
        text.truncate(needed);
        return (status <= 0).then_some(text);
    }
}

fn length_of(text: &[u16]) -> i32 {
    i32::try_from(text.len()).unwrap_or(i32::MAX)
}

/// How from when to when something is is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// "Thursday, December 24, 2026", and not "Dec 24, 2026".
    pub is_long: bool,
    /// Whether the hours and minutes are written too.
    pub has_time: bool,
    /// Whether the clock is in UTC, and not the person's own.
    pub is_utc: bool,
}

impl Span {
    /// From the one moment to the other as people write it in a region, and the day or the moment alone where both are the
    /// same: "Thursday, December 24, 2026, 10:00 – 11:30 AM". The moments are in milliseconds since 1970. The `locale` is as
    /// `Intl` has it, and can name the clock: "en-US-u-hc-h23". `None` when Windows can't say.
    #[must_use]
    pub fn write(self, locale: &str, begin: f64, end: f64) -> Option<String> {
        let functions = FUNCTIONS.as_ref()?;
        let writer = Writer {
            functions,
            locale: id_of(functions, locale)?,
            zone: self.is_utc.then(|| "UTC".encode_utf16().collect()),
        };
        let date = writer.date(self, clock_in(locale))?;
        let skeleton = writer.skeleton(&writer.pattern(&date)?)?;
        let span = writer.span(&skeleton)?;
        let text = writer.between(&span, begin, end)?;
        // Nothing stands between two moments that are written the same.
        let text = if text == writer.between(&span, begin, begin)? {
            writer.at(&date, begin)?
        } else {
            text
        };
        // With a mere space everywhere, as Glint has it.
        let signs = char::decode_utf16(text).map(|sign| sign.unwrap_or(char::REPLACEMENT_CHARACTER));
        Some(
            signs
                .map(|sign| {
                    if matches!(sign, '\u{202f}' | '\u{2009}') {
                        ' '
                    } else {
                        sign
                    }
                })
                .collect(),
        )
    }
}

/// The letter that stands for the hour in a pattern, by the clock that a `locale` names.
fn clock_in(locale: &str) -> Option<u16> {
    let (_, rest) = locale.split_once("-hc-")?;
    let letter = match rest.split('-').next()? {
        "h11" => 'K',
        "h12" => 'h',
        "h23" => 'H',
        "h24" => 'k',
        _ => return None,
    };
    u16::try_from(u32::from(letter)).ok()
}

const fn is_hour(letter: u16) -> bool {
    matches!(letter, 0x48 | 0x4b | 0x68 | 0x6b)
}

/// The letters of a pattern that mean something, with their places. What stands in quotes is written as it is.
fn letters_in(pattern: &[u16]) -> impl Iterator<Item = (usize, u16)> {
    let mut is_quoted = false;
    pattern.iter().copied().enumerate().filter(move |(_, letter)| {
        is_quoted ^= *letter == u16::from(b'\'');
        !is_quoted
    })
}

/// What ICU calls a locale that is written as `Intl` has it: `en_US@hours=h12`.
fn id_of(functions: &Functions, locale: &str) -> Option<CString> {
    let tag = CString::new(locale).ok()?;
    let (mut id, mut status) = (vec![0_u8; 256], 0);
    // SAFETY: the tag ends in a zero. The call writes at most as many bytes as it is told that the live buffer has, and a number
    // to a live local. Nobody asks how much of the tag it has read.
    let length = unsafe {
        let room = i32::try_from(id.len()).ok()?;
        (functions.for_language_tag)(
            tag.as_ptr(),
            id.as_mut_ptr().cast(),
            room,
            ptr::null_mut(),
            &raw mut status,
        )
    };
    id.truncate(usize::try_from(length).ok()?);
    (status <= 0 && length > 0).then(|| CString::new(id).ok()).flatten()
}

/// Writes dates for one region and one time zone.
struct Writer {
    functions: &'static Functions,
    locale: CString,
    /// The name of the zone, or nothing for that of the PC.
    zone: Option<Vec<u16>>,
}

impl Writer {
    /// The zone as ICU takes it: where its name begins, and how long that is.
    fn zone(&self) -> (*const u16, i32) {
        self.zone
            .as_ref()
            .map_or((ptr::null(), 0), |zone| (zone.as_ptr(), length_of(zone)))
    }

    /// What writes single dates so, by the clock whose hours have this `letter`.
    fn date(&self, style: Span, letter: Option<u16>) -> Option<Opened> {
        const FULL: i32 = 0;
        const MEDIUM: i32 = 2;
        const SHORT: i32 = 3;
        const NONE: i32 = -1;
        let day = if style.is_long { FULL } else { MEDIUM };
        let date = self.open_date(if style.has_time { SHORT } else { NONE }, day, None)?;
        let pattern = self.pattern(&date)?;
        let own = letters_in(&pattern)
            .map(|(_, letter)| letter)
            .find(|letter| is_hour(*letter));
        let (Some(own), Some(letter)) = (own, letter) else {
            return Some(date);
        };
        if own == letter {
            Some(date)
        } else {
            self.by_clock(&pattern, letter)
        }
    }

    /// The same as a `pattern`, but by another clock.
    fn by_clock(&self, pattern: &[u16], letter: u16) -> Option<Opened> {
        /// The hours are to have as many digits as is asked for.
        const AS_MANY_DIGITS: i32 = 1 << 11;
        const BY_PATTERN: i32 = -2;
        // Which half of the day it is follows from the clock.
        let is_half = |letter: &u16| matches!(letter, 0x61 | 0x62 | 0x42);
        let skeleton = self.skeleton(pattern)?.into_iter().filter(|letter| !is_half(letter));
        let skeleton: Vec<u16> = skeleton.map(|own| if is_hour(own) { letter } else { own }).collect();
        let (functions, mut status) = (self.functions, 0);
        // SAFETY: the locale ends in a zero. The call writes a number to a live local, and opens what `udatpg_close` closes.
        let patterns = unsafe {
            let patterns = (functions.open_patterns)(self.locale.as_ptr(), &raw mut status);
            Opened::new(patterns, functions.close_patterns, status)
        }?;
        let mut best = written(|text, room, status| {
            // SAFETY: what makes patterns is open. The call reads as many units as the live skeleton has, writes at most as many
            // as there is room for in a live buffer, and a number to a live local.
            unsafe {
                let (from, length) = (skeleton.as_ptr(), length_of(&skeleton));
                (functions.best_pattern)(patterns.get(), from, length, AS_MANY_DIGITS, text, room, status)
            }
        })?;
        let hours: Vec<usize> = letters_in(&best)
            .filter(|(_, own)| is_hour(*own))
            .map(|(at, _)| at)
            .collect();
        for at in hours {
            if let Some(own) = best.get_mut(at) {
                *own = letter;
            }
        }
        self.open_date(BY_PATTERN, BY_PATTERN, Some(&best))
    }

    fn open_date(&self, time: i32, day: i32, pattern: Option<&[u16]>) -> Option<Opened> {
        let (zone, zone_length) = self.zone();
        let (from, length) = pattern.map_or((ptr::null(), 0), |pattern| (pattern.as_ptr(), length_of(pattern)));
        let (functions, locale, mut status) = (self.functions, self.locale.as_ptr(), 0);
        // SAFETY: the locale ends in a zero. The call reads as many units as the live zone and pattern have, or none where they
        // are null. It writes a number to a live local, and opens what `udat_close` closes.
        unsafe {
            let date = (functions.open_date)(time, day, locale, zone, zone_length, from, length, &raw mut status);
            Opened::new(date, functions.close_date, status)
        }
    }

    fn pattern(&self, date: &Opened) -> Option<Vec<u16>> {
        written(|text, room, status| {
            // SAFETY: what writes dates is open. The call writes at most as many units as there is room for in a live buffer, and
            // a number to a live local.
            unsafe { (self.functions.to_pattern)(date.get(), 0, text, room, status) }
        })
    }

    /// What a pattern writes, without how: "yMMMdjm".
    fn skeleton(&self, pattern: &[u16]) -> Option<Vec<u16>> {
        written(|text, room, status| {
            // SAFETY: the call doesn't use what makes patterns. It reads as many units as the live pattern has, writes at most as
            // many as there is room for in a live buffer, and a number to a live local.
            unsafe {
                let (from, length) = (pattern.as_ptr(), length_of(pattern));
                (self.functions.skeleton)(ptr::null_mut(), from, length, text, room, status)
            }
        })
    }

    /// What writes from when to when something is.
    fn span(&self, skeleton: &[u16]) -> Option<Opened> {
        let (zone, zone_length) = self.zone();
        let (functions, locale, mut status) = (self.functions, self.locale.as_ptr(), 0);
        // SAFETY: as in `open_date`, and `udtitvfmt_close` closes this.
        unsafe {
            let (from, length) = (skeleton.as_ptr(), length_of(skeleton));
            let span = (functions.open_span)(locale, from, length, zone, zone_length, &raw mut status);
            Opened::new(span, functions.close_span, status)
        }
    }

    fn between(&self, span: &Opened, begin: f64, end: f64) -> Option<Vec<u16>> {
        written(|text, room, status| {
            // SAFETY: what writes spans is open. The call writes at most as many units as there is room for in a live buffer, and
            // a number to a live local. Nobody asks where a field stands.
            unsafe { (self.functions.write_span)(span.get(), begin, end, text, room, ptr::null_mut(), status) }
        })
    }

    fn at(&self, date: &Opened, moment: f64) -> Option<Vec<u16>> {
        written(|text, room, status| {
            // SAFETY: as in `between`.
            unsafe { (self.functions.write_date)(date.get(), moment, text, room, ptr::null_mut(), status) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com;

    const HOUR: f64 = 3_600_000.0;
    /// The 24th of December 2026, at 10 in UTC.
    const BEGIN: f64 = 1_798_106_400_000.0;

    #[test]
    fn a_span_is_written_as_people_write_it() {
        let style = Span {
            is_long: false,
            has_time: true,
            is_utc: true,
        };
        let write = |locale: &str, hours: f64| style.write(locale, BEGIN, hours.mul_add(HOUR, BEGIN)).unwrap();
        assert_eq!(
            write("en-US-u-ca-gregory-hc-h12-nu-latn", 1.5),
            "Dec 24, 2026, 10:00 – 11:30 AM"
        );
        assert_eq!(
            write("en-US-u-ca-gregory-hc-h23-nu-latn", 1.5),
            "Dec 24, 2026, 10:00 – 11:30"
        );
        assert_eq!(
            write("en-US-u-ca-gregory-hc-h12-nu-latn", 0.0),
            "Dec 24, 2026, 10:00 AM"
        );
        assert_eq!(
            write("de-DE-u-ca-gregory-hc-h23-nu-latn", 1.5),
            "24.12.2026, 10:00–11:30 Uhr"
        );
        // Over midnight, each end has its day.
        let long = write("de-DE-u-ca-gregory-hc-h23-nu-latn", 24.0);
        assert!(long.contains("24.12.2026") && long.contains("25.12.2026"), "{long}");
        // A day alone has no time.
        let style = Span {
            is_long: true,
            has_time: false,
            is_utc: true,
        };
        let write = |locale: &str| style.write(locale, BEGIN, BEGIN).unwrap();
        assert_eq!(write("en-US"), "Thursday, December 24, 2026");
        assert_eq!(write("de-DE"), "Donnerstag, 24. Dezember 2026");
    }

    #[test]
    fn the_older_dlls_have_it_too() {
        com::mta();
        for (name, older) in NAMES {
            assert!(icu::function_in(older.dll(), name).is_some());
        }
    }
}
