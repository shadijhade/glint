//! The functions of SQL that give one value for others: `length(name)`, `round(price, 2)`. Each kind has its own file.

use super::aggregates::AGGREGATES;
use super::dates::DATES;
use super::json::{extract_all, length_of_list, type_of_json};
use super::likeness::name_like;
use super::maths::MATHS;
use super::numbers::{Comparing, is_true, text_of};
use super::scalar::{ANY, Scalar, taking};
use super::texts::TEXTS;
use crate::data::bytes::hex_of;
use crate::data::json::is_json;
use crate::data::numbers::digits_of;
use crate::data::table::{Affinity, Collation};
use crate::data::values::{Cell, compare};
use glint_plugin::fault::Done;
use std::cmp::Ordering;

/// The order of two values as the column has it that they come from.
fn order(one: &Cell, other: &Cell, collation: Collation) -> Done<Ordering> {
    let comparing = Comparing {
        affinity: Affinity::None,
        collation,
    };
    Ok(compare(&*comparing.convert(one)?, &*comparing.convert(other)?))
}

fn coalesce(values: &[Cell]) -> Cell {
    values
        .iter()
        .find(|value| !value.is_nothing())
        .cloned()
        .unwrap_or_default()
}

/// The value behind the first condition that holds, or the last one if it stands alone.
fn choose(values: &[Cell]) -> Done<Cell> {
    let (pairs, rest) = values.as_chunks::<2>();
    for [condition, value] in pairs {
        if is_true(condition)? == Some(true) {
            return Ok(value.clone());
        }
    }
    Ok(rest.first().cloned().unwrap_or_default())
}

fn type_of(values: &[Cell]) -> &'static str {
    match values.first() {
        None | Some(Cell::Nothing) => "null",
        Some(Cell::Bool(_) | Cell::Whole(_) | Cell::Long(_)) => "integer",
        Some(Cell::Real(_) | Cell::Decimal(_)) => "real",
        Some(Cell::Text(_) | Cell::Json(_)) => "text",
        Some(Cell::Bytes(_)) => "blob",
    }
}

/// The value as it is written in a question.
fn quote(values: &[Cell]) -> Done<String> {
    let value = values.first().map(Cell::plain).unwrap_or_default();
    Ok(match &value {
        Cell::Nothing => "NULL".into(),
        Cell::Bytes(bytes) => format!("X'{}'", hex_of(bytes)),
        Cell::Text(text) => format!("'{}'", text.replace('\'', "''")),
        // SQL has no word for what is infinite, but every number that is too large becomes that.
        Cell::Real(number) if number.is_infinite() => if *number > 0.0 { "9.0e+999" } else { "-9.0e+999" }.into(),
        Cell::Real(number) => {
            let text = text_of(&value)?;
            // 15 digits don't say of every number which one it is.
            let is_same = text
                .parse::<f64>()
                .is_ok_and(|read| read.partial_cmp(number) == Some(Ordering::Equal));
            if is_same { text.into_owned() } else { digits_of(*number) }
        }
        other => text_of(other)?.into_owned(),
    })
}

/// The least of all values, or the greatest. With one value these two are aggregate functions.
fn outermost(values: &[Cell], collation: Collation, is_next: fn(Ordering) -> bool) -> Done<Cell> {
    let mut found: Option<&Cell> = None;
    for value in values {
        if found.map_or(Ok(true), |found| order(value, found, collation).map(is_next))? {
            found = Some(value);
        }
    }
    Ok(found.cloned().unwrap_or_default())
}

/// A number that nobody knows before.
fn random() -> i64 {
    use std::hash::BuildHasher as _;
    std::collections::hash_map::RandomState::new().hash_one(0).cast_signed()
}

/// Those that are of no other kind.
const GENERAL: &[Scalar] = &[
    taking("coalesce", 2, ANY, |values, _| Ok(coalesce(values))),
    taking("ifnull", 2, 2, |values, _| Ok(coalesce(values))),
    taking("iif", 2, ANY, |values, _| choose(values)),
    taking("if", 2, ANY, |values, _| choose(values)),
    taking("typeof", 1, 1, |values, _| Ok(Cell::text(type_of(values)))),
    taking("quote", 1, 1, |values, _| quote(values).map(Cell::text)),
    taking("nullif", 2, 2, |values, collation| match values {
        [value, other] if order(value, other, collation)?.is_ne() => Ok(value.clone()),
        _ => Ok(Cell::Nothing),
    }),
    taking("min", 2, ANY, |values, collation| {
        outermost(values, collation, Ordering::is_le)
    })
    .of_known(),
    taking("max", 2, ANY, |values, collation| {
        outermost(values, collation, Ordering::is_gt)
    })
    .of_known(),
    taking("random", 0, 0, |_, _| Ok(Cell::Whole(random()))),
    taking("json_extract", 2, ANY, |values, _| extract_all(values)).of_known(),
    taking("json_array_length", 1, 2, |values, _| length_of_list(values)).of_known(),
    taking("json_type", 1, 2, |values, _| type_of_json(values)).of_known(),
    taking("json_valid", 1, 1, |values, _| {
        let text = values.first().map(text_of).transpose()?.unwrap_or_default();
        Ok(Cell::Whole(i64::from(is_json(&text))))
    })
    .of_known(),
];

fn all() -> impl Iterator<Item = &'static Scalar> {
    [GENERAL, TEXTS, MATHS, DATES].into_iter().flatten()
}

/// The function with this name.
#[must_use]
pub fn scalar_by(name: &str) -> Option<&'static Scalar> {
    all().find(|scalar| scalar.name == name)
}

/// The function that somebody meant who wrote another name.
#[must_use]
pub fn function_like(name: &str) -> Option<&'static str> {
    let names: Vec<&'static str> = all()
        .map(|scalar| scalar.name)
        .chain(AGGREGATES.iter().map(|aggregate| aggregate.name))
        .collect();
    name_like(name, &names)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(name: &str, values: &[Cell]) -> Cell {
        scalar_by(name)
            .expect("there is one")
            .run(values, Collation::NoCase)
            .expect("it never fails")
    }

    #[test]
    fn values_are_chosen_and_told() {
        for (name, values, is) in [
            (
                "coalesce",
                vec![Cell::Nothing, Cell::Whole(2), Cell::Whole(3)],
                Cell::Whole(2),
            ),
            (
                "iif",
                vec![Cell::Whole(0), Cell::Whole(1), Cell::Whole(2)],
                Cell::Whole(2),
            ),
            ("iif", vec![Cell::Nothing, Cell::Whole(1)], Cell::Nothing),
            ("nullif", vec![Cell::text("a"), Cell::text("A")], Cell::Nothing),
            ("nullif", vec![Cell::text("a"), Cell::text("b")], Cell::text("a")),
            (
                "min",
                vec![Cell::text("b"), Cell::text("A"), Cell::Whole(5)],
                Cell::Whole(5),
            ),
            ("max", vec![Cell::text("b"), Cell::text("A")], Cell::text("b")),
            ("max", vec![Cell::text("b"), Cell::Nothing], Cell::Nothing),
            ("typeof", vec![Cell::Decimal("1.50".into())], Cell::text("real")),
            ("quote", vec![Cell::text("it's")], Cell::text("'it''s'")),
            ("quote", vec![Cell::Bytes([0, 255].into())], Cell::text("X'00FF'")),
            ("quote", vec![Cell::Real(0.1)], Cell::text("0.1")),
            ("quote", vec![Cell::Real(1.0 / 3.0)], Cell::text("0.3333333333333333")),
            ("quote", vec![Cell::Real(f64::NEG_INFINITY)], Cell::text("-9.0e+999")),
            ("json_valid", vec![Cell::text("[1]")], Cell::Whole(1)),
        ] {
            assert_eq!(of(name, &values), is, "{name} {values:?}");
        }
        assert_ne!(of("random", &[]), of("random", &[]));
    }

    #[test]
    fn a_name_that_is_nearly_right_is_known() {
        assert_eq!(function_like("lenght"), Some("length"));
        assert_eq!(function_like("group_concatt"), Some("group_concat"));
        assert_eq!(function_like("soundex"), None);
    }
}
