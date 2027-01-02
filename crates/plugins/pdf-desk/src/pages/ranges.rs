//! Pages as people write them: "1-3, 5, 8-".

use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::{js, say};

/// Pages that follow one another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    /// The first of them, from 1 on.
    pub first: usize,
    /// The last of them.
    pub last: usize,
}

impl Range {
    /// It as a person writes it.
    #[must_use]
    pub fn text(self) -> String {
        let Self { first, last } = self;
        if first == last {
            first.to_string()
        } else {
            format!("{first}-{last}")
        }
    }
}

/// The ranges in what the person typed, for a file with `count` pages, and what is wrong with the first that is.
#[must_use]
pub fn ranges_in(text: &str, count: usize) -> (Vec<Range>, Option<String>) {
    const EXAMPLE: &str = "1-3, 5, 8-";
    let (mut ranges, count) = (Vec::new(), nearest_f64(count));
    for part in text.split([',', ';']).map(trimmed).filter(|part| !part.is_empty()) {
        let Some((first, last)) = range_in(part, count) else {
            let problem = say!(
                "“{text}” isn't a list of pages. Write it as {example}",
                text = part,
                example = EXAMPLE
            );
            return (ranges, Some(problem));
        };
        if last > count {
            let problem = say!(
                "There are only {n} pages, and no page {page}",
                n = count,
                page = js::text(last)
            );
            return (ranges, Some(problem));
        }
        ranges.push(Range {
            first: saturating_usize(first),
            last: saturating_usize(last),
        });
    }
    (ranges, None)
}

/// The first and the last page of "3", "3-5", "-5" or "3-".
fn range_in(text: &str, count: f64) -> Option<(f64, f64)> {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let (from, left) = text.split_at(digits(text));
    let left = left.trim_start_matches(is_space);
    let behind = left.strip_prefix(['-', '–']);
    let to = behind.unwrap_or(left).trim_start_matches(is_space);
    let is_range = behind.is_some();
    if digits(to) < to.len() || (from.is_empty() && to.is_empty()) || (!is_range && !from.is_empty() && !to.is_empty())
    {
        return None;
    }
    let number = |digits: &str, usual: f64| if digits.is_empty() { usual } else { js::number(digits) };
    let first = number(from, 1.0);
    let last = if is_range { number(to, count) } else { first };
    (first >= 1.0 && first <= last).then_some((first, last))
}

/// Page numbers as a person writes them: 1, 2, 3 and 5 are "1-3, 5".
#[must_use]
pub fn ranges_of(numbers: impl IntoIterator<Item = usize>) -> String {
    let mut ranges: Vec<Range> = Vec::new();
    for number in numbers {
        match ranges.last_mut() {
            Some(before) if before.last + 1 == number => before.last = number,
            _ => ranges.push(Range {
                first: number,
                last: number,
            }),
        }
    }
    let texts: Vec<String> = ranges.into_iter().map(Range::text).collect();
    texts.join(", ")
}
