//! What each line of a text ends in, and the same once the text was changed: a line that is still there keeps its own.

use std::collections::HashMap;
use std::hash::Hash;

/// How deep the lines between two that match are looked at in the same way. Deeper ones count as new.
const DEEPEST: usize = 32;

/// What ends a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Lf,
    CrLf,
    Cr,
}

impl End {
    fn text(self) -> &'static str {
        match self {
            End::Lf => "\n",
            End::CrLf => "\r\n",
            End::Cr => "\r",
        }
    }
}

/// What the lines of a text end in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ends {
    /// All in the same.
    All(End),
    /// Some in `\n` and some in `\r\n`: the text as it was, each line ended by `\n` alone, and what each ends in.
    Mixed(String, Vec<End>),
}

impl Ends {
    /// Takes `text` apart: into the same with each line ended by `\n` alone, as [`FirstLines`] shows it, and what they
    /// ended in. A text of one line gets Windows' line ends when more are written.
    ///
    /// [`FirstLines`]: glint_model::lines::FirstLines
    pub(super) fn of(text: &str) -> (String, Self) {
        if !text.contains('\n') {
            return if text.contains('\r') {
                (text.replace('\r', "\n"), Self::All(End::Cr))
            } else {
                (text.to_owned(), Self::All(End::CrLf))
            };
        }
        let mut lines = String::with_capacity(text.len());
        let mut each = Vec::new();
        for piece in text.split_inclusive('\n') {
            let line = piece.strip_suffix("\r\n");
            each.extend(
                piece
                    .ends_with('\n')
                    .then_some(if line.is_some() { End::CrLf } else { End::Lf }),
            );
            lines.push_str(line.unwrap_or(piece));
            lines.extend(line.map(|_| '\n'));
        }
        let first = each.first().copied().unwrap_or(End::Lf);
        if each.iter().all(|end| *end == first) {
            return (lines, Self::All(first));
        }
        let before = lines.clone();
        (lines, Self::Mixed(before, each))
    }

    /// `text`, whose lines end in `\n`, with the ends that they have in the file. What was pasted into it may have others.
    pub(super) fn put_in(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n");
        match self {
            Self::All(End::Lf) => text,
            Self::All(end) => text.replace('\n', end.text()),
            Self::Mixed(before, each) => {
                let ends = ends_now(before, each, &text);
                let mut whole = String::with_capacity(text.len() + ends.len());
                let mut ends = ends.into_iter();
                for piece in text.split_inclusive('\n') {
                    whole.push_str(piece.strip_suffix('\n').unwrap_or(piece));
                    if piece.ends_with('\n') {
                        whole.push_str(ends.next().unwrap_or(End::CrLf).text());
                    }
                }
                whole
            }
        }
    }
}

/// What the lines of `now` end in, `before` being the text whose lines end in `each`. One that is new ends as the line over
/// it does.
fn ends_now(before: &str, each: &[End], now: &str) -> Vec<End> {
    let [old, new] = [before, now].map(|text| text.split_inclusive('\n').collect::<Vec<_>>());
    let mut from = vec![None; new.len()];
    pair(&old, &new, 0, &mut from, 0);
    let mut last = each.first().copied().unwrap_or(End::CrLf);
    let ended = new.iter().zip(from).filter(|(line, _)| line.ends_with('\n'));
    let ends = ended.map(|(_, from)| {
        last = from.and_then(|from| each.get(from)).copied().unwrap_or(last);
        last
    });
    ends.collect()
}

/// Finds which of `old` each of `new` is, and writes that into `from`, which is as long as `new`. The first of `old` is
/// the one at `at` in the whole text. Lines that are the same at the start and at the end are paired, and those between by
/// the lines that each has once. Where there are none, lines were changed, and each is the one that was in its place.
fn pair<T: Copy + Eq + Hash>(old: &[T], new: &[T], at: usize, from: &mut [Option<usize>], depth: usize) {
    let head = old.iter().zip(new).take_while(|(old, new)| old == new).count();
    let rest = (old.iter().skip(head).rev()).zip(new.iter().skip(head).rev());
    let tail = rest.take_while(|(old, new)| old == new).count();
    let (old_end, new_end) = (old.len() - tail, new.len() - tail);
    let both = match (old.get(head..old_end), new.get(head..new_end)) {
        (Some(old), Some(new)) if depth < DEEPEST => in_order(&once_in_both(old, new)),
        _ => Vec::new(),
    };
    let in_place = if both.is_empty() {
        (old_end - head).min(new_end - head)
    } else {
        0
    };
    let same = (0..head + in_place).map(|n| (n, n));
    let same = same.chain((0..tail).map(|n| (old_end + n, new_end + n)));
    for (in_old, in_new) in same.chain(both.iter().map(|(old, new)| (head + old, head + new))) {
        if let Some(from) = from.get_mut(in_new) {
            *from = Some(at + in_old);
        }
    }
    let (mut in_old, mut in_new) = (head, head);
    for (next_old, next_new) in both {
        let (next_old, next_new) = (head + next_old, head + next_new);
        if let (Some(old), Some(new), Some(from)) = (
            old.get(in_old..next_old),
            new.get(in_new..next_new),
            from.get_mut(in_new..next_new),
        ) {
            pair(old, new, at + in_old, from, depth + 1);
        }
        (in_old, in_new) = (next_old + 1, next_new + 1);
    }
    if in_new > head
        && let (Some(old), Some(new), Some(from)) = (
            old.get(in_old..old_end),
            new.get(in_new..new_end),
            from.get_mut(in_new..new_end),
        )
    {
        pair(old, new, at + in_old, from, depth + 1);
    }
}

/// Where the lines are that `old` and `new` each have once, in the order of `new`.
fn once_in_both<T: Copy + Eq + Hash>(old: &[T], new: &[T]) -> Vec<(usize, usize)> {
    let count = |lines: &[T]| {
        let mut places = HashMap::with_capacity(lines.len());
        for (at, line) in lines.iter().enumerate() {
            places
                .entry(*line)
                .and_modify(|place| *place = None)
                .or_insert(Some(at));
        }
        places
    };
    let (in_old, in_new) = (count(old), count(new));
    let mut both: Vec<_> = in_new
        .into_iter()
        .filter_map(|(line, at)| Some((in_old.get(&line).copied()??, at?)))
        .collect();
    both.sort_unstable_by_key(|(_, new)| *new);
    both
}

/// The longest row of `places` that also goes up in the old text: what was moved elsewhere is left out.
fn in_order(places: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // The place that a row of each length ends in, the lowest there is, and the place before each.
    let mut ends: Vec<usize> = Vec::new();
    let mut before = vec![None; places.len()];
    let old = |at: usize| places.get(at).map(|(old, _)| *old);
    for (at, (in_old, _)) in places.iter().enumerate() {
        let length = ends.partition_point(|end| old(*end) < Some(*in_old));
        if let Some(before) = before.get_mut(at) {
            *before = length.checked_sub(1).and_then(|length| ends.get(length)).copied();
        }
        match ends.get_mut(length) {
            Some(end) => *end = at,
            None => ends.push(at),
        }
    }
    let mut next = ends.last().copied();
    let mut row = Vec::with_capacity(ends.len());
    while let Some(at) = next {
        row.extend(places.get(at));
        next = before.get(at).copied().flatten();
    }
    row.reverse();
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// `text` taken apart, changed by `change` and put together again.
    fn changed(text: &str, change: impl FnOnce(String) -> String) -> String {
        let (lines, ends) = Ends::of(text);
        ends.put_in(&change(lines))
    }

    #[test]
    fn a_text_gets_its_line_ends_back() {
        for (text, lines) in [
            ("a\r\nb\r\n", "a\nb\n"),
            ("a\nb", "a\nb"),
            ("a\rb\r", "a\nb\n"),
            ("a\r\nb\nc\r\n", "a\nb\nc\n"),
            ("", ""),
        ] {
            assert_eq!(Ends::of(text).0, lines);
            assert_eq!(changed(text, |lines| lines), text);
        }
        // A new line ends as the others do, and Windows' way where there was none.
        assert_eq!(changed("a\nb", |lines| format!("{lines}\nc")), "a\nb\nc");
        assert_eq!(changed("a", |lines| format!("{lines}\nb")), "a\r\nb");
        // So does one that came from the clipboard.
        assert_eq!(changed("a\nb", |lines| format!("{lines}\r\nc")), "a\nb\nc");
        assert_eq!(changed("a\r\nb", |lines| format!("{lines}\r\nc")), "a\r\nb\r\nc");
    }

    #[test]
    fn mixed_line_ends_stay_where_they_are() {
        let text = "one\r\ntwo\nthree\r\n\r\n\nfour\nfive\r\nsix";
        let after = |change: fn(String) -> String| changed(text, change);
        assert_eq!(
            after(|lines| lines.replace("two", "2").replace("five", "5")),
            text.replace("two", "2").replace("five", "5")
        );
        assert_eq!(
            after(|lines| lines.replace("three\n", "")),
            "one\r\ntwo\n\r\n\nfour\nfive\r\nsix"
        );
        assert_eq!(
            after(|lines| format!("zero\n{lines}\nseven")),
            "zero\r\none\r\ntwo\nthree\r\n\r\n\nfour\nfive\r\nsix\r\nseven"
        );
    }

    proptest! {
        #[test]
        fn what_is_not_changed_is_written_as_it_was(text in "(a|b|c|\r\n|\n|é){0,40}") {
            prop_assert_eq!(changed(&text, |lines| lines), text);
        }

        #[test]
        fn only_line_ends_are_added(text in "(a|b|\r\n|\n){0,40}", now in "(a|b|\n){0,40}") {
            let (_, ends) = Ends::of(&text);
            prop_assert_eq!(ends.put_in(&now).replace("\r\n", "\n"), now);
        }
    }
}
