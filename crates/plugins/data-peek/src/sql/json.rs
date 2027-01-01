//! What SQL can take out of JSON: `data -> 'name'`, `json_extract(data, '$.list[0]')` and the like.

use super::numbers::{number_of, text_of};
use crate::data::json::{cell_from, is_json, parts_of, text_from, without_spaces};
use crate::data::values::Cell;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::{js, letters, say};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// What is wanted of what stands at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum As {
    /// The JSON itself.
    Json,
    /// The value that it is.
    Value,
}

/// A step into JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// What a name can mean, the likeliest first.
    Named(Vec<String>),
    /// An element's number. One below 0 is from the end.
    At(i64),
}

/// Where there is never an element.
const NOWHERE: i64 = i64::MAX;

/// What was worked out of a text last.
type Last<Found> = RefCell<Option<(Arc<str>, Found)>>;

thread_local! {
    /// The last JSON that was checked, as it was given and without spaces around it. A question often takes several things out
    /// of the same.
    static KNOWN: Last<Arc<str>> = const { RefCell::new(None) };
    /// The last path, and its steps. It is mostly the same for all rows.
    static PATH: Last<Rc<[Step]>> = const { RefCell::new(None) };
}

/// What stands at a path in JSON. It is nothing when nothing is there.
pub fn extract(json: &Cell, path: &Cell, wanted: As) -> Done<Cell> {
    let json = checked(json)?;
    let steps = steps_of(path)?;
    let Some(found) = find(&json, &steps) else {
        return Ok(Cell::Nothing);
    };
    let compact = without_spaces(found);
    Ok(match wanted {
        As::Json => Cell::Json(compact.into()),
        As::Value => cell_from(&compact),
    })
}

/// The values at several paths: one alone, or else all of them as a list.
pub fn extract_all(values: &[Cell]) -> Done<Cell> {
    let Some((json, paths)) = values.split_first() else {
        return Ok(Cell::Nothing);
    };
    if let [path] = paths {
        return extract(json, path, As::Value);
    }
    let json = checked(json)?;
    let mut list = String::from("[");
    for (place, path) in paths.iter().enumerate() {
        list.push_str(if place > 0 { "," } else { "" });
        let steps = steps_of(path)?;
        list.push_str(&find(&json, &steps).map_or_else(|| "null".into(), without_spaces));
    }
    list.push(']');
    Ok(Cell::Json(list.into()))
}

/// What stands at the path in the second value, or all of it if there is none, as `read` sees it.
fn looked<Found>(values: &[Cell], read: impl FnOnce(&str) -> Found) -> Done<Option<Found>> {
    let json = checked(values.first().unwrap_or(&Cell::Nothing))?;
    let steps = values.get(1).map_or_else(|| Ok(Rc::from([])), steps_of)?;
    Ok(find(&json, &steps).map(read))
}

/// How many elements the list has that stands there. Anything else has none.
pub fn length_of_list(values: &[Cell]) -> Done<Cell> {
    let count = looked(values, |found| {
        if found.starts_with('[') {
            parts_of(found).count()
        } else {
            0
        }
    })?;
    Ok(count.map_or(Cell::Nothing, |count| {
        Cell::Whole(i64::try_from(count).unwrap_or(i64::MAX))
    }))
}

/// What kind of JSON stands there.
pub fn type_of_json(values: &[Cell]) -> Done<Cell> {
    let name = looked(values, |found| match cell_from(found) {
        Cell::Nothing => "null",
        Cell::Bool(true) => "true",
        Cell::Bool(false) => "false",
        Cell::Text(_) => "text",
        Cell::Whole(_) | Cell::Long(_) => "integer",
        Cell::Json(json) if json.starts_with('[') => "array",
        Cell::Json(_) => "object",
        _ => "real",
    })?;
    Ok(name.map_or(Cell::Nothing, Cell::text))
}

fn checked(from: &Cell) -> Done<Arc<str>> {
    // What is JSON in a file was checked when that was read.
    if let Cell::Json(json) = from {
        return Ok(Arc::clone(json));
    }
    let given: Arc<str> = if let Cell::Text(text) = from {
        Arc::clone(text)
    } else {
        text_of(from)?.into()
    };
    let known = KNOWN.with_borrow(|known| match known {
        Some((own, json)) if Arc::ptr_eq(own, &given) || *own == given => Some(Arc::clone(json)),
        _ => None,
    });
    if let Some(json) = known {
        return Ok(json);
    }
    let trimmed = letters::trimmed(&given);
    if !is_json(trimmed) {
        return Err(Fault::said(say!("“{text}” is no JSON", text = js::first(trimmed, 40))));
    }
    let json: Arc<str> = if trimmed.len() == given.len() {
        Arc::clone(&given)
    } else {
        trimmed.into()
    };
    KNOWN.set(Some((given, Arc::clone(&json))));
    Ok(json)
}

fn find<'j>(json: &'j str, steps: &[Step]) -> Option<&'j str> {
    let mut found = json;
    for next in steps {
        let mut parts = parts_of(found);
        found = match next {
            Step::At(at) if found.starts_with('[') => {
                if let Ok(at) = usize::try_from(*at) {
                    parts.nth(at)?.json
                } else {
                    let all: Vec<&str> = parts.map(|part| part.json).collect();
                    let from_end = usize::try_from(at.unsigned_abs()).ok()?;
                    *all.get(all.len().checked_sub(from_end)?)?
                }
            }
            Step::Named(names) if found.starts_with('{') => {
                let parts: Vec<_> = parts.collect();
                names
                    .iter()
                    .find_map(|name| parts.iter().find(|part| part.name == **name))?
                    .json
            }
            _ => return None,
        };
    }
    Some(found)
}

/// The steps of a path such as `$.orders[0].total`. After `->` it can also be only a name, a number or `[0]`.
fn steps_of(path: &Cell) -> Done<Rc<[Step]>> {
    let Cell::Text(path) = path else {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "where a number is too large, there is no element in any case"
        )]
        let at = number_of(path)?.real() as i64;
        return Ok(Rc::from([Step::At(at)]));
    };
    let known = PATH.with_borrow(|known| match known {
        Some((own, steps)) if Arc::ptr_eq(own, path) || own == path => Some(Rc::clone(steps)),
        _ => None,
    });
    if let Some(steps) = known {
        return Ok(steps);
    }
    let steps: Rc<[Step]> = read_path(path)?.into();
    PATH.set(Some((Arc::clone(path), Rc::clone(&steps))));
    Ok(steps)
}

fn read_path(path: &str) -> Done<Vec<Step>> {
    let is_list = path.starts_with('[') && path.ends_with(']');
    let Some(mut rest) = (if is_list { Some(path) } else { path.strip_prefix('$') }) else {
        return Ok(vec![Step::Named(vec![path.to_owned()])]);
    };
    let mut steps = Vec::new();
    while !rest.is_empty() {
        let (step, behind) = read_step(rest).ok_or_else(|| {
            Fault::said(say!(
                "“{path}” is no path in JSON. One looks like {example}",
                path = if is_list { format!("${path}") } else { path.to_owned() },
                example = "$.orders[0].total"
            ))
        })?;
        steps.push(step);
        rest = behind;
    }
    Ok(steps)
}

fn read_step(text: &str) -> Option<(Step, &str)> {
    if let Some(inside) = text.strip_prefix('[') {
        let (written, rest) = inside.split_once(']')?;
        let is_number = |digits: &str| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
        let at = if let Some(from_end) = written.strip_prefix('#') {
            // #-1 is the last element, and # the place behind it, where there is none.
            match from_end.strip_prefix('-') {
                Some(digits) if is_number(digits) => {
                    digits.parse().ok().filter(|at| *at != 0).map_or(NOWHERE, |at: i64| -at)
                }
                None if from_end.is_empty() => NOWHERE,
                _ => return None,
            }
        } else if is_number(written) {
            written.parse().unwrap_or(NOWHERE)
        } else {
            return None;
        };
        return Some((Step::At(at), rest));
    }
    let named = text.strip_prefix('.')?;
    if let Some(inside) = named.strip_prefix('"') {
        let bytes = inside.as_bytes();
        let mut end = 0;
        while *bytes.get(end)? != b'"' {
            end += if bytes.get(end) == Some(&b'\\') { 2 } else { 1 };
        }
        return Some((Step::Named(names_in(inside.get(..end)?)), inside.get(end + 1..)?));
    }
    let end = named.find(['.', '[', '"']).unwrap_or(named.len());
    let (name, rest) = named.split_at(end);
    (!name.is_empty()).then(|| (Step::Named(vec![name.to_owned()]), rest))
}

/// What a name between quotes can be. It is written as in JSON, but somebody can mean a \ that stands there alone.
fn names_in(quoted: &str) -> Vec<String> {
    let json = format!("\"{quoted}\"");
    let plain = quoted.to_owned();
    if is_json(&json) {
        vec![text_from(&json).into_owned(), plain]
    } else {
        vec![plain]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: &str =
        r#" {"name": "Ada", "list": [1, 2.50, {"x": null}], "a b": {"c\\d": true}, "big": 12345678901234567890} "#;

    fn value(path: &str) -> Cell {
        extract(&Cell::text(DATA), &Cell::text(path), As::Value).unwrap_or_else(|fault| panic!("{path}: {fault}"))
    }

    #[test]
    fn a_path_leads_into_json() {
        for (path, is) in [
            ("$.name", Cell::text("Ada")),
            ("name", Cell::text("Ada")),
            ("$.list[1]", Cell::Decimal("2.50".into())),
            ("$.list[#-1].x", Cell::Nothing),
            ("$.list[#-3]", Cell::Whole(1)),
            ("$.list[#]", Cell::Nothing),
            ("$.list[9]", Cell::Nothing),
            ("$.list", Cell::Json(r#"[1,2.50,{"x":null}]"#.into())),
            (r#"$."a b"."c\\d""#, Cell::Bool(true)),
            (r#"$."a b"."c\d""#, Cell::Bool(true)),
            ("$.big", Cell::Long("12345678901234567890".into())),
            ("$.none.more", Cell::Nothing),
            ("$.name[0]", Cell::Nothing),
        ] {
            assert_eq!(value(path), is, "{path}");
        }
        let list = Cell::text("[10, 20, 30]");
        assert_eq!(extract(&list, &Cell::Whole(1), As::Json), Ok(Cell::Json("20".into())));
        assert_eq!(extract(&list, &Cell::Whole(-1), As::Value), Ok(Cell::Whole(30)));
        assert_eq!(extract(&list, &Cell::text("[2]"), As::Value), Ok(Cell::Whole(30)));
        let all = [Cell::text(DATA), Cell::text("$.name"), Cell::text("$.none")];
        assert_eq!(extract_all(&all), Ok(Cell::Json(r#"["Ada",null]"#.into())));
    }

    #[test]
    fn lists_have_a_length_and_everything_has_a_type() {
        let of = |path: &str| [Cell::text(DATA), Cell::text(path)];
        assert_eq!(length_of_list(&of("$.list")), Ok(Cell::Whole(3)));
        assert_eq!(length_of_list(&of("$.name")), Ok(Cell::Whole(0)));
        assert_eq!(length_of_list(&of("$.none")), Ok(Cell::Nothing));
        for (path, name) in [
            ("$", "object"),
            ("$.list", "array"),
            ("$.list[1]", "real"),
            ("$.big", "integer"),
            ("$.list[2].x", "null"),
        ] {
            assert_eq!(type_of_json(&of(path)), Ok(Cell::text(name)), "{path}");
        }
    }

    #[test]
    fn what_makes_no_sense_is_told() {
        let wrong = |json: &str, path: &str| {
            extract(&Cell::text(json), &Cell::text(path), As::Value)
                .err()
                .map(|fault| fault.to_string())
        };
        assert_eq!(wrong("{oops", "$.a").as_deref(), Some("“{oops” is no JSON"));
        for path in ["$x", "$.", "$[a]", "$.a[", "$[#1]", "$.\"a"] {
            let words = wrong("{}", path).unwrap_or_default();
            assert!(words.contains("is no path in JSON"), "{path}: {words}");
        }
    }
}
