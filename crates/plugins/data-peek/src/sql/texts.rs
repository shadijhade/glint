//! SQL's functions of texts. They count whole characters.

use super::numbers::{as_text, integer_of, text_of};
use super::operators::LONGEST;
use super::patterns::Pattern;
use super::printf::written;
use super::scalar::{ANY, Scalar, taking};
use crate::data::bytes::{bytes_from_hex, hex_of};
use crate::data::memory::shortage;
use crate::data::values::Cell;
use glint_plugin::fault::Done;
use std::borrow::Cow;

fn whole(number: usize) -> Cell {
    Cell::Whole(i64::try_from(number).unwrap_or(i64::MAX))
}

/// How long a text is, or how many bytes there are.
fn size(values: &[Cell]) -> Done<Cell> {
    Ok(match values {
        [Cell::Bytes(bytes)] => whole(bytes.len()),
        [value] => whole(text_of(value)?.chars().count()),
        _ => Cell::Nothing,
    })
}

/// A part of a text or of bytes. The first place is 1, and -1 is the last one.
fn substring(values: &[Cell]) -> Done<Cell> {
    let [value, start, rest @ ..] = values else {
        return Ok(Cell::Nothing);
    };
    let text = if let Cell::Bytes(_) = value {
        Cow::Borrowed("")
    } else {
        text_of(value)?
    };
    let size = if let Cell::Bytes(bytes) = value {
        bytes.len()
    } else {
        text.chars().count()
    };
    let from = integer_of(start)?;
    let wide = i128::try_from(size).unwrap_or(0);
    let first = if from < 0 {
        wide.saturating_add(from).saturating_add(1)
    } else {
        from
    };
    // What is less than nothing goes to the left from there.
    let (left, right) = match rest.first() {
        None => (first, i128::MAX),
        Some(length) => match integer_of(length)? {
            count if count < 0 => (first.saturating_add(count), first),
            count => (first, first.saturating_add(count)),
        },
    };
    let place = |at: i128| usize::try_from((at - 1).min(wide)).unwrap_or(0);
    let (begin, end) = (place(left.max(1)), place(right.max(1)).max(place(left.max(1))));
    if let Cell::Bytes(bytes) = value {
        return Ok(Cell::Bytes(bytes.get(begin..end).unwrap_or_default().into()));
    }
    let byte_of = |place: usize| {
        if size == text.len() {
            place
        } else {
            text.char_indices().nth(place).map_or(text.len(), |(at, _)| at)
        }
    };
    Ok(Cell::text(text.get(byte_of(begin)..byte_of(end)).unwrap_or_default()))
}

/// Where something begins in a text or in bytes. It is 0 when it isn't there.
fn place_of(values: &[Cell]) -> Done<Cell> {
    Ok(match values {
        [Cell::Bytes(bytes), Cell::Bytes(what)] => {
            let found = if what.is_empty() {
                Some(0)
            } else {
                bytes.windows(what.len()).position(|part| *part == **what)
            };
            whole(found.map_or(0, |at| at + 1))
        }
        [value, what] => {
            let text = text_of(value)?;
            let before = text.find(&*text_of(what)?).and_then(|at| text.get(..at));
            whole(before.map_or(0, |before| before.chars().count() + 1))
        }
        _ => Cell::Nothing,
    })
}

/// Takes characters away from the ends of a text: spaces, unless others are given.
fn trimmed(values: &[Cell], at_start: bool, at_end: bool) -> Done<Cell> {
    let [value, rest @ ..] = values else {
        return Ok(Cell::Nothing);
    };
    let text = text_of(value)?;
    let given = rest.first().map_or(Ok(Cow::Borrowed(" ")), text_of)?;
    let is_unwanted = |letter: char| given.contains(letter);
    let text = if at_start {
        text.trim_start_matches(is_unwanted)
    } else {
        &*text
    };
    Ok(Cell::text(if at_end {
        text.trim_end_matches(is_unwanted)
    } else {
        text
    }))
}

fn replace(values: &[Cell]) -> Done<Cell> {
    let [value, from, to] = values else {
        return Ok(Cell::Nothing);
    };
    let (text, old, new) = (text_of(value)?, text_of(from)?, text_of(to)?);
    if old.is_empty() || !text.contains(&*old) {
        return as_text(value);
    }
    if new.len() > old.len() && text.matches(&*old).count().saturating_mul(new.len()) + text.len() > LONGEST {
        return Err(shortage());
    }
    Ok(Cell::text(text.replace(&*old, &new)))
}

/// Puts the values that are there behind one another.
fn join(separator: &str, values: &[Cell]) -> Done<Cell> {
    let mut all = String::new();
    for (place, value) in values.iter().filter(|value| !value.is_nothing()).enumerate() {
        let text = text_of(value)?;
        if all.len() + separator.len() + text.len() > LONGEST {
            return Err(shortage());
        }
        all.push_str(if place > 0 { separator } else { "" });
        all.push_str(&text);
    }
    Ok(Cell::text(all))
}

fn characters_of(values: &[Cell]) -> Done<Cell> {
    let character = |value: &Cell| {
        let code = u32::try_from(integer_of(value)?).ok().and_then(char::from_u32);
        Ok(code.unwrap_or(char::REPLACEMENT_CHARACTER))
    };
    values.iter().map(character).collect::<Done<String>>().map(Cell::text)
}

/// The bytes of a value, which are those of its text if it has none.
fn bytes_of(value: &Cell) -> Done<Cow<'_, [u8]>> {
    Ok(match value {
        Cell::Bytes(bytes) => Cow::Borrowed(&**bytes),
        other => match text_of(other)? {
            Cow::Borrowed(text) => Cow::Borrowed(text.as_bytes()),
            Cow::Owned(text) => Cow::Owned(text.into_bytes()),
        },
    })
}

fn is_like(values: &[Cell]) -> Done<Cell> {
    let [pattern, text, rest @ ..] = values else {
        return Ok(Cell::Nothing);
    };
    let escape = rest.first().map(text_of).transpose()?;
    let pattern = Pattern::like(&text_of(pattern)?, escape.as_deref())?;
    Ok(Cell::Whole(i64::from(pattern.fits(&text_of(text)?))))
}

/// What a function makes of the only value.
fn one(values: &[Cell], make: impl FnOnce(&Cell) -> Done<Cell>) -> Done<Cell> {
    values.first().map_or(Ok(Cell::Nothing), make)
}

/// All of them.
pub const TEXTS: &[Scalar] = &[
    taking("length", 1, 1, |values, _| size(values)).of_known(),
    taking("octet_length", 1, 1, |values, _| {
        one(values, |value| Ok(whole(bytes_of(value)?.len())))
    })
    .of_known(),
    // SQLite itself changes only the letters from A to Z. That would leave the names of people and places half done.
    taking("lower", 1, 1, |values, _| {
        one(values, |value| Ok(Cell::text(text_of(value)?.to_lowercase())))
    })
    .of_known(),
    taking("upper", 1, 1, |values, _| {
        one(values, |value| Ok(Cell::text(text_of(value)?.to_uppercase())))
    })
    .of_known(),
    taking("trim", 1, 2, |values, _| trimmed(values, true, true)).of_known(),
    taking("ltrim", 1, 2, |values, _| trimmed(values, true, false)).of_known(),
    taking("rtrim", 1, 2, |values, _| trimmed(values, false, true)).of_known(),
    taking("substr", 2, 3, |values, _| substring(values)).of_known(),
    taking("substring", 2, 3, |values, _| substring(values)).of_known(),
    taking("instr", 2, 2, |values, _| place_of(values)).of_known(),
    taking("replace", 3, 3, |values, _| replace(values)).of_known(),
    taking("concat", 1, ANY, |values, _| join("", values)),
    taking("concat_ws", 2, ANY, |values, _| match values {
        [separator, rest @ ..] if !separator.is_nothing() => join(&text_of(separator)?, rest),
        _ => Ok(Cell::Nothing),
    }),
    taking("char", 0, ANY, |values, _| characters_of(values)),
    taking("unicode", 1, 1, |values, _| {
        one(values, |value| {
            let first = text_of(value)?.chars().next().filter(|first| *first != '\0');
            Ok(first.map_or(Cell::Nothing, |first| Cell::Whole(i64::from(u32::from(first)))))
        })
    })
    .of_known(),
    taking("hex", 1, 1, |values, _| {
        one(values, |value| Ok(Cell::text(hex_of(&bytes_of(value)?))))
    }),
    taking("unhex", 1, 1, |values, _| {
        one(values, |value| {
            Ok(bytes_from_hex(&text_of(value)?).map_or(Cell::Nothing, |bytes| Cell::Bytes(bytes.into())))
        })
    })
    .of_known(),
    taking("like", 2, 3, |values, _| is_like(values)).of_known(),
    taking("glob", 2, 2, |values, _| match values {
        [pattern, text] => Ok(Cell::Whole(i64::from(
            Pattern::glob(&text_of(pattern)?).fits(&text_of(text)?),
        ))),
        _ => Ok(Cell::Nothing),
    })
    .of_known(),
    taking("printf", 1, ANY, |values, _| written(values)),
    taking("format", 1, ANY, |values, _| written(values)),
];

#[cfg(test)]
mod tests {
    use super::super::functions::scalar_by;
    use super::*;
    use crate::data::table::Collation;

    fn of(name: &str, values: &[Cell]) -> Cell {
        scalar_by(name)
            .expect("there is one")
            .run(values, Collation::Binary)
            .expect("it never fails")
    }

    #[test]
    fn a_part_begins_at_1_or_from_the_end() {
        let text = |text: &str| Cell::text(text);
        for (start, length, is) in [
            (1, Some(2), "a😀"),
            (0, Some(2), "a"),
            (-2, None, "cd"),
            (-9, None, "a😀cd"),
            (-9, Some(5), ""),
            (-9, Some(6), "a"),
            (-9, Some(7), "a😀"),
            (3, Some(-2), "a😀"),
            (2, None, "😀cd"),
            (9, None, ""),
            (2, Some(0), ""),
        ] {
            let mut values = vec![text("a😀cd"), Cell::Whole(start)];
            values.extend(length.map(Cell::Whole));
            assert_eq!(of("substr", &values), text(is), "{start}, {length:?}");
        }
        assert_eq!(
            of("substr", &[Cell::Bytes([1, 2, 3].into()), Cell::Whole(2)]),
            Cell::Bytes([2, 3].into())
        );
    }

    #[test]
    fn texts_are_searched_changed_and_taken_apart() {
        for (name, values, is) in [
            ("length", vec![Cell::text("😀é")], Cell::Whole(2)),
            ("length", vec![Cell::Bytes([1, 2, 3].into())], Cell::Whole(3)),
            ("octet_length", vec![Cell::text("é")], Cell::Whole(2)),
            ("upper", vec![Cell::text("straße")], Cell::text("STRASSE")),
            ("trim", vec![Cell::text("  a ")], Cell::text("a")),
            ("ltrim", vec![Cell::text("xyxa"), Cell::text("yx")], Cell::text("a")),
            ("instr", vec![Cell::text("a😀b"), Cell::text("b")], Cell::Whole(3)),
            ("instr", vec![Cell::text("abc"), Cell::text("x")], Cell::Whole(0)),
            (
                "instr",
                vec![Cell::Bytes([1, 2, 3].into()), Cell::Bytes([2, 3].into())],
                Cell::Whole(2),
            ),
            (
                "replace",
                vec![Cell::text("aXbX"), Cell::text("X"), Cell::text("--")],
                Cell::text("a--b--"),
            ),
            (
                "replace",
                vec![Cell::Whole(12), Cell::text(""), Cell::text("x")],
                Cell::text("12"),
            ),
            (
                "concat",
                vec![Cell::text("a"), Cell::Nothing, Cell::Whole(1)],
                Cell::text("a1"),
            ),
            (
                "concat_ws",
                vec![Cell::text(", "), Cell::text("a"), Cell::Nothing, Cell::text("b")],
                Cell::text("a, b"),
            ),
            (
                "char",
                vec![Cell::Whole(65), Cell::Whole(0x1f600), Cell::Whole(0xd800)],
                Cell::text("A😀\u{fffd}"),
            ),
            ("unicode", vec![Cell::text("é")], Cell::Whole(233)),
            ("unicode", vec![Cell::text("")], Cell::Nothing),
            ("hex", vec![Cell::text("a\n")], Cell::text("610A")),
            ("hex", vec![Cell::Nothing], Cell::text("")),
            ("unhex", vec![Cell::text("610a")], Cell::Bytes(b"a\n"[..].into())),
            ("unhex", vec![Cell::text("6")], Cell::Nothing),
            ("like", vec![Cell::text("A%"), Cell::text("abc")], Cell::Whole(1)),
            ("glob", vec![Cell::text("A*"), Cell::text("abc")], Cell::Whole(0)),
        ] {
            assert_eq!(of(name, &values), is, "{name} {values:?}");
        }
    }
}
