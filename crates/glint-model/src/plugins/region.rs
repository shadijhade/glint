//! How the person has Windows write dates and times, in the words that JavaScript's `Intl` has for it. So a plugin that
//! writes a date into a sentence has the same clock and calendar as the rest of Glint.

/// What `Intl` calls Windows' `calendar` (`LOCALE_ICALENDARTYPE`): "gregory" for "1". Nothing for one that it doesn't
/// know, such as Korea's years since Dangun.
#[must_use]
pub fn calendar_called(calendar: &str) -> Option<&'static str> {
    Some(match calendar {
        // It is there once for each of some languages, with the names that they have for the months.
        "1" | "2" | "9" | "10" | "11" | "12" => "gregory",
        "3" => "japanese",
        "4" => "roc",
        "6" => "islamic-civil",
        "7" => "buddhist",
        "8" => "hebrew",
        "22" => "persian",
        "23" => "islamic-umalqura",
        _ => return None,
    })
}

/// What `Intl` calls the clock of a time that is written as this `picture` says (`LOCALE_STIMEFORMAT`): "h23" for
/// "HH:mm:ss", and "h12" for "h:mm:ss tt". Nothing for a picture without hours.
#[must_use]
pub fn hour_cycle_of(picture: &str) -> Option<&'static str> {
    // What stands between quotation marks is written as it is.
    let mut letters = picture.split('\'').step_by(2).flat_map(str::chars);
    letters.find_map(|letter| match letter {
        'H' => Some("h23"),
        'h' => Some("h12"),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_is_that_of_the_picture() {
        let cycles = ["HH:mm:ss", "H'h'mm", "h:mm:ss tt", "'Hours' tt h.mm", "", "mm:ss"].map(hour_cycle_of);
        let (day, half) = (Some("h23"), Some("h12"));
        assert_eq!(cycles, [day, day, half, half, None, None]);
    }

    #[test]
    fn a_calendar_has_the_name_that_a_plugin_can_use() {
        let calendars = ["1", "10", "23", "6", "5", ""].map(calendar_called);
        let known = ["gregory", "gregory", "islamic-umalqura", "islamic-civil"].map(Some);
        assert_eq!(calendars, [known[0], known[1], known[2], known[3], None, None]);
    }
}
