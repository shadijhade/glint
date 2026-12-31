//! Sizes, dates, times and durations as people read them, in their own locale.
//!
//! Dates and times use Windows' own formatting (`GetDateFormatEx` and `GetTimeFormatEx`) for the user's locale.
//! Numbers are written here with the grouping and the marks Windows gives the locale, because they are drawn for
//! every row of every frame and asking Windows each time cost eight calls. The public functions use the
//! user's locale. The `_in` functions take a locale name such as "en-US", or `None` for the user's locale, so tests
//! don't depend on this PC's settings. Numbers are written as in English until the window calls
//! [`use_windows_numbers`] at start, as the language is English until it calls `i18n::set_current`: a test that
//! reads "1,234" passes on a Windows that writes "1.234".
//!
//! Dates are local time. "Today" and "Yesterday" are judged against local midnight. Those two words, [`plural`]'s
//! counts and [`plural_sentence`]'s sentences come from the i18n catalog for the given `Language`.

use crate::cut::Cut;
use crate::num::{nearest_f64, saturating_u64};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::{Display, Write as _};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::i18n::{Language, count_text, fill, from_its_side};
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike};
use glint_win::locale::{DatePicture, Locale, Moment, Seconds, Setting};

const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
const DAY: i64 = 86_400_000;
const MINUTE: i64 = 60_000;
/// How many formatted dates a cache holds before it is cleared.
const MAX_CACHE_SIZE: usize = 4096;

/// 1536 becomes "1.5 KB", or "1,5 KB" where Windows' region has a decimal comma, and 12345678 becomes "12 MB". Plain
/// bytes stay whole: "512 B".
// A value of 10 or more in its unit is rounded to a whole number: 12345678 gives "12 MB", not "11.8 MB".
#[must_use]
pub fn format_size(bytes: u64) -> String {
    measured(format_size_in(bytes, None))
}

/// `text`, a number and its unit, as the interface's language writes one.
fn measured(text: String) -> String {
    let language = crate::i18n::current();
    in_order(with_its_unit(text, language), language)
}

/// `text`, a number and its unit, with the unit in the letters of `language`: "1.5 KB" is "1.5 КБ" in Russian, as Windows
/// writes it there and as the translated sentences around it do.
fn with_its_unit(text: String, language: Language) -> String {
    const RUSSIAN: [(&str, &str); 9] = [
        (" B", " Б"),
        (" KB", " КБ"),
        (" MB", " МБ"),
        (" GB", " ГБ"),
        (" TB", " ТБ"),
        (" PB", " ПБ"),
        (" ms", " мс"),
        (" s", " с"),
        (" fps", " кадр/с"),
    ];
    if language != Language::Ru {
        return text;
    }
    let own = RUSSIAN.iter().find_map(|(latin, own)| {
        let number = text.strip_suffix(latin)?;
        Some(format!("{number}{own}"))
    });
    own.unwrap_or(text)
}

/// `text`, a number and its unit or a time ("1.5 KB", "9:31 PM"), in that order in every language: in one that is written
/// right to left it is a left-to-right part of its own (LRE … PDF), as beside Arabic words the bidirectional algorithm
/// sets the number apart from the letters after it. A time in Arabic's own letters is left as it is. An accessible name
/// has none of these controls: GPUI's `aria_label` leaves them out.
#[must_use]
pub fn in_order(text: String, language: Language) -> String {
    if text.bytes().any(|byte| byte.is_ascii_alphabetic()) {
        from_the_left(text, language)
    } else {
        text
    }
}

/// `text`, which is read from the left in every language, as a part of a line in this one.
fn from_the_left(text: String, language: Language) -> String {
    if crate::i18n::is_rtl(language) {
        format!("\u{202A}{text}\u{202C}")
    } else {
        text
    }
}

/// How wide and how high a picture is, "1920 × 1080", in that order beside Arabic words too.
#[must_use]
pub fn format_dimensions(width: impl Display, height: impl Display) -> String {
    from_the_left(format!("{width} × {height}"), crate::i18n::current())
}

// Every visible row and tile calls this on every frame, so it makes one allocation (the text) and no call into
// Windows. The rounding uses integers, and the digits are grouped using the locale's style, read once.
fn format_size_in(bytes: u64, locale: Option<&str>) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    // The size as a float holds it, whole and exact below 2^53. Dividing by a power of two is exact in a float, so
    // the integer arithmetic gives the same answers without rounding errors.
    let held = nearest_f64(bytes);
    // Only the largest sizes round up to 2^64, which a `u64` can't hold.
    let whole = u128::from(saturating_u64(held)) + u128::from(held >= nearest_f64(u64::MAX));
    let mut unit = 1;
    let mut shift = 10;
    while unit < UNITS.len() - 1 && whole >> (shift + 10) != 0 {
        unit += 1;
        shift += 10;
    }
    let half = 1u128 << (shift - 1);
    let mut text = String::with_capacity(16);
    if whole < 10 << shift {
        // The nearest tenth, taking the larger when two are equally near.
        let tenths = u64::try_from((whole * 10 + half) >> shift).unwrap_or(u64::MAX);
        let _ = write!(text, "{}{}{}", tenths / 10, decimal_mark(locale), tenths % 10);
    } else {
        // Halves go up.
        let rounded = u64::try_from((whole + half) >> shift).unwrap_or(u64::MAX);
        let mut digits = [0u8; 20];
        push_grouped(&mut text, ascii_digits(rounded, &mut digits), locale);
    }
    text.push(' ');
    text.push_str(UNITS[unit]);
    text
}

/// What goes before a number's decimals. It comes from the settings that give whole numbers their groups, so one mark
/// never stands for both: "1.023 KB" goes with "1,5 KB", and "1,023 KB" with "1.5 KB".
fn decimal_mark(locale: Option<&str>) -> Cow<'static, str> {
    match locale {
        None => Cow::Borrowed(DigitGroups::user().decimal.as_str()),
        Some(_) => Cow::Owned(DigitGroups::read(locale).decimal),
    }
}

/// Whether numbers are written as Windows' region settings say ([`use_windows_numbers`]).
static WINDOWS_NUMBERS: AtomicBool = AtomicBool::new(false);

/// From now on, numbers are written as Windows' region settings say ("1.234" and "1,5" in pt-BR) and not as in English.
/// The window calls it once at start, before its first frame. Tests never do, so they read the same on every PC.
pub fn use_windows_numbers() {
    WINDOWS_NUMBERS.store(true, Ordering::Relaxed);
}

/// A count in the user's own grouping: 1234 becomes "1,234" in en-US.
#[must_use]
pub fn format_count(n: usize) -> String {
    format_count_in(n, None)
}

fn format_count_in(n: usize, locale: Option<&str>) -> String {
    let mut digits = [0u8; 20];
    group_digits(ascii_digits(n as u64, &mut digits), locale)
}

/// `n` in plain ASCII digits, written into `buf` (20 digits hold any u64).
fn ascii_digits(mut n: u64, buf: &mut [u8; 20]) -> &str {
    let mut at = buf.len();
    loop {
        at -= 1;
        buf[at] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    // Only ASCII digits were written.
    std::str::from_utf8(&buf[at..]).unwrap_or_default()
}

/// 1 becomes "1 item" and 3 becomes "3 items", in the interface's language. A catalog translates the two
/// texts, "{n} item" for one and "{n} items" for any other count (Chinese uses "{n} 项" for both).
/// `node scripts/i18n.mjs` lists the two texts for each noun written as a literal, as in `plural(n, "file")`.
/// Where a catalog has neither, the English text is used. A noun whose plural isn't the word and an "s", and a
/// count inside a sentence, take [`plural_sentence`].
#[must_use]
pub fn plural(n: usize, word: &str) -> String {
    plural_in(n, word, None, crate::i18n::current())
}

fn plural_in(n: usize, word: &str, locale: Option<&str>, language: Language) -> String {
    let one = format!("{{n}} {word}");
    let other = format!("{one}s");
    plural_sentence_in(n, &one, &other, &[], locale, language)
}

/// `one` ("{n} day ago") for a count of one and `other` ("{n} days ago") for any other count, in the interface's
/// language, with `{n}` grouped as [`format_count`] groups it and the other `{name}` parts filled from `vars`.
/// `node scripts/i18n.mjs` lists both texts, and a language's other forms of `other`, when the call writes them
/// as literals.
#[must_use]
pub fn plural_sentence(n: usize, one: &str, other: &str, vars: &[(&str, &str)]) -> String {
    plural_sentence_in(n, one, other, vars, None, crate::i18n::current())
}

fn plural_sentence_in(
    n: usize,
    one: &str,
    other: &str,
    vars: &[(&str, &str)],
    locale: Option<&str>,
    language: Language,
) -> String {
    let count = format_count_in(n, locale);
    let vars: Vec<(&str, &str)> = [("n", count.as_str())]
        .into_iter()
        .chain(vars.iter().copied())
        .collect();
    from_its_side(language, fill(language, count_text(language, n, one, other), &vars)).into_owned()
}

/// 0.42 becomes "0.4 ms", 12.3 becomes "12 ms", 1234 becomes "1.23 s".
#[must_use]
pub fn format_duration(ms: f64) -> String {
    measured(format_duration_in(ms, None))
}

fn format_duration_in(ms: f64, locale: Option<&str>) -> String {
    if ms < 10.0 {
        format!("{} ms", format_decimal_in(ms, 1, locale))
    } else if ms < 1000.0 {
        format!("{} ms", ms.round())
    } else {
        format!("{} s", format_decimal_in(ms / 1000.0, 2, locale))
    }
}

/// How many pictures a second a video shows, from how many it shows in 1,000 seconds: 29970 becomes "29.97 fps", and 60000
/// "60 fps".
#[must_use]
pub fn format_frame_rate(rate: u32) -> String {
    measured(format!("{} fps", format_number(f64::from(rate) / 1000.0)))
}

/// `x`, which is 0 or more, with `digits` decimals: 3.16 with one becomes "3.2", or "3,2" where Windows' region has a
/// decimal comma. For a number whose unit is in the sentence around it, such as a percentage.
#[must_use]
pub fn format_decimal(x: f64, digits: usize) -> String {
    format_decimal_in(x, digits, None)
}

fn format_decimal_in(x: f64, digits: usize, locale: Option<&str>) -> String {
    fixed(x, digits).replace('.', &decimal_mark(locale))
}

/// `x` with the decimals it has: 48 becomes "48", and 44.1 becomes "44.1" or "44,1".
#[must_use]
pub fn format_number(x: f64) -> String {
    format_number_in(x, None)
}

fn format_number_in(x: f64, locale: Option<&str>) -> String {
    number_text(x).replace('.', &decimal_mark(locale))
}

/// `x`, which is 0 or more, with `digits` decimals after a point. An exact half rounds up (0.25 becomes "0.3"), where
/// `format!` alone rounds it to the even digit.
fn fixed(x: f64, digits: usize) -> String {
    // Only the odd multiples of this are exactly halfway between two answers.
    let half = 0.5f64.powi(i32::try_from(digits).unwrap_or(i32::MAX).saturating_add(1));
    let x = if ((x / half) % 2.0).total_cmp(&1.0).is_eq() {
        x.next_up()
    } else {
        x
    };
    format!("{x:.digits$}")
}

/// The shortest digits that read back as `x`, formatted as JavaScript does. An exponent is used from 1e21 up
/// ("1e+21") and below 1e-6 ("5e-7"), and -0 is "0".
pub(crate) fn number_text(x: f64) -> String {
    let size = x.abs();
    if x == 0.0 {
        "0".to_string()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else if size < 1e-6 {
        format!("{x:e}")
    } else if size < 1e21 {
        x.to_string()
    } else {
        format!("{x:e}").replace('e', "e+")
    }
}

/// "Today 9:31 PM", "Yesterday 8:02 AM", otherwise "Oct 3, 2026 4:15 PM".
///
/// `ms` is Unix milliseconds, and 0 means no date at all, which gives an empty string. `now` is the time to judge
/// "today" against; `None` means the clock, and then the labels are cached (per language, since "Today" is a word).
/// `language` is the interface language for "Today" and "Yesterday".
#[must_use]
pub fn format_date(ms: i64, now: Option<i64>, language: Language) -> String {
    format_date_in(ms, now, None, language)
}

fn format_date_in(ms: i64, now: Option<i64>, locale: Option<&str>, language: Language) -> String {
    if ms == 0 {
        return String::new();
    }
    match now {
        None => cached_date(ms, now_ms(), locale, language).to_string(),
        Some(now) => format_date_with_today(ms, local_midnight(now), locale, language),
    }
}

/// When a time was, in the words [`format_date`] has for it: today or yesterday at a time of day, or a date and a
/// time. A sentence that names the day in its own words ("Changed today 9:31 PM") starts from this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dated {
    /// Today, at this time of day: "9:31 PM".
    Today(String),
    /// Yesterday, at this time of day.
    Yesterday(String),
    /// Another day, with its date and the time: "Oct 3, 2026 4:15 PM".
    Other(String),
}

/// When `ms` (Unix milliseconds) was, with "today" judged against `now`. `None` when `ms` is 0, which means no date,
/// or out of range.
#[must_use]
pub fn dated(ms: i64, now: i64) -> Option<Dated> {
    if ms == 0 {
        return None;
    }
    dated_in(ms, local_midnight(now), None)
}

fn dated_in(ms: i64, today: i64, locale: Option<&str>) -> Option<Dated> {
    let date = local_datetime(ms)?;
    let time = format_time(&date, locale, Seconds::Hidden);
    Some(if ms >= today && ms < midnight_after(today) {
        Dated::Today(time)
    } else if ms >= midnight_before(today) && ms < today {
        Dated::Yesterday(time)
    } else {
        Dated::Other(format!("{} {time}", format_short_date(&date, locale)))
    })
}

/// The same label as `format_date(ms, None, language)`, for a caller that already has the time (`now`, Unix
/// milliseconds). A list reads the clock once a frame instead of once a row. The text is shared with the cache,
/// so a repeated date costs a hash lookup and a reference count, with no allocation.
#[must_use]
pub fn format_date_shared(ms: i64, now: i64, language: Language) -> Arc<str> {
    if ms == 0 {
        return empty_text();
    }
    cached_date(ms, now, None, language)
}

/// The day of [`format_date_shared`] without the time, for where there is no room for both: "Yesterday", "Oct 3, 2026".
/// Today it is the time instead: "9:31 PM".
#[must_use]
pub fn format_day_shared(ms: i64, now: i64, language: Language) -> Arc<str> {
    let Some(date) = local_datetime(ms).filter(|_| ms != 0) else {
        return empty_text();
    };
    with_cache(|cache| {
        let today = today_start_cached(cache, now);
        if ms >= today && ms < cache.today_end {
            Arc::from(in_order(time_cached(cache, &date).clone(), language))
        } else if ms >= cache.yesterday_start && ms < today {
            Arc::from(crate::i18n::translate(language, crate::english!("Yesterday")))
        } else {
            Arc::from(in_order(day_cached(cache, &date).clone(), language))
        }
    })
}

fn empty_text() -> Arc<str> {
    // One shared empty string, so each empty cell clones a pointer instead of allocating.
    static EMPTY: OnceLock<Arc<str>> = OnceLock::new();
    EMPTY.get_or_init(|| Arc::from("")).clone()
}

/// The cached label of `ms`, built if missing. `now` determines which day is "Today".
fn cached_date(ms: i64, now: i64, locale: Option<&str>, language: Language) -> Arc<str> {
    with_cache(|cache| {
        let today = today_start_cached(cache, now);
        // A named locale's text is not the user locale's, so it is not kept in this cache (nor served from it).
        if locale.is_some() {
            return format_date_with_today_cached(cache, ms, today, locale, language).into();
        }
        // The label has no seconds, so every moment of a minute reads the same. A folder of files written
        // milliseconds apart, such as a camera burst or build output, makes one label per minute, not one per file.
        // Midnight, where "Today" turns into "Yesterday", is always on a minute.
        let key = (ms.div_euclid(MINUTE), language);
        if let Some(hit) = cache.short_cur.get(&key) {
            return hit.clone();
        }
        if let Some(hit) = cache.short_prev.remove(&key) {
            if cache.short_cur.len() >= MAX_CACHE_SIZE / 2 {
                cache.short_prev = std::mem::take(&mut cache.short_cur);
            }
            cache.short_cur.insert(key, hit.clone());
            return hit;
        }
        let formatted: Arc<str> = format_date_with_today_cached(cache, ms, today, locale, language).into();
        if cache.short_cur.len() >= MAX_CACHE_SIZE / 2 {
            cache.short_prev = std::mem::take(&mut cache.short_cur);
        }
        cache.short_cur.insert(key, formatted.clone());
        formatted
    })
}

/// The long form with the date and the time in full, for tooltips: "Saturday, October 3, 2026 4:15:00 PM".
#[must_use]
pub fn format_full_date(ms: i64) -> String {
    format_full_date_in(ms, None)
}

fn format_full_date_in(ms: i64, locale: Option<&str>) -> String {
    if ms == 0 {
        return String::new();
    }
    // The cache is the user's locale's, keyed by the moment alone: a named locale is written each time, or it
    // would be served the text of the first locale asked for that moment.
    if locale.is_some() {
        return format_full(ms, locale);
    }
    with_cache(|cache| {
        if let Some(hit) = cache.full_cur.get(&ms) {
            return hit.to_string();
        }
        if let Some(hit) = cache.full_prev.remove(&ms) {
            let out = hit.to_string();
            if cache.full_cur.len() >= MAX_CACHE_SIZE / 2 {
                cache.full_prev = std::mem::take(&mut cache.full_cur);
            }
            cache.full_cur.insert(ms, hit);
            return out;
        }
        let formatted = format_full(ms, locale);
        if cache.full_cur.len() >= MAX_CACHE_SIZE / 2 {
            cache.full_prev = std::mem::take(&mut cache.full_cur);
        }
        cache.full_cur.insert(ms, formatted.as_str().into());
        formatted
    })
}

/// The day's start and the labels built for it.
///
/// Two generations (`*_cur` and `*_prev`) rotate, so an overflow evicts the older half instead of all 4,096
/// entries at once. The user-locale date and minute-of-day parts are cached separately.
#[derive(Default)]
struct DateCache {
    today_start: i64,
    today_end: i64,
    yesterday_start: i64,
    /// Short labels by minute (Unix milliseconds / 60,000) and language.
    short_cur: HashMap<(i64, Language), Arc<str>>,
    short_prev: HashMap<(i64, Language), Arc<str>>,
    full_cur: HashMap<i64, Arc<str>>,
    full_prev: HashMap<i64, Arc<str>>,
    /// User-locale formatted times by minute-of-day (0..1440): at most 1,440 entries.
    times: HashMap<u16, String>,
    /// User-locale formatted short dates by `(year, month, day)`.
    days: HashMap<(i32, u32, u32), String>,
}

thread_local! {
    /// Each thread has its own cache, so a row asking for its date takes no lock. The window thread draws
    /// hundreds of dates. Other threads ask rarely and fill a small cache.
    static DATE_CACHE: RefCell<DateCache> = RefCell::new(DateCache::default());
}

fn with_cache<R>(f: impl FnOnce(&mut DateCache) -> R) -> R {
    DATE_CACHE.with(|cache| f(&mut cache.borrow_mut()))
}

/// The start of the local day containing `now`. The cache belongs to that day. When `now` leaves it, the short
/// labels built for the old day are dropped, because "Today" has moved on.
fn today_start_cached(cache: &mut DateCache, now: i64) -> i64 {
    if now >= cache.today_start && now < cache.today_end {
        return cache.today_start;
    }
    let start = local_midnight(now);
    cache.today_start = start;
    cache.today_end = midnight_after(start);
    cache.yesterday_start = midnight_before(start);
    cache.short_cur.clear();
    cache.short_prev.clear();
    start
}

fn format_date_with_today_cached(
    cache: &mut DateCache,
    ms: i64,
    today: i64,
    locale: Option<&str>,
    language: Language,
) -> String {
    if locale.is_some() {
        return format_date_with_today(ms, today, locale, language);
    }
    let Some(date) = local_datetime(ms) else {
        return String::new();
    };
    let time = time_cached(cache, &date).clone();
    // The day's edges were found once for the cache; a label does not find them again.
    let near = ms >= cache.yesterday_start && ms < cache.today_end;
    let time = if near { in_order(time, language) } else { time };
    if ms >= today && ms < cache.today_end {
        crate::i18n::t(language, crate::english!("Today {time}"), &[("time", &time)]).into_owned()
    } else if ms >= cache.yesterday_start && ms < today {
        crate::i18n::t(language, crate::english!("Yesterday {time}"), &[("time", &time)]).into_owned()
    } else {
        in_order(format!("{} {time}", day_cached(cache, &date)), language)
    }
}

/// The time of day of `date` for the user's locale, made once for each minute of a day.
fn time_cached<'a>(cache: &'a mut DateCache, date: &DateTime<Local>) -> &'a String {
    let minute_of_day = u16::try_from(date.hour() * 60 + date.minute()).unwrap_or(u16::MAX);
    cache
        .times
        .entry(minute_of_day)
        .or_insert_with(|| format_time(date, None, Seconds::Hidden))
}

/// The day of `date` in the short form for the user's locale, made once for each day.
fn day_cached<'a>(cache: &'a mut DateCache, date: &DateTime<Local>) -> &'a String {
    if cache.days.len() >= MAX_CACHE_SIZE {
        cache.days.clear();
    }
    cache
        .days
        .entry((date.year(), date.month(), date.day()))
        .or_insert_with(|| format_short_date(date, None))
}

fn format_date_with_today(ms: i64, today: i64, locale: Option<&str>, language: Language) -> String {
    match dated_in(ms, today, locale) {
        Some(Dated::Today(time)) => {
            let time = in_order(time, language);
            crate::i18n::t(language, crate::english!("Today {time}"), &[("time", &time)]).into_owned()
        }
        Some(Dated::Yesterday(time)) => {
            let time = in_order(time, language);
            crate::i18n::t(language, crate::english!("Yesterday {time}"), &[("time", &time)]).into_owned()
        }
        Some(Dated::Other(when)) => in_order(when, language),
        None => String::new(),
    }
}

fn format_full(ms: i64, locale: Option<&str>) -> String {
    let Some(date) = local_datetime(ms) else {
        return String::new();
    };
    // Windows has no locale word to join a date and a time with ("at" in en-US), so they are joined with a space.
    format!(
        "{} {}",
        format_long_date(&date, locale),
        format_time(&date, locale, Seconds::Shown)
    )
}

/// The local time for Unix milliseconds, or None when they are out of range.
fn local_datetime(ms: i64) -> Option<DateTime<Local>> {
    Local.timestamp_millis_opt(ms).single()
}

/// The day that is `day` after 1970-01-01 ([`crate::calendar`]) as a date: "Oct 3, 2026". Empty for a day no calendar has.
#[must_use]
pub fn format_day_number(day: i64, language: Language) -> String {
    let (year, month, day) = crate::calendar::civil_from_days(day);
    let date = i32::try_from(year)
        .ok()
        .and_then(|year| NaiveDate::from_ymd_opt(year, month, day));
    format_day_of(date, language)
}

/// The day that is written `2026-10-03` as a date: "Oct 3, 2026". Empty for what isn't one.
#[must_use]
pub fn format_day_text(day: &str, language: Language) -> String {
    format_day_of(NaiveDate::parse_from_str(day, "%Y-%m-%d").ok(), language)
}

/// `date` as it is written of a day long ago. Empty for none.
fn format_day_of(date: Option<NaiveDate>, language: Language) -> String {
    let Some(date) = date.and_then(midnight_of).and_then(local_datetime) else {
        return String::new();
    };
    with_cache(|cache| in_order(day_cached(cache, &date).clone(), language))
}

/// The day it is where the person is, counted from 1970-01-01 ([`crate::calendar`]).
#[must_use]
pub fn today() -> i64 {
    let today = Local::now().date_naive();
    crate::calendar::days_from_civil(
        i64::from(today.year()),
        i64::from(today.month()),
        i64::from(today.day()),
    )
}

/// Unix milliseconds of local midnight at the start of the day `ms` falls in. Where a daylight-saving change
/// skips midnight, this uses 1 AM, which is what JavaScript's setHours(0) does too.
fn local_midnight(ms: i64) -> i64 {
    // A time outside the calendar's range is floored to its day without wrapping: the floor may be below
    // i64::MIN, which saturates.
    let floor = ms.saturating_sub(ms.rem_euclid(DAY));
    let Some(date) = local_datetime(ms).map(|d| d.date_naive()) else {
        return floor;
    };
    midnight_of(date).unwrap_or(floor)
}

/// The first moment of the local day `date` begins: midnight, or 1 AM where a change skips midnight.
fn midnight_of(date: NaiveDate) -> Option<i64> {
    [0, 1].into_iter().find_map(|hour| local_start_of(date, hour))
}

fn local_start_of(date: NaiveDate, hour: u32) -> Option<i64> {
    let naive = date.and_hms_opt(hour, 0, 0)?;
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|t| t.timestamp_millis())
}

/// The first moment of the day after the one `midnight` starts. A day is not always 24 hours: a daylight-saving
/// change makes it 23 or 25.
fn midnight_after(midnight: i64) -> i64 {
    let Some(date) = local_datetime(midnight).map(|d| d.date_naive()) else {
        return midnight.saturating_add(DAY);
    };
    date.succ_opt()
        .and_then(midnight_of)
        .unwrap_or_else(|| midnight.saturating_add(DAY))
}

/// The first moment of the day before the one `midnight` starts.
fn midnight_before(midnight: i64) -> i64 {
    let Some(date) = local_datetime(midnight).map(|d| d.date_naive()) else {
        return midnight.saturating_sub(DAY);
    };
    date.pred_opt()
        .and_then(midnight_of)
        .unwrap_or_else(|| midnight.saturating_sub(DAY))
}

/// The time now, in Unix milliseconds.
#[must_use]
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Converts Windows' digit grouping string ("3;2;0" as the locale gives it) to NUMBERFMT's form, "32". These are
/// the group sizes from the right, without the terminating 0, and the last size repeats. A list that starts with
/// 0 means no grouping (Region settings' "123456789"), giving 0. An empty or malformed string means groups of
/// three, which nearly every locale uses.
fn grouping_code(spec: &str) -> u32 {
    let mut code = 0u32;
    for (i, part) in spec.split(';').enumerate() {
        match part.trim().parse::<u32>() {
            Ok(0) if i == 0 => return 0,
            Ok(size @ 1..=9) => code = code.saturating_mul(10).saturating_add(size),
            Ok(_) | Err(_) => break,
        }
    }
    if code == 0 { 3 } else { code }
}

/// How a locale writes numbers: the separator and the parsed sizes of a whole number's digit groups, nearest the end
/// first, and the mark before decimals.
struct DigitGroups {
    separator: String,
    decimal: String,
    #[cfg(test)]
    grouping: u32,
    sizes: [usize; 10],
    count: usize,
}

impl DigitGroups {
    fn from_code(separator: String, grouping: u32) -> DigitGroups {
        let mut sizes = [0usize; 10];
        let mut count = 0;
        let mut rest = grouping;
        while rest > 0 && count < sizes.len() {
            sizes[count] = (rest % 10) as usize;
            rest /= 10;
            count += 1;
        }
        // The code's first digit is the group nearest the end.
        sizes[..count].reverse();
        DigitGroups {
            separator,
            decimal: ".".to_owned(),
            #[cfg(test)]
            grouping,
            sizes,
            count,
        }
    }

    fn read(locale: Option<&str>) -> DigitGroups {
        let locale = Locale::new(locale);
        let grouping = grouping_code(&locale.setting(Setting::DigitGrouping).unwrap_or_default());
        let separator = locale
            .setting(Setting::DigitSeparator)
            .unwrap_or_else(|_| ",".to_owned());
        let groups = DigitGroups::from_code(separator, grouping);
        match locale.setting(Setting::DecimalMark) {
            Ok(decimal) => DigitGroups { decimal, ..groups },
            Err(_) => groups,
        }
    }

    /// The user's settings, read once per run, after [`use_windows_numbers`]. A change to the region settings shows
    /// from Glint's next start. Before it, English's ("1,234", "1.5").
    fn user() -> &'static DigitGroups {
        // Windows reports the region settings once per run, so one value serves every call.
        static USER: OnceLock<DigitGroups> = OnceLock::new();
        static ENGLISH: OnceLock<DigitGroups> = OnceLock::new();
        if WINDOWS_NUMBERS.load(Ordering::Relaxed) {
            USER.get_or_init(|| DigitGroups::read(None))
        } else {
            ENGLISH.get_or_init(|| DigitGroups::from_code(",".to_owned(), 3))
        }
    }

    /// Writes `digits` (plain ASCII digits) onto `out` with the separator between groups, as NUMBERFMT does. The
    /// first size is the group nearest the end, each later size the next group to the left, and the last size
    /// repeats. A number no longer than the first group, which includes any under 1,000, is copied as is.
    fn push(&self, out: &mut String, digits: &str) {
        // Where separators go, counted from the start, the last one first.
        let mut cuts = [0usize; 40];
        let mut cut_count = 0;
        let mut left = digits.len();
        while self.count > 0 && cut_count < cuts.len() {
            let size = self.sizes[cut_count.min(self.count - 1)];
            if size == 0 || left <= size {
                break;
            }
            left -= size;
            cuts[cut_count] = left;
            cut_count += 1;
        }
        let mut from = 0;
        for &cut in cuts[..cut_count].iter().rev() {
            out.push_str(digits.cut(from..cut));
            out.push_str(&self.separator);
            from = cut;
        }
        out.push_str(digits.cut(from..));
    }
}

/// Writes the digits of a whole number onto `out`, grouped the way the locale does.
fn push_grouped(out: &mut String, digits: &str, locale: Option<&str>) {
    match locale {
        None => DigitGroups::user().push(out, digits),
        Some(_) => DigitGroups::read(locale).push(out, digits),
    }
}

/// Groups the digits of a whole number the way the locale does: "1234" becomes "1,234" in en-US. `digits` is
/// plain ASCII digits.
fn group_digits(digits: &str, locale: Option<&str>) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 2 + 4);
    push_grouped(&mut out, digits, locale);
    out
}

/// The local date and time, for a locale to write.
fn moment(date: &DateTime<Local>) -> Moment {
    // Each field fits in u16 for any real date. try_from keeps an absurd one from wrapping around.
    Moment {
        year: u16::try_from(date.year()).unwrap_or(0),
        month: u16::try_from(date.month()).unwrap_or(0),
        day_of_week: u16::try_from(date.weekday().num_days_from_sunday()).unwrap_or(0),
        day: u16::try_from(date.day()).unwrap_or(0),
        hour: u16::try_from(date.hour()).unwrap_or(0),
        minute: u16::try_from(date.minute()).unwrap_or(0),
        second: u16::try_from(date.second()).unwrap_or(0),
    }
}

/// The locale's own short date: its long-date picture without the weekday and with the month name shortened,
/// so en-US gives "Oct 3, 2026" and en-GB "3 Oct 2026". If Windows has no long-date picture, "MMM d, yyyy".
fn format_short_date(date: &DateTime<Local>, locale: Option<&str>) -> String {
    let user = locale.is_none();
    let locale = Locale::new(locale);
    let own;
    let picture = if user {
        user_short_picture()
    } else {
        own = short_picture_of(&locale);
        &own
    };
    locale
        .date(&moment(date), picture)
        .unwrap_or_else(|_| format!("{}-{:02}-{:02}", date.year(), date.month(), date.day()))
}

/// The short-date picture of a locale.
fn short_picture_of(locale: &Locale) -> DatePicture {
    let picture = locale
        .setting(Setting::LongDatePicture)
        .ok()
        .map(|long| short_picture(&long))
        .filter(|picture| !picture.is_empty())
        .unwrap_or_else(|| "MMM d, yyyy".to_owned());
    DatePicture::new(&picture)
}

/// The user's short-date picture, computed once per run like the digit grouping. Computing it costs a Windows
/// call and a pass over the picture for every uncached date. A change to the region settings shows from Glint's
/// next start.
fn user_short_picture() -> &'static DatePicture {
    // Windows reports the region settings once per run, so one value serves every call.
    static USER: OnceLock<DatePicture> = OnceLock::new();
    USER.get_or_init(|| short_picture_of(&Locale::default()))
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

/// Saturday, October 3, 2026: the long date, as Windows writes it.
fn format_long_date(date: &DateTime<Local>, locale: Option<&str>) -> String {
    Locale::new(locale)
        .long_date(&moment(date))
        .unwrap_or_else(|_| format!("{}-{:02}-{:02}", date.year(), date.month(), date.day()))
}

/// The time of day so many minutes after midnight, as the person has times written: "6:30 PM".
#[must_use]
pub fn format_minute_of_day(minute: u16) -> String {
    let (hour, minute) = (u32::from(minute / 60) % 24, u32::from(minute % 60));
    // Of a day on which no clock is changed: no time of it is missing.
    let date = Local.with_ymd_and_hms(2026, 1, 15, hour, minute, 0).earliest();
    date.map_or_else(
        || format!("{hour}:{minute:02}"),
        |date| with_cache(|cache| time_cached(cache, &date).clone()),
    )
}

/// The time of day, as Windows writes it: "9:31 PM", or with its seconds when they are shown.
fn format_time(date: &DateTime<Local>, locale: Option<&str>, seconds: Seconds) -> String {
    Locale::new(locale)
        .time(&moment(date), seconds)
        .unwrap_or_else(|_| format!("{}:{:02}", date.hour(), date.minute()))
}

#[cfg(test)]
mod tests;
