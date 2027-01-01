//! Lines in a language that is read from the right, with names, numbers and units in them that are read from the left. How
//! all that stands beside one another is up to marks that nobody sees. Unicode has newer ones than these, which set a part
//! apart from what is around it. What draws a text in Windows leaves them out of account.

use super::letters::{is_format, is_letter, is_mark, is_number, is_space};
use super::now::app;

/// They begin a part that is read from the left or from the right, whatever is around it, and end it.
const FROM_THE_LEFT: char = '\u{202a}';
const FROM_THE_RIGHT: char = '\u{202b}';
const PART_ENDS: char = '\u{202c}';

/// Letters without a shape: one of a language that is read from the left, and one from the right.
const LEFT: char = '\u{200e}';
const RIGHT: char = '\u{200f}';

const fn is_side(letter: char) -> bool {
    matches!(letter, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

const fn begins(letter: char) -> bool {
    matches!(
        letter,
        '\u{202a}' | '\u{202b}' | '\u{202d}' | '\u{202e}' | '\u{2066}'..='\u{2068}'
    )
}

const fn ends(letter: char) -> bool {
    matches!(letter, '\u{202c}' | '\u{2069}')
}

/// Whether it is a letter of Hebrew, Arabic or a script like them.
fn is_of_the_right(letter: char) -> bool {
    matches!(
        letter,
        '\u{590}'..='\u{8ff}'
            | '\u{fb1d}'..='\u{fdff}'
            | '\u{fe70}'..='\u{feff}'
            | '\u{10800}'..='\u{10fff}'
            | '\u{1e800}'..='\u{1efff}'
    ) && is_letter(letter)
}

/// Whether `text` is one of a language that is read from the right: such a letter is in it, or such a comma.
fn has_the_right(text: &str) -> bool {
    text.chars()
        .any(|letter| is_of_the_right(letter) || matches!(letter, '،' | '؛' | '؟'))
}

/// Whether `text` has marks that begin a part or end it, and not one for the other.
fn reaches_beyond(text: &str) -> bool {
    let mut open = 0_i64;
    for sign in text.chars() {
        open += i64::from(begins(sign)) - i64::from(ends(sign));
        if open < 0 {
            return true;
        }
    }
    open > 0
}

/// What of `text` is in none of the parts in it.
fn own_of(text: &str) -> String {
    let mut open = 0_i64;
    text.chars()
        .filter(|sign| {
            if begins(*sign) {
                open += 1;
                return false;
            }
            if ends(*sign) {
                open -= 1;
                return false;
            }
            open == 0
        })
        .collect()
}

/// Whether the first letter of `text` is one that is read from the right. A part in it says nothing about the rest.
fn is_from_the_right(text: &str) -> bool {
    let own = own_of(text);
    let first = own.chars().find(|letter| *letter == RIGHT || is_letter(*letter));
    first.is_some_and(|first| first == RIGHT || is_of_the_right(first))
}

fn without_sides(text: &str) -> String {
    text.chars().filter(|sign| !is_side(*sign)).collect()
}

/// `text` as a part of a sentence. In one that is read from the right it keeps its own direction.
#[must_use]
pub fn apart(text: &str) -> String {
    if !app().is_right_to_left || text.is_empty() {
        return text.to_owned();
    }
    // Some names have such marks to deceive. In a sentence they would turn around what comes after them as well.
    let text = if reaches_beyond(text) {
        without_sides(text)
    } else {
        text.to_owned()
    };
    let from = if is_from_the_right(&text) {
        FROM_THE_RIGHT
    } else {
        FROM_THE_LEFT
    };
    format!("{from}{text}{PART_ENDS}")
}

/// `name` without the marks that a sentence has. Nobody sees them, and a file with them is called something else.
#[must_use]
pub fn unmarked(name: &str) -> String {
    if app().is_right_to_left {
        without_sides(name)
    } else {
        name.to_owned()
    }
}

/// `line` in pieces: what stands in backticks is code, which each second piece is.
fn pieces(line: &str) -> Vec<(&str, bool)> {
    let mut pieces = Vec::new();
    let mut rest = line;
    let mut from = 0;
    while let Some((begun, after)) = rest.get(from..).and_then(|rest| rest.split_once('`')) {
        let begun = from + begun.len();
        match after.find('`') {
            Some(length) if length > 0 => {
                let (before, code) = rest.split_at(begun);
                let (code, after) = code.split_at(length + 2);
                pieces.extend([(before, false), (code, true)]);
                (rest, from) = (after, 0);
            }
            // Two beside each other are no code, and the second can begin some.
            Some(_) => from = begun + 1,
            None => break,
        }
    }
    pieces.push((rest, false));
    pieces
}

/// A `sentence` with what `put` gives for each name in it, "{n}". It is told whether the name stands in code.
#[must_use]
pub fn filled(sentence: &str, put: impl Fn(&str, bool) -> Option<String>) -> String {
    let mut line = String::with_capacity(sentence.len());
    for (piece, is_code) in pieces(sentence) {
        let mut rest = piece;
        while let Some((before, after)) = rest.split_once('{') {
            line.push_str(before);
            let long = after
                .bytes()
                .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
                .count();
            let (name, behind) = after.split_at(long);
            let value = behind
                .strip_prefix('}')
                .filter(|_| !name.is_empty())
                .and_then(|behind| Some((put(name, is_code)?, behind)));
            if let Some((value, behind)) = value {
                line.push_str(&value);
                rest = behind;
            } else {
                line.push('{');
                rest = after;
            }
        }
        line.push_str(rest);
    }
    line
}

/// Reads a text sign by sign, from any place in it.
struct Signs(Vec<char>);

impl Signs {
    fn at(&self, at: usize) -> Option<char> {
        self.0.get(at).copied()
    }

    /// Where the signs from `at` on end of which each `is_one`.
    fn run(&self, at: usize, is_one: impl Fn(char) -> bool) -> usize {
        let count = self.0.iter().skip(at).take_while(|sign| is_one(**sign)).count();
        at + count
    }

    fn is_word_at(&self, at: usize) -> bool {
        self.at(at).is_some_and(|sign| is_letter(sign) || is_number(sign))
    }

    /// Where the number ends that begins `at` this place, or what stands for one in a sentence: "{n}".
    fn number(&self, at: usize) -> Option<usize> {
        let is_signed = matches!(self.at(at), Some('-' | '+')) && !(at > 0 && self.is_word_at(at - 1));
        let at = at + usize::from(is_signed);
        if self.at(at) == Some('{') {
            let end = self.run(at + 1, |sign| sign.is_ascii_alphanumeric() || sign == '_');
            return (end > at + 1 && self.at(end) == Some('}')).then_some(end + 1);
        }
        if !self.at(at)?.is_ascii_digit() {
            return None;
        }
        let mut end = self.run(at, |sign| sign.is_ascii_digit() || matches!(sign, '.' | ','));
        // It ends with a digit: a point or a comma behind it is the sentence's.
        while !self.at(end - 1).is_some_and(|sign| sign.is_ascii_digit()) {
            end -= 1;
        }
        Some(end)
    }

    /// Where the numbers end that stand behind the one that ended `at` this place: " × 1080".
    fn times(&self, mut at: usize) -> usize {
        while (self.at(at), self.at(at + 1), self.at(at + 2)) == (Some(' '), Some('×'), Some(' '))
            && let Some(end) = self.number(at + 3)
        {
            at = end;
        }
        at
    }

    /// Where the unit ends that stands behind a number: " KB", "%".
    fn unit(&self, at: usize) -> Option<usize> {
        const UNITS: [&str; 18] = [
            "B", "KB", "MB", "GB", "TB", "Hz", "kHz", "kbps", "Mbps", "LUFS", "dpi", "fps", "px", "m", "mm", "cm", "s",
            "ms",
        ];
        let after = at + usize::from(self.at(at) == Some(' '));
        if self.at(after) == Some('%') {
            return Some(after + 1);
        }
        let end = self.run(after, |sign| is_letter(sign) || is_number(sign));
        let word: String = self.0.get(after..end)?.iter().collect();
        (after > at && UNITS.contains(&word.as_str())).then_some(end)
    }

    /// Where the numbers end that begin `at` this place, and are read from the left with what is behind them: "16 KB",
    /// "5-10 MB", "95 %", "{width} × {height}".
    fn measure(&self, at: usize) -> Option<usize> {
        let first = self.number(at)?;
        let range = match self.at(first) {
            Some('-' | '–') => self.number(first + 1).unwrap_or(first),
            _ => first,
        };
        let whole = self.unit(self.times(range)).or_else(|| self.unit(range));
        whole.or_else(|| {
            let end = self.times(first);
            (end > first).then_some(end)
        })
    }
}

/// `part` with each measure in it as a part of its own.
fn with_measures(part: &str) -> String {
    let signs = Signs(part.chars().collect());
    let mut line = String::with_capacity(part.len());
    let mut at = 0;
    while let Some(sign) = signs.at(at) {
        if let Some(end) = signs.measure(at) {
            line.push(FROM_THE_LEFT);
            line.extend(signs.0.iter().take(end).skip(at));
            line.push(PART_ENDS);
            at = end;
        } else {
            line.push(sign);
            at += 1;
        }
    }
    line
}

/// `part` with a mark before each sign that a Latin word begins with: ".gitignore", "*.tmp". It would stand at the word's
/// other side. Before it can be a bracket, a quotation mark, an Arabic word of one letter, or a Hebrew one with the hyphen
/// that joins it to the next.
fn with_signs_before(part: &str) -> String {
    let is_sign = |sign: char| "!#$&*+-./:<=>@\\^|~".contains(sign);
    let signs = Signs(part.chars().collect());
    // Where the signs begin that stand before a Latin word, looked at from `at`, and where they end.
    let found = |at: usize| {
        let long = signs.run(at, is_of_the_right);
        let joined = (long > at && signs.at(long) == Some('-')).then_some(long + 1);
        let single = (long == at + 1 && signs.at(long) != Some('-')).then_some(long);
        [joined, single, Some(at)].into_iter().flatten().find_map(|from| {
            let end = signs.run(from, is_sign);
            let is_before = signs
                .at(end)
                .is_some_and(|next| next.is_ascii_alphanumeric() || next == '{');
            (end > from && is_before).then_some((from, end))
        })
    };
    let mut line = String::with_capacity(part.len());
    let mut at = 0;
    loop {
        let opens = signs
            .at(at)
            .is_some_and(|sign| is_space(sign) || matches!(sign, '(' | '[' | '«' | '“' | '"'));
        let here = (at == 0).then(|| found(0)).flatten();
        let Some((from, end)) = here.or_else(|| opens.then(|| found(at + 1)).flatten()) else {
            let Some(sign) = signs.at(at) else { return line };
            line.push(sign);
            at += 1;
            continue;
        };
        line.extend(signs.0.iter().take(from).skip(at));
        line.push(LEFT);
        line.extend(signs.0.iter().take(end).skip(from));
        at = end;
    }
}

/// `part` with a mark behind each sign that a Latin word ends with: "Ctrl+=", "C++". After it can be what closes a bracket
/// or a sentence.
fn with_signs_after(part: &str) -> String {
    let signs = Signs(part.chars().collect());
    let mut line = String::with_capacity(part.len());
    let mut at = 0;
    while let Some(sign) = signs.at(at) {
        line.push(sign);
        at += 1;
        if !sign.is_ascii_alphabetic() {
            continue;
        }
        let end = signs.run(at, |sign| "+=-/*\\#".contains(sign));
        let closed = signs.run(end, |sign| ")]»”\".,:;?!،؛؟…".contains(sign));
        if end > at && signs.at(closed).is_none_or(is_space) {
            line.extend(signs.0.iter().take(end).skip(at));
            line.push(LEFT);
            at = end;
        }
    }
    line
}

/// A `sentence` as a language has it, with the Latin words and the numbers in it as they are read.
#[must_use]
pub fn in_order(sentence: &str) -> String {
    if !has_the_right(sentence) {
        return sentence.to_owned();
    }
    let parts = pieces(sentence).into_iter().map(|(part, is_code)| {
        // Whoever copies the code would have the marks in it too, and it would do something else.
        if is_code {
            format!("{FROM_THE_LEFT}{part}{PART_ENDS}")
        } else {
            with_signs_after(&with_signs_before(&with_measures(part)))
        }
    });
    parts.collect()
}

/// Whether mere signs with a space among them, as ", " and " (", come first in `rest`, and then something else that is read
/// from the left. An Arabic part can begin with such a thing as well: "30 إطار/ث".
fn then_another(rest: &[char]) -> bool {
    let is_sign =
        |sign: char| !(is_space(sign) || is_letter(sign) || is_number(sign) || is_mark(sign) || is_format(sign));
    let between = rest
        .iter()
        .take_while(|sign| is_space(**sign) || is_sign(**sign))
        .count();
    let (between, rest) = rest.split_at(between);
    let has_both = between.iter().any(|sign| is_space(*sign)) && between.iter().any(|sign| is_sign(*sign));
    let next = rest.iter().find(|sign| **sign != FROM_THE_RIGHT);
    let is_word = |sign: char| (is_letter(sign) || is_number(sign)) && !is_of_the_right(sign);
    has_both && (rest.first().is_some_and(|first| is_word(*first)) || next == Some(&FROM_THE_LEFT))
}

/// `line` with a mark behind each part that only signs set apart from the next. Without it what stands at both sides of the
/// signs is read from the left as if it were one, so "first, second" is shown the wrong way round.
fn in_turn(line: &str) -> String {
    let signs: Vec<char> = line.chars().collect();
    let mut open: Vec<char> = Vec::new();
    let mut last = None;
    let mut turned = String::with_capacity(line.len());
    for (at, sign) in signs.iter().copied().enumerate() {
        turned.push(sign);
        if begins(sign) {
            open.push(sign);
        } else if ends(sign) {
            // The side of what stands right before the end. That can be a part of this part, which ends here too.
            if !at.checked_sub(1).is_some_and(|before| ends(signs[before])) {
                last = open.last().copied();
            }
            open.pop();
            let rest = signs.get(at + 1..).unwrap_or_default();
            if open.is_empty() && last == Some(FROM_THE_LEFT) && then_another(rest) {
                turned.push(RIGHT);
            }
        }
    }
    turned
}

/// How long what makes a heading or a list of `line` in Markdown is, in bytes: "## ", "- ", "1. ".
fn begun(line: &str) -> usize {
    let mut at = 0;
    loop {
        let rest = line.get(at..).unwrap_or_default();
        let (first, _) = rest.split_once(' ').unwrap_or_default();
        let is_heading = (1..=6).contains(&first.len()) && first.bytes().all(|sign| sign == b'#');
        let is_numbered = first
            .strip_suffix(['.', ')'])
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()));
        if !(is_heading || is_numbered || matches!(first, "-" | "*" | "+" | ">")) {
            return at;
        }
        at += first.len() + 1;
    }
}

/// A whole `line`, read from the side that its language is written from. It is drawn from that of its first letter, so one
/// that begins with a Latin word needs a mark. What makes a heading or a list of it in Markdown stays in front.
#[must_use]
pub fn from_its_side(line: &str) -> String {
    if !app().is_right_to_left {
        return line.to_owned();
    }
    let own = own_of(line);
    // One without a word of its own, as "{name}: {value}", has the side of its parts.
    let said = if own.chars().any(is_letter) { own.as_str() } else { line };
    if !has_the_right(said) {
        return line.to_owned();
    }
    let turned = in_turn(line);
    if is_from_the_right(line) {
        return turned;
    }
    let (first, rest) = turned.split_at(begun(&turned));
    format!("{first}{RIGHT}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::now::{App, set_app};

    #[test]
    fn lines_have_the_marks_that_the_module_of_a_script_gives_them() {
        set_app(App {
            language: "ar".into(),
            is_right_to_left: true,
            ..App::default()
        });
        // Each line is what was asked for, the sentence, what fills it, and what came of it, as JSON.
        let gold: Vec<serde_json::Value> = include_str!("gold/sides.txt")
            .lines()
            .map(|line| serde_json::from_str(line).expect("a line of the list"))
            .collect();
        assert!(gold.len() > 100);
        for line in gold {
            let text = |at: usize| line[at].as_str().expect("a text");
            let made = match text(0) {
                "apart" => apart(text(1)),
                "order" => in_order(text(1)),
                "side" => from_its_side(text(1)),
                "filled" => {
                    let filled = filled(&in_order(text(1)), |name, is_code| {
                        let value = line[2][name].as_str()?;
                        Some(if is_code { value.to_owned() } else { apart(value) })
                    });
                    from_its_side(&filled)
                }
                other => panic!("what is \"{other}\"?"),
            };
            assert_eq!(made, line[3].as_str().expect("a text"), "{line}");
        }
    }

    #[test]
    fn a_language_that_is_read_from_the_left_has_no_marks() {
        set_app(App::default());
        assert_eq!(apart("שלום"), "שלום");
        assert_eq!(from_its_side("a.txt موجود"), "a.txt موجود");
        assert_eq!(unmarked("a\u{202e}b"), "a\u{202e}b");
        assert_eq!(
            filled("`{a}` and {a} or {b} {", |name, is_code| {
                (name == "a").then(|| if is_code { "code" } else { "text" }.to_owned())
            }),
            "`code` and text or {b} {"
        );
    }
}
