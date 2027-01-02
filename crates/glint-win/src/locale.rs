//! Locales: their settings, the dates and times they write, the order they sort text in, the code pages of text that
//! isn't Unicode, the letters that Unicode's characters stand for, and the user's display languages.

use crate::error::{CallError, Named};
use std::cmp::Ordering;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::{
    COMPARE_STRING_FLAGS, CP_OEMCP, CSTR_EQUAL, CSTR_GREATER_THAN, CSTR_LESS_THAN, CompareStringEx, DATE_LONGDATE,
    ENUM_DATE_FORMATS_FLAGS, GetACP, GetDateFormatEx, GetLocaleInfoEx, GetNumberFormatEx, GetOEMCP, GetTimeFormatEx,
    GetUserPreferredUILanguages, LINGUISTIC_IGNORECASE, LINGUISTIC_IGNOREDIACRITIC, LOCALE_ICALENDARTYPE,
    LOCALE_SDECIMAL, LOCALE_SGROUPING, LOCALE_SLONGDATE, LOCALE_SNAME, LOCALE_STHOUSAND, LOCALE_STIMEFORMAT,
    MUI_LANGUAGE_NAME, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar, NORM_FORM, NUMBERFMTW, NormalizationC,
    NormalizationD, NormalizationKC, NormalizationKD, NormalizeString, SORT_DIGITSASNUMBERS, SORT_STRINGSORT,
    TIME_FORMAT_FLAGS, TIME_NOSECONDS,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// Case and accents ignored, and digits read as numbers.
const BASE_NUMERIC: COMPARE_STRING_FLAGS =
    COMPARE_STRING_FLAGS(LINGUISTIC_IGNORECASE.0 | LINGUISTIC_IGNOREDIACRITIC.0 | SORT_DIGITSASNUMBERS.0);

/// Case and accents ignored, and hyphens and apostrophes read as any other sign, not passed over.
const BASE_SIGNS: COMPARE_STRING_FLAGS =
    COMPARE_STRING_FLAGS(LINGUISTIC_IGNORECASE.0 | LINGUISTIC_IGNOREDIACRITIC.0 | SORT_STRINGSORT.0);

/// `LCMAP_SORTKEY`: the answer is the text's sort key, in bytes.
const LCMAP_SORTKEY: u32 = 0x400;

#[link(name = "kernel32")]
unsafe extern "system" {
    // Declared here for its destination, which for a sort key is bytes (the `windows` crate's takes UTF-16).
    fn LCMapStringEx(
        locale: *const u16,
        flags: u32,
        source: *const u16,
        source_len: i32,
        dest: *mut u8,
        dest_len: i32,
        version: *const std::ffi::c_void,
        reserved: *const std::ffi::c_void,
        sort_handle: isize,
    ) -> i32;
}

/// Why a locale couldn't answer.
#[derive(Debug, thiserror::Error)]
pub enum LocaleError {
    /// The text is longer than Windows takes, `i32::MAX` units.
    #[error("the text is too long for Windows")]
    TooLong,
    /// Windows' answer isn't valid UTF-16.
    #[error("Windows' answer isn't valid UTF-16")]
    NotUtf16,
    /// A call to Windows failed.
    #[error(transparent)]
    Call(#[from] CallError),
}

/// A setting of a locale, as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// The sizes of a whole number's digit groups from the right, as "3;2;0" (`LOCALE_SGROUPING`).
    DigitGrouping,
    /// What goes between digit groups, as "," (`LOCALE_STHOUSAND`).
    DigitSeparator,
    /// What goes before a number's decimals, as "." (`LOCALE_SDECIMAL`).
    DecimalMark,
    /// The picture of the long date, as "dddd, MMMM d, yyyy" (`LOCALE_SLONGDATE`).
    LongDatePicture,
    /// The picture of a time of day, as "h:mm:ss tt" or "HH:mm:ss" (`LOCALE_STIMEFORMAT`).
    TimePicture,
    /// The number of its calendar, as "1" for the one that most have (`LOCALE_ICALENDARTYPE`).
    Calendar,
    /// Its own name, as "en-US" (`LOCALE_SNAME`).
    Name,
}

/// Whether a time of day is written with its seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seconds {
    /// With its seconds.
    Shown,
    /// Without them.
    Hidden,
}

/// A calendar date and a time of day, for a locale to write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    /// The year, as 2026.
    pub year: u16,
    /// 1 for January.
    pub month: u16,
    /// 0 for Sunday.
    pub day_of_week: u16,
    /// 1 for the first of the month.
    pub day: u16,
    /// 0 to 23.
    pub hour: u16,
    /// 0 to 59.
    pub minute: u16,
    /// 0 to 59.
    pub second: u16,
}

impl From<&SYSTEMTIME> for Moment {
    fn from(time: &SYSTEMTIME) -> Self {
        Self {
            year: time.wYear,
            month: time.wMonth,
            day_of_week: time.wDayOfWeek,
            day: time.wDay,
            hour: time.wHour,
            minute: time.wMinute,
            second: time.wSecond,
        }
    }
}

impl Moment {
    fn system_time(&self) -> SYSTEMTIME {
        SYSTEMTIME {
            wYear: self.year,
            wMonth: self.month,
            wDayOfWeek: self.day_of_week,
            wDay: self.day,
            wHour: self.hour,
            wMinute: self.minute,
            wSecond: self.second,
            wMilliseconds: 0,
        }
    }
}

/// A date picture in Windows' letters, as "MMM d, yyyy", made once to write many dates with.
#[derive(Clone, Debug)]
pub struct DatePicture(HSTRING);

impl DatePicture {
    /// The picture `picture`: `d`, `M` and `y` for the date's fields, and text in single quotes as it is.
    #[must_use]
    pub fn new(picture: &str) -> Self {
        Self(HSTRING::from(picture))
    }
}

/// A locale: one by name, or the user's own, which is the default.
#[derive(Clone, Debug, Default)]
pub struct Locale(Option<HSTRING>);

impl Locale {
    /// The locale called `name`, such as "en-US" or "ar-SA", or the user's own for `None`.
    #[must_use]
    pub fn new(name: Option<&str>) -> Self {
        Self(name.map(HSTRING::from))
    }

    /// The name as Windows' calls take it: null for the user's own locale.
    fn name(&self) -> PCWSTR {
        self.0.as_ref().map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr()))
    }

    /// The locale's `setting`.
    ///
    /// # Errors
    ///
    /// When Windows doesn't know the locale, or its answer isn't valid UTF-16.
    pub fn setting(&self, setting: Setting) -> Result<String, LocaleError> {
        let kind = match setting {
            Setting::DigitGrouping => LOCALE_SGROUPING,
            Setting::DigitSeparator => LOCALE_STHOUSAND,
            Setting::DecimalMark => LOCALE_SDECIMAL,
            Setting::LongDatePicture => LOCALE_SLONGDATE,
            Setting::TimePicture => LOCALE_STIMEFORMAT,
            Setting::Calendar => LOCALE_ICALENDARTYPE,
            Setting::Name => LOCALE_SNAME,
        };
        read_text("GetLocaleInfoEx", |buffer| {
            // SAFETY: the name is null or a string ending in a zero that `self` keeps alive, and the call writes at
            // most the length of `buffer`, which goes with it.
            unsafe { GetLocaleInfoEx(self.name(), kind, buffer) }
        })
    }

    /// `moment`'s date, written by `picture`.
    ///
    /// # Errors
    ///
    /// When Windows doesn't know the locale, or its answer isn't valid UTF-16.
    pub fn date(&self, moment: &Moment, picture: &DatePicture) -> Result<String, LocaleError> {
        let time = moment.system_time();
        read_text("GetDateFormatEx", |buffer| {
            // SAFETY: `time` lives across the call, and the name and `picture` are null or strings ending in a zero
            // that outlive it. The calendar is null for the default one. The call writes at most the length of
            // `buffer`, which goes with it.
            unsafe {
                GetDateFormatEx(
                    self.name(),
                    ENUM_DATE_FORMATS_FLAGS(0),
                    Some(&raw const time),
                    &picture.0,
                    buffer,
                    PCWSTR::null(),
                )
            }
        })
    }

    /// `moment`'s date in the locale's long form, as "Saturday, October 3, 2026" in en-US.
    ///
    /// # Errors
    ///
    /// When Windows doesn't know the locale, or its answer isn't valid UTF-16.
    pub fn long_date(&self, moment: &Moment) -> Result<String, LocaleError> {
        let time = moment.system_time();
        read_text("GetDateFormatEx", |buffer| {
            // SAFETY: `time` lives across the call, and the name is null or a string ending in a zero that `self`
            // keeps alive. The picture and the calendar are null. The call writes at most the length of `buffer`,
            // which goes with it.
            unsafe {
                GetDateFormatEx(
                    self.name(),
                    DATE_LONGDATE,
                    Some(&raw const time),
                    PCWSTR::null(),
                    buffer,
                    PCWSTR::null(),
                )
            }
        })
    }

    /// The picture of the locale's short date: that of its long one without the weekday and with the month's name
    /// shortened, so en-US has "Oct 3, 2026" and en-GB "3 Oct 2026". If Windows has no long one, "MMM d, yyyy".
    #[must_use]
    pub fn short_date_picture(&self) -> DatePicture {
        let picture = self
            .setting(Setting::LongDatePicture)
            .ok()
            .map(|long| short_picture(&long))
            .filter(|picture| !picture.is_empty())
            .unwrap_or_else(|| "MMM d, yyyy".to_owned());
        DatePicture::new(&picture)
    }

    /// `moment`'s time of day in the locale's own format, as "9:31 PM" in en-US.
    ///
    /// # Errors
    ///
    /// When Windows doesn't know the locale, or its answer isn't valid UTF-16.
    pub fn time(&self, moment: &Moment, seconds: Seconds) -> Result<String, LocaleError> {
        let flags = match seconds {
            Seconds::Shown => TIME_FORMAT_FLAGS::default(),
            Seconds::Hidden => TIME_NOSECONDS,
        };
        let time = moment.system_time();
        read_text("GetTimeFormatEx", |buffer| {
            // SAFETY: `time` lives across the call, and the name is null or a string ending in a zero that `self`
            // keeps alive. The picture is null. The call writes at most the length of `buffer`, which goes with it.
            unsafe { GetTimeFormatEx(self.name(), flags, Some(&raw const time), PCWSTR::null(), buffer) }
        })
    }

    /// `digits`, a whole number in ASCII digits, with `separator` between the groups that `grouping` gives in
    /// `NUMBERFMT`'s form (32 for "3;2;0"), as Windows formats numbers.
    ///
    /// # Errors
    ///
    /// When Windows doesn't know the locale, refuses the digits, or its answer isn't valid UTF-16.
    pub fn group_digits(&self, digits: &str, separator: &str, grouping: u32) -> Result<String, LocaleError> {
        let mut decimal = crate::text::wide(".");
        let mut separator = crate::text::wide(separator);
        let format = NUMBERFMTW {
            NumDigits: 0,
            LeadingZero: 0,
            Grouping: grouping,
            lpDecimalSep: PWSTR(decimal.as_mut_ptr()),
            lpThousandSep: PWSTR(separator.as_mut_ptr()),
            NegativeOrder: 0,
        };
        let value = HSTRING::from(digits);
        read_text("GetNumberFormatEx", |buffer| {
            // SAFETY: `format` points at the two separator buffers, which end in a zero and live until the call
            // returns, and the name and `value` are null or strings ending in a zero that outlive it. The call writes
            // at most the length of `buffer`, which goes with it.
            unsafe { GetNumberFormatEx(self.name(), 0, &value, Some(&raw const format), buffer) }
        })
    }

    /// How `a` and `b` compare with case and accents ignored and digits read as numbers, as people order names.
    ///
    /// # Errors
    ///
    /// [`LocaleError::TooLong`] for text longer than Windows takes, and [`LocaleError::Call`] when Windows doesn't
    /// know the locale.
    pub fn compare_base_numeric(&self, a: &str, b: &str) -> Result<Ordering, LocaleError> {
        self.compare_with(BASE_NUMERIC, a, b)
    }

    /// How `a` and `b` compare by these `flags`.
    ///
    /// # Errors
    ///
    /// As [`compare_base_numeric`](Self::compare_base_numeric).
    fn compare_with(&self, flags: COMPARE_STRING_FLAGS, a: &str, b: &str) -> Result<Ordering, LocaleError> {
        let (a, b): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
        // The `windows` crate's wrapper passes each length as an i32 and panics past it.
        if i32::try_from(a.len()).is_err() || i32::try_from(b.len()).is_err() {
            return Err(LocaleError::TooLong);
        }
        // SAFETY: both strings go as slices with their lengths, the name is null or a string ending in a zero that
        // `self` keeps alive, and the reserved parameters are null as documented.
        match unsafe { CompareStringEx(self.name(), flags, &a, &b, None, None, None) } {
            CSTR_LESS_THAN => Ok(Ordering::Less),
            CSTR_EQUAL => Ok(Ordering::Equal),
            CSTR_GREATER_THAN => Ok(Ordering::Greater),
            _ => Err(CallError::last("CompareStringEx").into()),
        }
    }

    /// How `a` and `b` compare as words in a dictionary: by their letters, then by the accents on them, then by their case.
    /// Every sign counts, and digits are signs too.
    ///
    /// # Errors
    ///
    /// As [`compare_base_numeric`](Self::compare_base_numeric).
    pub fn compare(&self, a: &str, b: &str) -> Result<Ordering, LocaleError> {
        self.compare_with(SORT_STRINGSORT, a, b)
    }

    /// What [`compare_base_numeric`](Self::compare_base_numeric) goes by, made once for a text: two texts' keys
    /// compare as plain bytes the way the texts compare, as Windows says of `LCMapStringEx`'s sort keys made with
    /// `CompareStringEx`'s flags. Empty for empty text.
    ///
    /// # Errors
    ///
    /// [`LocaleError::TooLong`] for text longer than Windows takes, and [`LocaleError::Call`] when Windows doesn't
    /// know the locale.
    pub fn sort_key(&self, text: &str) -> Result<Vec<u8>, LocaleError> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return Ok(Vec::new());
        }
        let mut key = vec![0u8; self.key_into(&wide, BASE_NUMERIC, &mut [])?];
        let written = self.key_into(&wide, BASE_NUMERIC, &mut key)?;
        key.truncate(written);
        Ok(key)
    }

    /// Where `character` alone sorts: two characters' weights compare as plain bytes the way the characters do, with case,
    /// accents and widths ignored, so that é weighs what e does. A sign weighs less than a digit, and a digit less
    /// than a letter. Empty for a character that sorting passes over, such as a joiner.
    ///
    /// # Errors
    ///
    /// [`LocaleError::Call`] when Windows doesn't know the locale.
    pub fn weight(&self, character: char) -> Result<Vec<u8>, LocaleError> {
        // One character's key is about 20 bytes long at most.
        let mut key = [0u8; 128];
        let written = self.key_into(character.encode_utf16(&mut [0; 2]), BASE_SIGNS, &mut key)?;
        // The weight ends at the first 1. What tells accents, case and widths apart comes after it.
        Ok(key
            .iter()
            .take(written)
            .copied()
            .take_while(|&byte| byte != 1)
            .collect())
    }

    /// Writes the sort key of `text` with `flags` into `key`, or with an empty `key` only asks for its size: how many
    /// bytes that is.
    ///
    /// # Errors
    ///
    /// [`LocaleError::TooLong`] for text longer than Windows takes, and [`LocaleError::Call`] when Windows doesn't
    /// know the locale, or `key` is too short.
    fn key_into(&self, text: &[u16], flags: COMPARE_STRING_FLAGS, key: &mut [u8]) -> Result<usize, LocaleError> {
        let length = i32::try_from(text.len()).map_err(|_| LocaleError::TooLong)?;
        let room = i32::try_from(key.len()).map_err(|_| LocaleError::TooLong)?;
        // SAFETY: the source goes with its length and the destination with its own, null with 0 to ask for the size;
        // the name is null or a string ending in a zero that `self` keeps alive, and the reserved parameters are null
        // as documented.
        let written = unsafe {
            LCMapStringEx(
                self.name().0,
                LCMAP_SORTKEY | flags.0,
                text.as_ptr(),
                length,
                if key.is_empty() {
                    std::ptr::null_mut()
                } else {
                    key.as_mut_ptr()
                },
                room,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };
        match usize::try_from(written) {
            Ok(written @ 1..) => Ok(written),
            _ => Err(CallError::last("LCMapStringEx").into()),
        }
    }
}

/// Turns a long-date picture ("dddd, MMMM d, yyyy") into the short one ("MMM d, yyyy"). The weekday, a run of
/// three or more `d`, is removed with its separator, and a full month name (`MMMM`) becomes `MMM`.
/// Text in single quotes is literal and unchanged.
fn short_picture(long: &str) -> String {
    let mut chars: Vec<char> = long.chars().collect();
    // A pattern letter is a date field. Anything else, including quotes, is a separator or literal text.
    let is_separator = |c: char| !c.is_alphabetic() && c != '\'';
    // Weekday: find the first run of d's outside quotes that is three or longer.
    let mut in_quote = false;
    let mut weekday = None;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' {
            in_quote = !in_quote;
        } else if !in_quote && chars[i] == 'd' {
            let mut end = i;
            while end < chars.len() && chars[end] == 'd' {
                end += 1;
            }
            if end - i >= 3 {
                weekday = Some((i, end));
                break;
            }
            i = end;
            continue;
        }
        i += 1;
    }
    if let Some((start, end)) = weekday {
        let mut after = end;
        while after < chars.len() && is_separator(chars[after]) {
            after += 1;
        }
        if after < chars.len() {
            chars.drain(start..after);
            // Between two texts, as in Thai, it leaves their quotation marks side by side, and those say that there is one.
            if start > 0 && chars[start - 1] == '\'' && chars[start] == '\'' {
                chars.drain(start - 1..=start);
            }
        } else {
            // The weekday ends the picture: drop the separator before it instead.
            let mut before = start;
            while before > 0 && is_separator(chars[before - 1]) {
                before -= 1;
            }
            chars.truncate(before);
        }
    }
    // Month: a run of four or more M's outside quotes becomes MMM.
    let mut out = String::new();
    let mut in_quote = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            in_quote = !in_quote;
        } else if !in_quote && c == 'M' {
            let mut end = i;
            while end < chars.len() && chars[end] == 'M' {
                end += 1;
            }
            out.push_str(&"M".repeat((end - i).min(3)));
            i = end;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// The text a call writes into a buffer: in one on the stack, which holds any date, time or setting in practice, or
/// failing that in one of the length the call asks for.
///
/// `call` writes into the buffer it is given, or with `None` says how many units it needs. Either way it returns a
/// count that includes the closing zero, and 0 when it fails, with the error left as the thread's last error.
///
/// # Errors
///
/// The error of `call`, named `name`, and [`LocaleError::NotUtf16`] when the text isn't valid UTF-16.
fn read_text(name: &'static str, call: impl Fn(Option<&mut [u16]>) -> i32) -> Result<String, LocaleError> {
    let mut stack = [0u16; 128];
    if let Ok(written @ 1..) = usize::try_from(call(Some(&mut stack))) {
        return text(&stack, written);
    }
    let needed = usize::try_from(call(None)).unwrap_or(0);
    if needed == 0 {
        return Err(CallError::last(name).into());
    }
    let mut buffer = vec![0u16; needed];
    match usize::try_from(call(Some(&mut buffer))) {
        Ok(written @ 1..) => text(&buffer, written),
        _ => Err(CallError::last(name).into()),
    }
}

/// The code page of programs that aren't Unicode, such as 1252 in Western Europe, which old files on this PC were most
/// likely saved in.
#[must_use]
pub fn ansi_code_page() -> u32 {
    // SAFETY: the call takes nothing and returns a number.
    unsafe { GetACP() }
}

/// The code page of the console and of DOS, such as 437 or 850, which old zip files' names are written in.
#[must_use]
pub fn oem_code_page() -> u32 {
    // SAFETY: the call takes nothing and returns a number.
    unsafe { GetOEMCP() }
}

/// `bytes` read as text in the code page `oem_code_page` names. `None` when Windows can't read them.
#[must_use]
pub fn from_oem(bytes: &[u8]) -> Option<OsString> {
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    // SAFETY: the input goes as a slice, and with no output buffer the call only measures.
    let len = unsafe { MultiByteToWideChar(CP_OEMCP, flags, bytes, None) };
    let len = usize::try_from(len).ok().filter(|&n| n > 0)?;
    let mut wide = vec![0u16; len];
    // SAFETY: the output slice is the `len` units the first call asked for.
    let written = unsafe { MultiByteToWideChar(CP_OEMCP, flags, bytes, Some(&mut wide)) };
    written_text(wide, written)
}

/// `wide` as text, cut to the `written` units the call reported: `None` when it wrote none, as it does on failure.
fn written_text(mut wide: Vec<u16>, written: i32) -> Option<OsString> {
    let written = usize::try_from(written).ok().filter(|&n| n > 0)?;
    wide.truncate(written);
    Some(OsString::from_wide(&wide))
}

/// The first `written` units of `buffer` as text, less the closing zero that the count includes.
///
/// # Errors
///
/// When they aren't valid UTF-16.
fn text(buffer: &[u16], written: usize) -> Result<String, LocaleError> {
    let length = written.min(buffer.len()).saturating_sub(1);
    String::from_utf16(&buffer[..length]).map_err(|_| LocaleError::NotUtf16)
}

/// `text` with each character that only stands for others written as those, which is Unicode's normalization form KC:
/// the "ﬁ" that fonts have as one sign as "fi", and the form that an Arabic letter takes at a word's end as the letter.
///
/// # Errors
///
/// When `text` is too long for Windows, or Windows can't normalize it.
pub fn compatible(text: &str) -> Result<String, LocaleError> {
    normalized(text, NormalizationKC)
}

/// `text` without the marks above and below its letters: "Médiathèque" as "Mediatheque". One that Windows can't take apart
/// is as it was.
#[must_use]
pub fn without_marks(text: &str) -> String {
    let is_mark = |c: char| matches!(c, '\u{0300}'..='\u{036F}');
    normalized(text, NormalizationD).map_or_else(|_| text.to_owned(), |apart| apart.replace(is_mark, ""))
}

/// `text` with each marked letter as the letter and then its mark, which is how a Mac writes names: "é" as "e" and U+0301.
/// None where that is the same text.
#[must_use]
pub fn decomposed(text: &str) -> Option<String> {
    let apart = (!text.is_ascii()).then(|| normalized(text, NormalizationD))?;
    apart.ok().filter(|apart| apart != text)
}

/// `text` with each marked letter as the letter and then its marks, which is Unicode's form D: "é" as "e" and U+0301. One
/// that Windows can't take apart is as it was.
#[must_use]
pub fn apart(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    normalized(text, NormalizationD).unwrap_or_else(|_| text.to_owned())
}

/// `text` with each letter and the marks on it as one where there is such a letter, which is Unicode's form C: "e" and U+0301
/// as "é". One that Windows can't put together is as it was.
#[must_use]
pub fn together(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    normalized(text, NormalizationC).unwrap_or_else(|_| text.to_owned())
}

/// `text` with each letter taken apart as far as its meaning allows, which is Unicode's form KD: "é" as "e" and U+0301,
/// and also "ﬁ" as "fi" and "①" as "1". One that Windows can't take apart is as it was.
#[must_use]
pub fn apart_by_meaning(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    normalized(text, NormalizationKD).unwrap_or_else(|_| text.to_owned())
}

/// `text` in one of Unicode's normalization forms.
///
/// # Errors
///
/// When it is too long for Windows, or Windows can't normalize it.
fn normalized(text: &str, form: NORM_FORM) -> Result<String, LocaleError> {
    /// The most units that one unit becomes: U+FDFA is a whole phrase of Arabic.
    const MOST: usize = 18;
    let source: Vec<u16> = text.encode_utf16().collect();
    if source.is_empty() {
        return Ok(String::new());
    }
    let room = source.len().saturating_mul(MOST);
    i32::try_from(room).map_err(|_| LocaleError::TooLong)?;
    let mut buffer = vec![0u16; room];
    // SAFETY: both slices go with their lengths, which fit an `i32`, and the call writes within the second.
    let written = unsafe { NormalizeString(form, &source, Some(&mut buffer)) };
    match usize::try_from(written) {
        // With the length given, the text has no closing zero.
        Ok(written @ 1..) => String::from_utf16(&buffer[..written.min(room)]).map_err(|_| LocaleError::NotUtf16),
        _ => Err(CallError::last("NormalizeString").into()),
    }
}

/// The display languages of the user this process runs as, the preferred first, as "zh-CN" and "en-US".
///
/// # Errors
///
/// When Windows can't say.
pub fn user_languages() -> Result<Vec<String>, CallError> {
    let mut count = 0;
    let mut length = 0;
    // SAFETY: with no buffer the call only writes the count and the length the list needs, to locals.
    unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &raw mut count, None, &raw mut length) }
        .named("GetUserPreferredUILanguages")?;
    if length == 0 {
        return Ok(Vec::new());
    }
    let mut list = vec![0u16; length as usize];
    // SAFETY: `list` holds the `length` units the call asked for, writes at most that many, and outlives the call.
    unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &raw mut count,
            Some(PWSTR(list.as_mut_ptr())),
            &raw mut length,
        )
    }
    .named("GetUserPreferredUILanguages")?;
    Ok(names(&list))
}

/// The names in a list of names that each end in a zero, the last followed by one more zero.
#[expect(clippy::disallowed_methods, reason = "language names such as `en-US` are text")]
fn names(list: &[u16]) -> Vec<String> {
    list.split(|&unit| unit == 0)
        .take_while(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A writing call that failed reports nothing, which is not an empty name.
    #[test]
    fn a_failed_oem_conversion_gives_no_text() {
        assert_eq!(written_text(vec![0x41; 3], 0), None, "the call failed");
        assert_eq!(written_text(vec![0x41, 0x42, 0x43], 2), Some("AB".into()));
    }

    #[test]
    fn a_letter_and_its_mark_are_one_and_can_be_two() {
        let (one, two) = ("caf\u{e9} \u{ac00}", "cafe\u{301} \u{1100}\u{1161}");
        assert_eq!((together(two).as_str(), apart(one).as_str()), (one, two));
        assert_eq!((together(one).as_str(), together("plain").as_str()), (one, "plain"));
    }

    #[test]
    fn this_windows_has_code_pages_for_text_that_isnt_unicode() {
        assert!(ansi_code_page() > 0 && oem_code_page() > 0);
        // Every OEM code page has ASCII as its first half.
        assert_eq!(from_oem(b"plain text"), Some("plain text".into()));
        assert_eq!(from_oem(b""), None);
    }

    #[test]
    fn short_pictures_drop_the_weekday_and_shorten_the_month() {
        assert_eq!(short_picture("dddd, MMMM d, yyyy"), "MMM d, yyyy");
        assert_eq!(short_picture("dddd, d MMMM yyyy"), "d MMM yyyy");
        assert_eq!(short_picture("dddd, d. MMMM yyyy"), "d. MMM yyyy");
        assert_eq!(short_picture("dddd d 'de' MMMM 'de' yyyy"), "d 'de' MMM 'de' yyyy");
        // The weekday at the end takes the separator before it.
        assert_eq!(short_picture("d MMMM yyyy, dddd"), "d MMM yyyy");
        // Quoted text is literal: a quoted "dddd" and "MMMM" stay.
        assert_eq!(short_picture("'dddd' MMMM d"), "'dddd' MMM d");
        // Thai has a text before the weekday and one after it, which are one word without it.
        assert_eq!(short_picture("'วัน'dddd'ที่' d MMMM yyyy"), "'วันที่' d MMM yyyy");
        assert_eq!(short_picture("yyyy MMM d"), "yyyy MMM d");
        assert_eq!(short_picture(""), "");
    }

    #[test]
    fn words_are_in_the_order_of_a_dictionary() {
        let locale = Locale::new(Some("en-US"));
        let mut words = ["Zoo", "a-b", "résumé", "ab", "Resume", "resume", "a b", "10", "9", "A"];
        words.sort_by(|a, b| locale.compare(a, b).expect("Windows compares"));
        assert_eq!(
            words,
            ["10", "9", "A", "a-b", "a b", "ab", "resume", "Resume", "résumé", "Zoo"]
        );
        let when = Moment {
            year: 2026,
            month: 10,
            day: 3,
            ..Moment::default()
        };
        let day = locale.date(&when, &locale.short_date_picture());
        assert_eq!(day.expect("Windows writes a date"), "Oct 3, 2026");
    }

    #[test]
    fn characters_that_stand_for_others_are_written_as_those() {
        let compatible = |text| compatible(text).expect("Windows normalizes text");
        assert_eq!(compatible("of\u{FB01}ce"), "office");
        // Arabic's letters as a font draws them: at a word's start, in its middle and at its end, and two as one sign.
        assert_eq!(compatible("\u{FEE3}\u{FEE0}\u{FED2}"), "ملف");
        assert_eq!(compatible("\u{FEFB}"), "لا");
        assert_eq!(compatible("\u{FDFA}"), "صلى الله عليه وسلم");
        // Other text stays as it is, beyond the first 65,536 characters too.
        assert_eq!(compatible("a café 公司 \u{1F600}"), "a café 公司 \u{1F600}");
        assert_eq!(compatible(""), "");
    }

    #[test]
    fn letters_lose_the_marks_on_them() {
        assert_eq!(
            without_marks("Médiathèque, Zdj\u{0119}cia, a\u{0308}"),
            "Mediatheque, Zdjecia, a"
        );
        // One that is a letter of its own stays, and so does what isn't written with letters.
        assert_eq!(without_marks("Größe 公司 \u{1F600}"), "Große 公司 \u{1F600}");
        assert_eq!(without_marks(""), "");
        assert_eq!(decomposed("Übersicht").as_deref(), Some("U\u{0308}bersicht"));
        assert_eq!(decomposed("U\u{0308}bersicht"), None);
        assert_eq!(decomposed("report"), None);
    }

    /// A call that writes `text` and its closing zero into a buffer with room for them, says how long a buffer it
    /// needs when given none, and fails, as Windows does, when the buffer is too short.
    fn writes(text: &str) -> impl Fn(Option<&mut [u16]>) -> i32 {
        let units: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        move |buffer| {
            let needed = i32::try_from(units.len()).unwrap_or(i32::MAX);
            match buffer {
                None => needed,
                Some(buffer) if buffer.len() < units.len() => 0,
                Some(buffer) => {
                    buffer[..units.len()].copy_from_slice(&units);
                    needed
                }
            }
        }
    }

    #[test]
    fn short_text_is_read_from_the_stack_and_long_text_from_a_buffer_of_its_length() {
        assert_eq!(read_text("Test", writes("9:31 PM")).ok(), Some("9:31 PM".to_owned()));
        let long = "d".repeat(300);
        assert_eq!(read_text("Test", writes(&long)).ok(), Some(long));
        assert_eq!(read_text("Test", writes("")).ok(), Some(String::new()));
    }

    #[test]
    fn a_failed_call_is_an_error_and_so_is_text_that_isnt_utf16() {
        assert!(matches!(read_text("Test", |_| 0), Err(LocaleError::Call(_))));
        let lone = |buffer: Option<&mut [u16]>| {
            if let Some(buffer) = buffer {
                buffer[..2].copy_from_slice(&[0xD800, 0]);
            }
            2
        };
        assert!(matches!(read_text("Test", lone), Err(LocaleError::NotUtf16)));
    }

    #[test]
    fn a_call_that_fails_in_the_buffer_of_the_length_it_asked_for_is_an_error() {
        // As when the text grew between the two calls.
        let call = |buffer: Option<&mut [u16]>| if buffer.is_none() { 300 } else { 0 };
        assert!(matches!(read_text("Test", call), Err(LocaleError::Call(_))));
    }

    #[test]
    fn the_size_is_asked_for_only_when_the_stack_is_too_short() {
        let asked = Cell::new(0);
        let call = writes("Oct 3, 2026");
        let counted = |buffer: Option<&mut [u16]>| {
            if buffer.is_none() {
                asked.set(asked.get() + 1);
            }
            call(buffer)
        };
        assert!(read_text("Test", counted).is_ok());
        assert_eq!(asked.get(), 0);
    }

    #[test]
    fn a_moment_is_the_system_time_windows_formats() {
        let moment = Moment {
            year: 2026,
            month: 10,
            day_of_week: 6,
            day: 3,
            hour: 16,
            minute: 15,
            second: 9,
        };
        let time = moment.system_time();
        assert_eq!((time.wYear, time.wMonth, time.wDayOfWeek, time.wDay), (2026, 10, 6, 3));
        assert_eq!(
            (time.wHour, time.wMinute, time.wSecond, time.wMilliseconds),
            (16, 15, 9, 0)
        );
    }

    #[test]
    fn a_named_locale_writes_its_own_dates_and_times() {
        let us = Locale::new(Some("en-US"));
        let moment = Moment {
            year: 2026,
            month: 10,
            day_of_week: 6,
            day: 3,
            hour: 16,
            minute: 15,
            second: 9,
        };
        assert_eq!(
            us.date(&moment, &DatePicture::new("MMM d, yyyy")).ok().as_deref(),
            Some("Oct 3, 2026")
        );
        let long = us.long_date(&moment).unwrap_or_default();
        assert!(long.contains("October 3") && long.contains("2026"), "{long:?}");
        // The clock may be set to 12 or 24 hours.
        let hidden = us.time(&moment, Seconds::Hidden).unwrap_or_default();
        assert!(hidden.contains(":15") && !hidden.contains(":09"), "{hidden:?}");
        let shown = us.time(&moment, Seconds::Shown).unwrap_or_default();
        assert!(shown.contains(":15:09"), "{shown:?}");
        assert_eq!(us.setting(Setting::DigitSeparator).ok().as_deref(), Some(","));
        assert_eq!(us.setting(Setting::DecimalMark).ok().as_deref(), Some("."));
        assert_eq!(us.setting(Setting::Calendar).ok().as_deref(), Some("1"));
        assert!(
            us.setting(Setting::TimePicture)
                .is_ok_and(|picture| picture.contains(":mm:ss"))
        );
        assert_eq!(us.group_digits("1234567", ",", 3).ok().as_deref(), Some("1,234,567"));
    }

    #[test]
    fn an_unknown_locale_is_a_failed_call() {
        let nowhere = Locale::new(Some("xx-NOPE-1"));
        assert!(matches!(
            nowhere.setting(Setting::DigitGrouping),
            Err(LocaleError::Call(_))
        ));
        assert!(nowhere.compare_base_numeric("a", "b").is_err());
    }

    #[test]
    fn names_compare_without_case_or_accents_and_with_numbers_by_value() {
        let us = Locale::new(Some("en-US"));
        assert_eq!(
            us.compare_base_numeric("Beyoncé", "BEYONCE").ok(),
            Some(Ordering::Equal)
        );
        assert_eq!(
            us.compare_base_numeric("Track 9", "Track 10").ok(),
            Some(Ordering::Less)
        );
        let key = |text| Locale::default().sort_key(text).unwrap_or_default();
        assert!(key("Track 9") < key("Track 10"));
        assert_eq!(key(""), Vec::<u8>::new());
    }

    #[test]
    fn a_character_weighs_what_its_region_sorts_it_by() {
        let weight = |locale: &str, character| Locale::new(Some(locale)).weight(character).expect("a known locale");
        assert_eq!(weight("en-US", 'É'), weight("en-US", 'e'));
        assert_eq!(weight("en-US", '１'), weight("en-US", '1'));
        assert!(weight("en-US", '-') < weight("en-US", '0'));
        assert!(weight("en-US", '9') < weight("en-US", 'a'));
        assert_eq!(weight("en-US", '\u{200D}'), [], "a joiner is passed over");
        // Polish has ą between a and b. Chinese goes by pinyin: 生 is sheng, 失 is shi and 问 is wen.
        assert_eq!(weight("en-US", 'ą'), weight("en-US", 'a'));
        assert!(weight("pl-PL", 'a') < weight("pl-PL", 'ą') && weight("pl-PL", 'ą') < weight("pl-PL", 'b'));
        assert!(weight("zh-CN", '生') < weight("zh-CN", '失') && weight("zh-CN", '失') < weight("zh-CN", '问'));
        assert!(
            weight("en-US", '失') < weight("en-US", '生'),
            "the order of their codes"
        );
        assert!(weight("en-US", '😀') > weight("en-US", 'z'));
        assert!(Locale::new(Some("xx-NOPE-1")).weight('a').is_err());
    }

    #[test]
    fn a_list_of_names_ends_at_its_empty_name() {
        let list: Vec<u16> = "zh-CN\0en-US\0\0".encode_utf16().collect();
        assert_eq!(names(&list), ["zh-CN", "en-US"]);
        assert_eq!(names(&[0, 0]), Vec::<String>::new());
        assert_eq!(names(&[]), Vec::<String>::new());
    }

    #[test]
    fn the_user_has_a_display_language() {
        assert!(user_languages().is_ok_and(|names| !names.is_empty()));
    }
}
