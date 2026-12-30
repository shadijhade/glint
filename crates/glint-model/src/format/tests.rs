use super::*;

/// Local noon on 14 October 2026, as Unix milliseconds.
fn noon_oct_14_2026() -> i64 {
    Local
        .with_ymd_and_hms(2026, 10, 14, 12, 0, 0)
        .single()
        .map(|d| d.timestamp_millis())
        .expect("noon exists on 14 October 2026 in every zone")
}

fn local_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    Local
        .with_ymd_and_hms(year, month, day, hour, minute, 0)
        .single()
        .map(|d| d.timestamp_millis())
        .expect("the test time exists in the local zone")
}

/// The first local day in the years scanned whose length in ms satisfies `want`, as its first moment and the
/// first moment of the next day. None when this PC's zone has no such day (a zone without daylight saving has
/// only 24-hour days).
fn a_day_where(want: impl Fn(i64) -> bool) -> Option<(i64, i64)> {
    for year in 2000..=2030 {
        for month in 1..=12 {
            for day in 1..=28 {
                let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
                    continue;
                };
                let (Some(start), Some(next)) = (midnight_of(date), date.succ_opt().and_then(midnight_of)) else {
                    continue;
                };
                if want(next - start) {
                    return Some((start, next));
                }
            }
        }
    }
    None
}

#[test]
fn sizes_read_in_units_of_1024() {
    assert_eq!(format_size_in(0, Some("en-US")), "0 B");
    assert_eq!(format_size_in(1536, Some("en-US")), "1.5 KB");
    assert_eq!(format_size_in(5 * 1024u64.pow(3), Some("en-US")), "5.0 GB");
    assert_eq!(format_size_in(245_127_203_117, Some("en-US")), "228 GB");
}

#[test]
fn sizes_round_to_whole_units_from_ten_up() {
    // 1280 bytes is 1.25 KB exactly. That tie rounds up, to "1.3".
    assert_eq!(format_size_in(1280, Some("en-US")), "1.3 KB");
    assert_eq!(format_size_in(1023, Some("en-US")), "1023 B");
    assert_eq!(format_size_in(12_345_678, Some("en-US")), "12 MB");
    // Ten or more units print whole, with the locale's grouping.
    assert_eq!(format_size_in(2000u64 * 1024u64.pow(4), Some("en-US")), "2.0 PB");
    assert_eq!(format_size_in(1023u64 * 1024u64.pow(5), Some("en-US")), "1,023 PB");
}

#[test]
fn durations_switch_units_at_ten_and_a_thousand() {
    assert_eq!(format_duration(0.42), "0.4 ms");
    assert_eq!(format_duration(1234.0), "1.23 s");
    assert_eq!(format_duration(12.3), "12 ms");
    // Ties round up.
    assert_eq!(format_duration(12.5), "13 ms");
    assert_eq!(format_duration(0.25), "0.3 ms");
    assert_eq!(format_duration(1125.0), "1.13 s");
}

#[test]
fn decimals_are_decided_on_the_exact_value() {
    assert_eq!(fixed(0.15, 1), "0.1", "stored a little below 0.15");
    assert_eq!(fixed(1.25, 1), "1.3");
    assert_eq!(fixed(2.5, 0), "3");
    assert_eq!(fixed(1.005, 2), "1.00");
    assert_eq!(fixed(9.995, 2), "9.99");
    assert_eq!(fixed(0.125, 2), "0.13");
    assert_eq!(fixed(99.95, 1), "100.0");
    assert_eq!(fixed(12.0, 0), "12");
    assert_eq!(fixed(0.0, 2), "0.00");
}

#[test]
fn numbers_have_an_exponent_only_when_they_are_huge_or_tiny() {
    assert_eq!(number_text(1.5), "1.5");
    assert_eq!(number_text(-0.0), "0");
    assert_eq!(number_text(1e21), "1e+21");
    assert_eq!(number_text(123_456_789_012_345_680_000.0), "123456789012345680000");
    assert_eq!(number_text(5e-7), "5e-7");
    assert_eq!(number_text(0.000_001), "0.000001");
    assert_eq!(number_text(f64::NAN), "NaN");
}

#[test]
fn dates_say_today_and_yesterday_against_the_given_now() {
    let noon = noon_oct_14_2026();
    assert!(format_date_in(noon - 3_600_000, Some(noon), Some("en-US"), Language::En).starts_with("Today "));
    assert!(format_date_in(noon - 86_400_000, Some(noon), Some("en-US"), Language::En).starts_with("Yesterday "));
}

#[test]
fn today_ends_at_the_next_midnight_however_long_the_day_is() {
    let Some((start, next)) = a_day_where(|length| length != DAY) else {
        return;
    };
    let now = start + 3_600_000;
    let hours = (next - start) / 3_600_000;
    // Half an hour before the next midnight is still today, though on a 25-hour day it is over 24 hours
    // after this one began.
    let late = next - 1_800_000;
    assert!(
        matches!(dated(late, now), Some(Dated::Today(_))),
        "late on a {hours}-hour day: {:?}",
        dated(late, now)
    );
    // Half an hour after it is not today, though on a 23-hour day it is under 24 hours after this one began.
    let early = next + 1_800_000;
    assert!(
        !matches!(dated(early, now), Some(Dated::Today(_))),
        "early after a {hours}-hour day: {:?}",
        dated(early, now)
    );
}

#[test]
fn the_cached_today_turns_over_at_the_next_midnight() {
    let Some((start, next)) = a_day_where(|length| length != DAY) else {
        return;
    };
    // Fill the cache while the day is still the one that started at `start`.
    let inside = start + 3_600_000;
    let _ = format_date_shared(inside, inside, Language::En);
    // Half an hour after midnight, a moment of the day that just ended reads as yesterday, not today.
    let after = next + 1_800_000;
    let said = format_date_shared(start + 1_800_000, after, Language::En);
    assert!(said.starts_with("Yesterday "), "got {said:?}");
}

#[test]
fn older_dates_show_the_day_and_the_year() {
    let noon = noon_oct_14_2026();
    let january = local_ms(2026, 1, 2, 9, 5);
    let text = format_date_in(january, Some(noon), Some("en-US"), Language::En);
    assert!(text.contains("2026"), "got {text:?}");
    assert!(text.starts_with("Jan 2, 2026 "), "got {text:?}");
}

#[test]
fn sizes_decide_on_the_exact_value_not_a_false_tie() {
    // This many bytes is a hair under 2.05 PB. Its value times ten lands on exactly 20.5 in floating point, so
    // rounding by "times ten, add a half, floor" gave "2.1 PB"; the exact value gives "2.0".
    assert_eq!(format_size_in(2_308_094_809_027_379, Some("en-US")), "2.0 PB");
    assert_eq!(format_size_in(2_871_044_762_448_691, Some("en-US")), "2.5 PB");
    // The same goes for durations: 0.15 is stored below 0.15, so it prints "0.1 ms".
    assert_eq!(format_duration(0.15), "0.1 ms");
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
fn short_dates_follow_the_locales_order() {
    let noon = noon_oct_14_2026();
    let january = local_ms(2026, 1, 2, 9, 5);
    let us = format_date_in(january, Some(noon), Some("en-US"), Language::En);
    assert!(us.starts_with("Jan 2, 2026 "), "got {us:?}");
    let gb = format_date_in(january, Some(noon), Some("en-GB"), Language::En);
    // Windows writes the day as "02" here, older data as "2"; either way the day comes first.
    assert!(
        gb.starts_with("02 Jan 2026 ") || gb.starts_with("2 Jan 2026 "),
        "got {gb:?}"
    );
    // German writes the day first, with a dot after it.
    let de = format_date_in(january, Some(noon), Some("de-DE"), Language::En);
    assert!(de.starts_with("2. "), "got {de:?}");
    assert!(de.contains("Jan") && de.contains("2026"), "got {de:?}");
    // Arabic (Saudi Arabia) may use another calendar and other digits; it must give a date and not panic.
    let ar = format_date_in(january, Some(noon), Some("ar-SA"), Language::En);
    assert!(ar.chars().count() > 6, "got {ar:?}");
    assert!(!ar.starts_with("Today"), "got {ar:?}");
}

#[test]
fn today_and_yesterday_go_through_the_catalog() {
    let noon = noon_oct_14_2026();
    let a = format_date_in(noon - 3_600_000, Some(noon), Some("en-US"), Language::En);
    let b = format_date_in(noon - 86_400_000, Some(noon), Some("en-US"), Language::En);
    assert!(a.starts_with("Today "), "got {a:?}");
    assert!(b.starts_with("Yesterday "), "got {b:?}");
    // The pseudo-language brackets each whole text: the time goes inside the day sentence's brackets, so the
    // day and the time are one text and not two put side by side.
    let pseudo = |ms| format_date_in(ms, Some(noon), Some("en-US"), Language::Pseudo);
    for said in [pseudo(noon - 3_600_000), pseudo(noon - 86_400_000)] {
        assert!(said.starts_with('[') && said.ends_with(']'), "got {said:?}");
    }
}

#[test]
fn a_time_is_dated_as_format_date_says_it() {
    let noon = noon_oct_14_2026();
    let (hour_ago, day_ago) = (noon - 3_600_000, noon - 86_400_000);
    let said = |ms| format_date(ms, Some(noon), Language::En);
    match dated(hour_ago, noon) {
        Some(Dated::Today(time)) => assert_eq!(said(hour_ago), format!("Today {time}")),
        other => panic!("an hour before noon is today, not {other:?}"),
    }
    match dated(day_ago, noon) {
        Some(Dated::Yesterday(time)) => assert_eq!(said(day_ago), format!("Yesterday {time}")),
        other => panic!("a day before noon is yesterday, not {other:?}"),
    }
    let january = local_ms(2026, 1, 2, 9, 5);
    assert_eq!(dated(january, noon), Some(Dated::Other(said(january))));
    assert_eq!(dated(0, noon), None);
}

#[test]
fn the_full_date_of_a_named_locale_is_not_taken_from_the_cache() {
    let ms = local_ms(2026, 10, 14, 12, 0);
    let us = format_full_date_in(ms, Some("en-US"));
    let de = format_full_date_in(ms, Some("de-DE"));
    assert_ne!(us, de, "a named locale is not served another locale's text");
}

#[test]
fn the_short_date_of_a_named_locale_is_not_taken_from_the_cache() {
    let ms = local_ms(2026, 1, 2, 9, 5);
    let us = format_date_in(ms, None, Some("en-US"), Language::En);
    let de = format_date_in(ms, None, Some("de-DE"), Language::En);
    assert_ne!(us, de, "a named locale is not served another locale's text");
}

#[test]
fn a_now_outside_the_calendar_does_not_overflow_its_day() {
    let ms = local_ms(2026, 10, 14, 12, 0);
    for now in [i64::MIN, i64::MAX] {
        // A `now` past the calendar still has a day to compare against, without wrapping around.
        let _ = format_date(ms, Some(now), Language::En);
        let _ = format_date_shared(ms, now, Language::En);
    }
}

#[test]
fn a_day_without_a_time_is_said_as_a_date_is() {
    let day = crate::calendar::days_from_civil(2026, 10, 3);
    let said = format_day_number(day, Language::En);
    assert_eq!(said, format_day_text("2026-10-03", Language::En));
    // The date of a file of that day has it too, before the time.
    let of_a_file = format_date(local_ms(2026, 10, 3, 9, 5), None, Language::En);
    assert!(
        !said.is_empty() && of_a_file.starts_with(&said),
        "{said:?} and {of_a_file:?}"
    );
    assert_ne!(said, format_day_number(day + 1, Language::En));
    for none in [
        "",
        "soon",
        "2026-10",
        "2026-13-01",
        "2026-02-30",
        "2026-10-03-1",
        "2026-10-03T09:00",
    ] {
        assert_eq!(format_day_text(none, Language::En), "", "{none:?}");
    }
    assert_eq!(format_day_number(i64::MAX / 2, Language::En), "");
}

#[test]
fn today_is_the_day_of_now() {
    let before = crate::calendar::civil_from_days(today());
    let now = Local::now().date_naive();
    let after = crate::calendar::civil_from_days(today());
    // Unless the day ended in between.
    let now = (i64::from(now.year()), now.month(), now.day());
    assert!(now == before || now == after, "{now:?}, {before:?}, {after:?}");
}

#[test]
fn a_zero_date_is_empty() {
    assert_eq!(format_date(0, None, Language::En), "");
    assert_eq!(format_full_date(0), "");
}

#[test]
fn counts_are_grouped_and_plural_for_anything_but_one() {
    assert_eq!(format_count_in(1234, Some("en-US")), "1,234");
    assert_eq!(plural_in(1, "item", Some("en-US"), Language::En), "1 item");
    assert_eq!(plural_in(0, "item", Some("en-US"), Language::En), "0 items");
    assert_eq!(plural_in(3, "item", Some("en-US"), Language::En), "3 items");
}

#[test]
fn counts_go_through_the_catalog_as_two_texts() {
    // The pseudo-language translates every text, so it shows which one was asked for.
    assert_eq!(plural_in(1, "file", Some("en-US"), Language::Pseudo), "[1 fíĺé ··]");
    assert_eq!(
        plural_in(1234, "file", Some("en-US"), Language::Pseudo),
        "[1,234 fíĺéš ··]"
    );
    // A catalog without the noun's texts: the English.
    assert_eq!(
        plural_in(2, "no such noun", Some("en-US"), Language::ZhHans),
        "2 no such nouns"
    );
    assert_eq!(
        plural_in(2, "no such noun", Some("en-US"), Language::Ar),
        "2 no such nouns",
        "a form the catalog lacks falls back to the other text, then the English"
    );
    // Arabic's forms: each count reads the form its number asks for, where ar.po has it.
    for (n, form) in [(0, "zero"), (2, "two"), (5, "few"), (12, "many")] {
        if let Some(said) = crate::i18n::translate_form(Language::Ar, form, "{n} files") {
            let shown = said.replace("{n}", &format_count_in(n, Some("en-US")));
            assert_eq!(
                plural_in(n, "file", Some("en-US"), Language::Ar),
                shown,
                "{n} files ({form})"
            );
        }
    }
}

#[test]
fn russian_counts_agree_with_their_last_digits() {
    let files = |n| plural_in(n, "file", Some("en-US"), Language::Ru);
    assert_eq!(
        [0, 1, 2, 5, 11, 12, 21, 22, 25].map(files),
        [
            "0 файлов",
            "1 файл",
            "2 файла",
            "5 файлов",
            "11 файлов",
            "12 файлов",
            "21 файл",
            "22 файла",
            "25 файлов",
        ]
    );
    // The text for 1 opens one folder in one tab, so 21 has a sentence of its own.
    let open = |n| {
        plural_sentence_in(
            n,
            "Open {n} folder in a new tab",
            "Open {n} folders in new tabs",
            &[],
            Some("en-US"),
            Language::Ru,
        )
    };
    assert_eq!(open(1), "Открыть 1 папку в новой вкладке");
    assert_eq!(open(21), "Открыть 21 папку в новых вкладках");
}

#[test]
fn brazilian_portuguese_numbers_and_nouns() {
    crate::i18n::speaking(Language::PtBr, || {
        assert_eq!(format_size_in(1536, Some("pt-BR")), "1,5 KB");
        assert_eq!(format_duration_in(0.42, Some("pt-BR")), "0,4 ms");
        assert_eq!(format_duration_in(1234.0, Some("pt-BR")), "1,23 s");
        assert_eq!(plural(1, "folder"), "1 pasta");
        assert_eq!(plural(2, "folder"), "2 pastas");
        assert_eq!(plural(0, "file"), "0 arquivos");
        assert_eq!(plural(1, "file"), "1 arquivo");
        assert_eq!(plural(2, "file"), "2 arquivos");
        assert_eq!(plural(2, "item"), "2 itens");
        assert_eq!(plural(2, "label"), "2 rótulos");
    });
}

/// The groups came from Windows' region and the decimals had a point, so a Glint on a German region wrote "1.023 KB"
/// beside "1.5 KB". The language has no say in either.
#[test]
fn decimals_follow_the_region_as_the_groups_do() {
    let written = |locale| {
        [
            format_size_in(1023 * 1024, locale),
            format_size_in(1536, locale),
            format_duration_in(0.42, locale),
            format_duration_in(1234.0, locale),
            format_decimal_in(3.16, 1, locale),
            format_number_in(44.1, locale),
            format_number_in(48.0, locale),
        ]
    };
    let comma = ["1.023 KB", "1,5 KB", "0,4 ms", "1,23 s", "3,2", "44,1", "48"];
    let point = ["1,023 KB", "1.5 KB", "0.4 ms", "1.23 s", "3.2", "44.1", "48"];
    for language in [Language::En, Language::De, Language::PtBr, Language::Ar] {
        crate::i18n::speaking(language, || {
            assert_eq!(written(Some("de-DE")), comma, "{language:?}");
            assert_eq!(written(Some("pt-BR")), comma, "{language:?}");
            assert_eq!(written(Some("en-US")), point, "{language:?}");
            // As in English until the window asks for Windows' settings, so that tests read the same on every PC.
            assert_eq!(written(None), point, "{language:?}");
        });
    }
}

#[test]
fn polish_counts_agree_with_their_last_digits() {
    let files = |n| plural_in(n, "file", Some("en-US"), Language::Pl);
    assert_eq!(
        [0, 1, 2, 4, 5, 11, 12, 14, 21, 22, 25].map(files),
        [
            "0 plików",
            "1 plik",
            "2 pliki",
            "4 pliki",
            "5 plików",
            "11 plików",
            "12 plików",
            "14 plików",
            "21 plików",
            "22 pliki",
            "25 plików",
        ]
    );
}

#[test]
fn hebrew_counts_use_their_dual_form() {
    let ago = |n| plural_sentence_in(n, "{n} day ago", "{n} days ago", &[], Some("en-US"), Language::He);
    assert_eq!(ago(1), "לפני יום");
    assert_eq!(ago(2), "לפני יומיים");
    assert_eq!(ago(3), "לפני 3 ימים");
    let files = |n| plural_in(n, "file", Some("en-US"), Language::He);
    assert_eq!(files(0), "0 קבצים");
    assert_eq!(files(1), "קובץ אחד");
    assert_eq!(files(2), "2 קבצים");
    assert_eq!(files(5), "5 קבצים");
}

#[test]
fn a_counts_sentences_are_two_texts_filled_in_one_pass() {
    let ago = |n, language| plural_sentence_in(n, "{n} day ago", "{n} days ago", &[], Some("en-US"), language);
    assert_eq!(ago(1, Language::En), "1 day ago");
    assert_eq!(ago(0, Language::En), "0 days ago");
    assert_eq!(ago(1234, Language::En), "1,234 days ago");
    // The pseudo-language translates every text, so it shows which one was asked for.
    assert_eq!(ago(1, Language::Pseudo), "[1 ďáý áğó ··]");
    assert_eq!(ago(3, Language::Pseudo), "[3 ďáýš áğó ···]");
    // The sentence's other parts are filled in the same pass, so a value goes in as it is.
    assert_eq!(
        plural_sentence_in(
            2,
            "{n} entry in {name}",
            "{n} entries in {name}",
            &[("name", "{n}.zip")],
            Some("en-US"),
            Language::En
        ),
        "2 entries in {n}.zip"
    );
}

#[test]
fn a_counts_whole_sentence_keeps_the_languages_grammar() {
    // German puts the noun in the dative after "vor": the count on its own ("3 Tage") can't be built into the
    // sentence, so the whole sentence is translated.
    assert_eq!(plural_in(3, "day", Some("en-US"), Language::De), "3 Tage");
    assert_eq!(
        plural_sentence_in(3, "{n} day ago", "{n} days ago", &[], Some("en-US"), Language::De),
        "vor 3 Tagen"
    );
}

#[test]
fn grouping_strings_become_numfmt_codes() {
    assert_eq!(grouping_code("3;0"), 3);
    assert_eq!(grouping_code("3;2;0"), 32);
    assert_eq!(grouping_code(""), 3);
    // Region settings' "123456789": no grouping.
    assert_eq!(grouping_code("0"), 0);
    assert_eq!(grouping_code("0;0"), 0);
}

#[test]
fn groups_follow_their_sizes_from_the_right() {
    let grouped = |grouping, digits: &str| {
        let mut out = String::new();
        DigitGroups::from_code(",".into(), grouping).push(&mut out, digits);
        out
    };
    assert_eq!(grouped(3, "1234567"), "1,234,567");
    assert_eq!(grouped(3, "123456"), "123,456");
    assert_eq!(grouped(32, "1234567"), "12,34,567");
    assert_eq!(grouped(32, "123456789"), "12,34,56,789");
    assert_eq!(grouped(0, "1234567"), "1234567");
    assert_eq!(grouped(3, "999"), "999");
    assert_eq!(grouped(3, "0"), "0");
}

#[test]
fn numbers_are_written_as_in_english_until_the_window_asks_for_windows_settings() {
    // No test calls `use_windows_numbers`, so this holds on a Windows that writes "1.204" and "1,5" too.
    assert_eq!(format_count(1204), "1,204");
    assert_eq!(format_size(1_024_000), "1,000 KB");
    assert_eq!(format_size(1536), "1.5 KB");
    assert_eq!(format_decimal(1.5, 1), "1.5");
    assert_eq!(format_number(1.5), "1.5");
}

/// The result of Windows' `GetNumberFormatEx` for `digits` with the locale's separator and grouping, which is
/// how Glint formatted numbers before grouping moved here. `DigitGroups::push` is checked against it.
fn windows_grouped(digits: &str, locale: Option<&str>) -> String {
    let groups = DigitGroups::read(locale);
    Locale::new(locale)
        .group_digits(digits, &groups.separator, groups.grouping)
        .expect("Windows formats a whole number")
}

#[test]
fn digits_are_grouped_as_windows_groups_them() {
    for locale in ["en-US", "de-DE", "fr-FR", "de-CH", "hi-IN", "ar-SA", "ja-JP"] {
        for digits in [
            "0",
            "7",
            "42",
            "999",
            "1000",
            "1234",
            "12345",
            "123456",
            "1234567",
            "12345678901",
            "18446744073709551615",
        ] {
            let mut ours = String::new();
            DigitGroups::read(Some(locale)).push(&mut ours, digits);
            assert_eq!(ours, windows_grouped(digits, Some(locale)), "{digits} in {locale}");
        }
    }
}

/// Cost of formatting a size, which every visible row and tile does on every frame, compared with the
/// earlier implementation (rounding as text, reading the locale and grouping digits by Windows on every call).
/// Run with --ignored --nocapture, in release.
#[test]
#[ignore = "a timing measurement: run it with --ignored in release"]
fn sizes_cost_little() {
    // Sizes spread over every unit, as a folder's files are.
    let sizes: Vec<u64> = (0..200_000u64)
        .map(|i| i.wrapping_mul(2_654_435_761) % (1u64 << (10 + i % 34)))
        .collect();
    let before = |bytes: u64| {
        if bytes < 1024 {
            return format!("{bytes} B");
        }
        let (mut value, mut unit) = (nearest_f64(bytes), 0);
        while value >= 1024.0 && unit < UNITS.len() - 1 {
            value /= 1024.0;
            unit += 1;
        }
        let number = if value < 10.0 {
            fixed(value, 1)
        } else {
            windows_grouped(&format!("{}", value.round()), None)
        };
        format!("{number} {}", UNITS[unit])
    };
    let time = |write: &dyn Fn(u64) -> String| {
        let started = std::time::Instant::now();
        let length: usize = sizes.iter().map(|&bytes| write(bytes).len()).sum();
        (
            nearest_f64(started.elapsed().as_nanos()) / nearest_f64(sizes.len()),
            length,
        )
    };
    assert!(
        sizes.iter().all(|&bytes| format_size(bytes) == before(bytes)),
        "the same text"
    );
    let (now, _) = time(&format_size);
    let (then, _) = time(&before);
    println!("a size: {now:.0} ns now, {then:.0} ns before ({:.0}x)", then / now);
}

#[test]
fn shared_dates_say_what_the_plain_ones_say() {
    let now = now_ms();
    for ms in [
        now,
        now - 3_600_000,
        now - DAY,
        now - 40 * DAY,
        local_ms(2020, 2, 29, 23, 59),
    ] {
        assert_eq!(
            &*format_date_shared(ms, now, Language::En),
            format_date(ms, None, Language::En).as_str()
        );
    }
    assert_eq!(&*format_date_shared(0, now, Language::En), "");
    // Asking twice hands out the same text, not a new one.
    let first = format_date_shared(now - 40 * DAY, now, Language::En);
    let again = format_date_shared(now - 40 * DAY, now, Language::En);
    assert!(Arc::ptr_eq(&first, &again));
}

#[test]
fn moments_of_one_minute_share_a_label_and_the_next_minute_has_its_own() {
    let noon = noon_oct_14_2026();
    let minute = noon - 3_600_000 - (noon - 3_600_000).rem_euclid(MINUTE);
    let first = format_date_shared(minute + 1, noon, Language::En);
    let later = format_date_shared(minute + 59_999, noon, Language::En);
    assert!(Arc::ptr_eq(&first, &later), "{first:?} and {later:?}");
    assert_eq!(&*first, format_date(minute + 59_999, Some(noon), Language::En).as_str());
    let next = format_date_shared(minute + MINUTE, noon, Language::En);
    assert_ne!(first, next);
    // Midnight is on a minute: the last moment of yesterday stays yesterday's.
    let midnight = local_midnight(noon);
    assert!(format_date_shared(midnight - 1, noon, Language::En).starts_with("Yesterday "));
    assert!(format_date_shared(midnight, noon, Language::En).starts_with("Today "));
}

#[test]
fn the_cached_labels_follow_the_day_of_the_now_given() {
    let noon = noon_oct_14_2026();
    let ms = noon - 3_600_000;
    let today = format_date_shared(ms, noon, Language::En);
    assert!(today.starts_with("Today "), "got {today:?}");
    // The next day, the same moment is yesterday's: the label cached for the old day is not served again.
    let next_day = format_date_shared(ms, noon + DAY, Language::En);
    assert!(next_day.starts_with("Yesterday "), "got {next_day:?}");
}

#[test]
fn a_day_without_its_time_is_the_time_alone_today() {
    let now = now_ms();
    let noon = local_midnight(now) + 12 * 3_600_000;
    let said = |ms: i64| format_day_shared(ms, noon, Language::En).to_string();
    let full = |ms: i64| format_date_shared(ms, noon, Language::En).to_string();
    let this_morning = noon - 3 * 3_600_000;
    assert_eq!(format!("Today {}", said(this_morning)), full(this_morning));
    assert_eq!(said(noon - DAY), "Yesterday");
    let older = noon - 40 * DAY;
    let day = said(older);
    assert!(
        !day.is_empty() && full(older).starts_with(&format!("{day} ")),
        "{day} of {}",
        full(older)
    );
    assert_eq!(said(0), "");
    assert_eq!(
        &*format_day_shared(noon - DAY, noon, Language::De),
        crate::i18n::translate(Language::De, "Yesterday")
    );
}

#[test]
fn the_short_date_picture_is_worked_out_once() {
    let first = user_short_picture();
    let date = local_datetime(local_ms(2026, 1, 2, 9, 5)).expect("2 January 2026 is a local date");
    let written = Locale::default().date(&moment(&date), first);
    assert!(written.is_ok_and(|text| !text.is_empty()), "the picture writes a date");
    assert!(std::ptr::eq(first, user_short_picture()));
}

#[test]
fn sizes_round_exactly_at_the_edges() {
    // Just under ten units rounds up to "10.0"; ten units exactly is whole.
    assert_eq!(format_size_in(10_239, Some("en-US")), "10.0 KB");
    assert_eq!(format_size_in(10_240, Some("en-US")), "10 KB");
    assert_eq!(format_size_in(1_048_575, Some("en-US")), "1,024 KB");
    assert_eq!(format_size_in(1_048_576, Some("en-US")), "1.0 MB");
    assert_eq!(format_size_in(u64::MAX, Some("en-US")), "16,384 PB");
    assert_eq!(format_size_in(1023u64 * 1024u64.pow(5), Some("de-DE")), "1.023 PB");
}

/// Beside Arabic words the unit would be drawn before its number.
#[test]
fn a_size_and_a_time_keep_their_unit_after_the_number_beside_arabic_words() {
    use crate::i18n::speaking;
    let said = |language| speaking(language, || (format_size(1536), format_duration(72.0)));
    assert_eq!(
        said(Language::Ar),
        ("\u{202A}1.5 KB\u{202C}".into(), "\u{202A}72 ms\u{202C}".into())
    );
    assert_eq!(said(Language::En), ("1.5 KB".into(), "72 ms".into()));
    assert_eq!(said(Language::De), ("1.5 KB".into(), "72 ms".into()));
    // A time too, wherever its letters are Latin ones.
    assert_eq!(in_order("9:31 PM".into(), Language::Ar), "\u{202A}9:31 PM\u{202C}");
    for as_it_is in ["21:31", "9:31 م", ""] {
        assert_eq!(in_order(as_it_is.into(), Language::Ar), as_it_is);
    }
    let rate = |language| speaking(language, || format_frame_rate(23_976));
    assert_eq!(rate(Language::Ar), "\u{202A}23.976 fps\u{202C}");
    // So does a height after its width, though no letters are in them.
    let across = |language| speaking(language, || format_dimensions(1920, 1080));
    assert_eq!(across(Language::Ar), "\u{202A}1920 × 1080\u{202C}");
    assert_eq!(across(Language::En), "1920 × 1080");
}

/// Bug: they stood in Latin letters beside sentences that write them in Russian ones, such as "61 KB из 64 КБ".
#[test]
fn units_are_in_russian_letters_in_russian() {
    let sizes = [512, 1536, 12 << 20, 3 << 30, 5 << 40, 7 << 50].map(format_size);
    assert_eq!(sizes, ["512 B", "1.5 KB", "12 MB", "3.0 GB", "5.0 TB", "7.0 PB"]);
    crate::i18n::speaking(Language::Ru, || {
        let sizes = [512, 1536, 12 << 20, 3 << 30, 5 << 40, 7 << 50].map(format_size);
        assert_eq!(sizes, ["512 Б", "1.5 КБ", "12 МБ", "3.0 ГБ", "5.0 ТБ", "7.0 ПБ"]);
        assert_eq!([72., 1234.].map(format_duration), ["72 мс", "1.23 с"]);
        assert_eq!(format_frame_rate(60_000), "60 кадр/с");
    });
}

#[test]
fn a_frame_rate_has_the_decimals_it_needs() {
    let rates = [23_976, 24_000, 29_970, 59_940, 119_880, 500, 1_000_000].map(format_frame_rate);
    let said = [
        "23.976 fps",
        "24 fps",
        "29.97 fps",
        "59.94 fps",
        "119.88 fps",
        "0.5 fps",
        "1000 fps",
    ];
    assert_eq!(rates, said);
}
