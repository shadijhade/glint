//! Moments of a video as the person reads and types them: "1:02.5".

use glint_plugin::fault::{Done, Fault};
use glint_plugin::letters::trimmed;
use glint_plugin::now::app;
use glint_plugin::{js, say};

/// A moment, as exact as it is: "1:02.5", or "1:00:02" once there are hours.
#[must_use]
pub fn time_text(second: f64) -> String {
    let all = js::round(second * 1_000.0);
    let of = |milliseconds: f64| (all / milliseconds).floor();
    let (hours, minutes, seconds) = (of(3_600_000.0), of(60_000.0) % 60.0, of(1_000.0) % 60.0);
    let clock = if hours > 0.0 {
        format!("{hours}:{minutes:0>2}:{seconds:0>2}")
    } else {
        format!("{minutes}:{seconds:0>2}")
    };
    let part = format!("{:0>3}", all % 1_000.0);
    match part.trim_end_matches('0') {
        "" => clock,
        part => format!("{clock}{}{part}", app().decimal),
    }
}

/// The second that somebody typed: "1:02.5", "62.5" or "0:01:02,5".
///
/// # Errors
///
/// When it is no time.
pub fn second_in(text: &str) -> Done<f64> {
    let wrong = || {
        Fault::said(say!(
            "“{text}” is no time. One looks like {time}",
            text = text,
            time = time_text(62.5)
        ))
    };
    let parts: Vec<&str> = trimmed(text).split(':').collect();
    let (last, before) = parts
        .split_last()
        .filter(|(_, before)| before.len() < 3)
        .ok_or_else(wrong)?;
    let is_whole = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let (whole, part) = last.split_once(['.', ',']).unwrap_or((last, ""));
    let is_right = before.iter().all(|part| is_whole(part)) && is_whole(whole) && (part.is_empty() || is_whole(part));
    if !is_right {
        return Err(wrong());
    }
    let minutes = before.iter().fold(0.0, |all, part| all * 60.0 + js::number(part));
    Ok(minutes * 60.0 + js::number(&format!("{whole}.{part}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_are_read_as_people_type_them() {
        for (text, second) in [
            ("62.5", 62.5),
            ("1:02,5", 62.5),
            (" 0:01:02.5 ", 62.5),
            ("1:00:00", 3_600.0),
            ("7.", 7.0),
            ("0", 0.0),
        ] {
            assert_eq!(second_in(text), Ok(second), "{text}");
        }
        for text in ["", "abc", "-5", "1:2:3:4", "1:", ":5", "1.2.3", "1:2.5:3", "5 5"] {
            let Err(Fault::Said(why)) = second_in(text) else {
                panic!("{text} is a time");
            };
            assert!(why.ends_with("One looks like 1:02.5"), "{why}");
        }
    }

    #[test]
    fn a_moment_is_written_as_exact_as_it_is() {
        for (second, text) in [
            (0.0, "0:00"),
            (62.5, "1:02.5"),
            (3_602.0, "1:00:02"),
            (59.999_6, "1:00"),
            (0.05, "0:00.05"),
            (36_000.001, "10:00:00.001"),
        ] {
            assert_eq!(time_text(second), text);
        }
    }
}
