//! Days and times as contacts and calendars write them: "19850412", "1985-04-12", "--0412" and "20261224T101112Z".

use glint_num::{nearest_f64, saturating_i64};
use glint_plugin::letters::trimmed;
use glint_plugin::now::app;
use glint_plugin::{format, js};

/// What a calendar and a clock on a wall show, wherever that is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayTime {
    /// It is missing for a birthday of somebody who doesn't say how old they are.
    pub year: Option<i64>,
    /// From 1 on.
    pub month: i64,
    /// From 1 on.
    pub day: i64,
    /// The time of the day in milliseconds. It is missing for a whole day.
    pub time: Option<f64>,
    /// Whether the clock is in UTC.
    pub is_utc: bool,
}

/// A day in milliseconds.
pub const DAY: f64 = 86_400_000.0;

/// What is taken off the midnight at which whole days end, for the last of them. In some countries Windows changes the clocks
/// a thousandth of a second before midnight, so it is a whole second.
pub const BEFORE_MIDNIGHT: f64 = 1_000.0;

/// So many digits with which a text begins, as a number, and what stands behind them.
fn digits(text: &str, count: usize) -> Option<(i64, &str)> {
    let (digits, rest) = (text.get(..count)?, text.get(count..)?);
    let is_number = digits.bytes().all(|digit| digit.is_ascii_digit());
    is_number
        .then(|| digits.parse().ok())
        .flatten()
        .map(|number| (number, rest))
}

/// The day, and the time if there is one, that a value says.
#[must_use]
pub fn day_time_in(value: &str) -> Option<DayTime> {
    let value = trimmed(value);
    let (year, rest) = match value.strip_prefix("--") {
        Some(rest) => (None, rest),
        None => digits(value, 4).map(|(year, rest)| (Some(year), rest.strip_prefix('-').unwrap_or(rest)))?,
    };
    let (month, rest) = digits(rest, 2)?;
    let (day, rest) = digits(rest.strip_prefix('-').unwrap_or(rest), 2)?;
    let clock = match rest.strip_prefix(['T', 't']) {
        Some(clock) => clock,
        None if rest.is_empty() => "",
        None => return None,
    };
    let is_text = !clock.contains(['\n', '\r', '\u{2028}', '\u{2029}']) && js::length(clock) <= 40;
    let has_clock = rest.is_empty() || (!clock.is_empty() && is_text);
    if !has_clock || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (time, is_utc) = clock_in(clock).map_or((None, false), |(time, is_utc)| (Some(time), is_utc));
    Some(DayTime {
        year,
        month,
        day,
        time,
        is_utc,
    })
}

/// The time of the day in milliseconds at which a clock stands, as "101112Z", and whether that is in UTC.
fn clock_in(text: &str) -> Option<(f64, bool)> {
    let behind_colon = |text| -> &str { str::strip_prefix(text, ':').unwrap_or(text) };
    let (hour, rest) = digits(text, 2)?;
    let (minute, rest) = digits(behind_colon(rest), 2)?;
    let rest = behind_colon(rest);
    let (second, mut rest) = digits(rest, 2).unwrap_or((0, rest));
    if let Some(parts) = rest
        .strip_prefix('.')
        .filter(|parts| parts.starts_with(|digit: char| digit.is_ascii_digit()))
    {
        rest = parts.trim_start_matches(|digit: char| digit.is_ascii_digit());
    }
    let time = nearest_f64(((hour * 60 + minute) * 60 + second) * 1_000);
    Some((time, rest.starts_with(['Z', 'z'])))
}

/// How many days lie between the first one of 1970 and another one.
fn days_from_1970(year: i64, month: i64, day: i64) -> i64 {
    // Years are counted from March on, so that a day more or less is at their end.
    let year = year - i64::from(month <= 2);
    let (era, in_era) = (year.div_euclid(400), year.rem_euclid(400));
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + in_era * 365 + in_era / 4 - in_era / 100 + of_year - 719_468
}

/// The start of a day in UTC, in milliseconds since 1970. A day too many leads into the next month.
#[must_use]
pub fn start_of(year: i64, month: i64, day: i64) -> f64 {
    nearest_f64(days_from_1970(year, month, day)) * DAY
}

/// The day of the week at a moment in UTC, from 0 for Sunday.
#[must_use]
pub fn weekday_at(clock: f64) -> usize {
    // The first day of 1970 was a Thursday.
    let day = saturating_i64((clock / DAY).floor()) + 4;
    usize::try_from(day.rem_euclid(7)).unwrap_or(0)
}

impl DayTime {
    /// The day and time as one number: the moment at which a clock in UTC shows them, in milliseconds since 1970.
    #[must_use]
    pub fn clock(&self) -> f64 {
        // As in a script, where 85 is the year 1985.
        let year = self
            .year
            .map_or(1970, |year| if (0..100).contains(&year) { year + 1_900 } else { year });
        start_of(year, self.month, self.day) + self.time.unwrap_or(0.0)
    }

    /// The other way round.
    #[must_use]
    pub fn of(clock: f64) -> Option<Self> {
        let shown = js::iso(clock)?;
        let (date, _) = shown.split_once('T')?;
        let (rest, day) = date.rsplit_once('-')?;
        let (year, month) = rest.rsplit_once('-')?;
        Some(Self {
            year: Some(year.parse().ok()?),
            month: month.parse().ok()?,
            day: day.parse().ok()?,
            time: Some(clock.rem_euclid(DAY)),
            is_utc: false,
        })
    }
}

/// The moment at which a clock shows what a `clock` in UTC shows then. `ahead_at` says by how much it is ahead of UTC at a
/// moment. What it shows twice, as summer ends, is meant the first time, and what it never shows is as if it still went by the
/// time before.
#[must_use]
pub fn moment_by(clock: f64, ahead_at: impl Fn(f64) -> f64) -> f64 {
    let (before, behind) = (ahead_at(clock - DAY), ahead_at(clock + DAY));
    let is_shown = |ahead: f64| (ahead_at(clock - ahead) - ahead).abs() < 0.5;
    if !is_shown(before) && is_shown(behind) {
        clock - behind
    } else {
        clock - before
    }
}

/// The moment at which the person's own clock shows what a `clock` in UTC shows then.
#[must_use]
pub fn own_moment(clock: f64) -> f64 {
    moment_by((clock / 1_000.0).floor() * 1_000.0, format::ahead_at)
}

/// What days and months are called in a language: the days of the week from Sunday on, the months, and the days in them.
struct Names {
    language: &'static str,
    weekdays: &'static str,
    months: &'static str,
    days: &'static str,
}

/// As browsers write them.
const NAMES: [Names; 12] = [
    Names {
        language: "en",
        weekdays: "Sunday|Monday|Tuesday|Wednesday|Thursday|Friday|Saturday",
        months: "January|February|March|April|May|June|July|August|September|October|November|December",
        days: "January {}|February {}|March {}|April {}|May {}|June {}|July {}|August {}|September {}|\
            October {}|November {}|December {}",
    },
    Names {
        language: "ar",
        weekdays: "الأحد|الاثنين|الثلاثاء|الأربعاء|الخميس|الجمعة|السبت",
        months: "يناير|فبراير|مارس|أبريل|مايو|يونيو|يوليو|أغسطس|سبتمبر|أكتوبر|نوفمبر|ديسمبر",
        days: "{} يناير|{} فبراير|{} مارس|{} أبريل|{} مايو|{} يونيو|{} يوليو|{} أغسطس|{} سبتمبر|{} أكتوبر|\
            {} نوفمبر|{} ديسمبر",
    },
    Names {
        language: "de",
        weekdays: "Sonntag|Montag|Dienstag|Mittwoch|Donnerstag|Freitag|Samstag",
        months: "Januar|Februar|März|April|Mai|Juni|Juli|August|September|Oktober|November|Dezember",
        days: "{}. Januar|{}. Februar|{}. März|{}. April|{}. Mai|{}. Juni|{}. Juli|{}. August|{}. September|\
            {}. Oktober|{}. November|{}. Dezember",
    },
    Names {
        language: "es",
        weekdays: "domingo|lunes|martes|miércoles|jueves|viernes|sábado",
        months: "enero|febrero|marzo|abril|mayo|junio|julio|agosto|septiembre|octubre|noviembre|diciembre",
        days: "{} de enero|{} de febrero|{} de marzo|{} de abril|{} de mayo|{} de junio|{} de julio|\
            {} de agosto|{} de septiembre|{} de octubre|{} de noviembre|{} de diciembre",
    },
    Names {
        language: "he",
        weekdays: "יום ראשון|יום שני|יום שלישי|יום רביעי|יום חמישי|יום שישי|יום שבת",
        months: "ינואר|פברואר|מרץ|אפריל|מאי|יוני|יולי|אוגוסט|ספטמבר|אוקטובר|נובמבר|דצמבר",
        days: "{} בינואר|{} בפברואר|{} במרץ|{} באפריל|{} במאי|{} ביוני|{} ביולי|{} באוגוסט|{} בספטמבר|\
            {} באוקטובר|{} בנובמבר|{} בדצמבר",
    },
    Names {
        language: "pl",
        weekdays: "niedziela|poniedziałek|wtorek|środa|czwartek|piątek|sobota",
        months: "styczeń|luty|marzec|kwiecień|maj|czerwiec|lipiec|sierpień|wrzesień|październik|listopad|grudzień",
        days: "{} stycznia|{} lutego|{} marca|{} kwietnia|{} maja|{} czerwca|{} lipca|{} sierpnia|{} września|\
            {} października|{} listopada|{} grudnia",
    },
    Names {
        language: "pt-BR",
        weekdays: "domingo|segunda-feira|terça-feira|quarta-feira|quinta-feira|sexta-feira|sábado",
        months: "janeiro|fevereiro|março|abril|maio|junho|julho|agosto|setembro|outubro|novembro|dezembro",
        days: "{} de janeiro|{} de fevereiro|{} de março|{} de abril|{} de maio|{} de junho|{} de julho|\
            {} de agosto|{} de setembro|{} de outubro|{} de novembro|{} de dezembro",
    },
    Names {
        language: "ru",
        weekdays: "воскресенье|понедельник|вторник|среда|четверг|пятница|суббота",
        months: "январь|февраль|март|апрель|май|июнь|июль|август|сентябрь|октябрь|ноябрь|декабрь",
        days: "{} января|{} февраля|{} марта|{} апреля|{} мая|{} июня|{} июля|{} августа|{} сентября|\
            {} октября|{} ноября|{} декабря",
    },
    Names {
        language: "tr",
        weekdays: "Pazar|Pazartesi|Salı|Çarşamba|Perşembe|Cuma|Cumartesi",
        months: "Ocak|Şubat|Mart|Nisan|Mayıs|Haziran|Temmuz|Ağustos|Eylül|Ekim|Kasım|Aralık",
        days: "{} Ocak|{} Şubat|{} Mart|{} Nisan|{} Mayıs|{} Haziran|{} Temmuz|{} Ağustos|{} Eylül|{} Ekim|\
            {} Kasım|{} Aralık",
    },
    Names {
        language: "uk",
        weekdays: "неділя|понеділок|вівторок|середа|четвер|пʼятниця|субота",
        months: "січень|лютий|березень|квітень|травень|червень|липень|серпень|вересень|жовтень|листопад|грудень",
        days: "{} січня|{} лютого|{} березня|{} квітня|{} травня|{} червня|{} липня|{} серпня|{} вересня|\
            {} жовтня|{} листопада|{} грудня",
    },
    Names {
        language: "vi",
        weekdays: "Chủ Nhật|Thứ Hai|Thứ Ba|Thứ Tư|Thứ Năm|Thứ Sáu|Thứ Bảy",
        months: "Tháng 1|Tháng 2|Tháng 3|Tháng 4|Tháng 5|Tháng 6|Tháng 7|Tháng 8|Tháng 9|Tháng 10|Tháng 11|\
            Tháng 12",
        days: "{} tháng 1|{} tháng 2|{} tháng 3|{} tháng 4|{} tháng 5|{} tháng 6|{} tháng 7|{} tháng 8|\
            {} tháng 9|{} tháng 10|{} tháng 11|{} tháng 12",
    },
    Names {
        language: "zh-CN",
        weekdays: "星期日|星期一|星期二|星期三|星期四|星期五|星期六",
        months: "一月|二月|三月|四月|五月|六月|七月|八月|九月|十月|十一月|十二月",
        days: "1月{}日|2月{}日|3月{}日|4月{}日|5月{}日|6月{}日|7月{}日|8月{}日|9月{}日|10月{}日|11月{}日|12月{}日",
    },
];

fn names() -> &'static Names {
    let language = &app().language;
    let code = language.split('-').next().unwrap_or_default();
    let of = |wanted: &str| NAMES.iter().find(|names| names.language == wanted);
    // Of two forms of one language there is only one here.
    of(language)
        .or_else(|| {
            NAMES
                .iter()
                .find(|names| names.language.split('-').next() == Some(code))
        })
        .unwrap_or(&NAMES[0])
}

fn nth(names: &str, number: usize) -> &str {
    names.split('|').nth(number).unwrap_or_default()
}

/// The name of a day of the week, by its number from 0 for Sunday.
#[must_use]
pub fn weekday_name(weekday: usize) -> String {
    nth(names().weekdays, weekday).to_owned()
}

/// The name of a month, by its number from 1 on.
#[must_use]
pub fn month_name(month: usize) -> String {
    nth(names().months, month.saturating_sub(1)).to_owned()
}

/// "April 12", for a day that comes again each year.
#[must_use]
pub fn day_of_year(shown: &DayTime) -> String {
    // In 2000 there was a 29th of February. What is too many leads into the next month.
    let shown = DayTime::of(start_of(2_000, shown.month, shown.day)).unwrap_or(*shown);
    let month = usize::try_from(shown.month - 1).unwrap_or(0);
    nth(names().days, month).replace("{}", &shown.day.to_string())
}
