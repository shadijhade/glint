//! Reads the expressions of a question. The functions stand in the order in which SQL's operators bind, loosest first.

use super::cursor::{Cursor, MOST_VALUES, check_length};
use super::mistake::{Mistake, Read};
use super::queries::{read_orders, read_query};
use super::syntax::{Call, Expression, Kind, Likeness, Named, Operator, Sign};
use super::tokens::{self, Token};
use crate::data::bytes::bytes_from_hex;
use crate::data::long::whole_from;
use crate::data::table::Collation;
use crate::data::values::{Cell, number_in};
use glint_plugin::say;
use std::rc::Rc;

/// Reads an expression.
pub fn read_expression(cursor: &mut Cursor<'_>) -> Read<Expression> {
    read_chain(cursor, &[("OR", Operator::Or)], read_ands)
}

fn read_ands(cursor: &mut Cursor<'_>) -> Read<Expression> {
    read_chain(cursor, &[("AND", Operator::And)], read_not)
}

fn read_not(cursor: &mut Cursor<'_>) -> Read<Expression> {
    let at = cursor.at();
    if cursor.takes("NOT") {
        not(cursor.deeper(read_not)?, at)
    } else {
        read_tests(cursor)
    }
}

fn read_tests(cursor: &mut Cursor<'_>) -> Read<Expression> {
    let mut left = read_comparisons(cursor)?;
    for length in 1.. {
        let at = cursor.at();
        let index = cursor.peek().clone();
        left = match read_test(cursor, left)? {
            Ok(test) => test,
            Err(left) => {
                debug_assert_eq!(&index, cursor.peek());
                return Ok(left);
            }
        };
        check_length(length, at, MOST_VALUES)?;
    }
    Ok(left)
}

fn read_comparisons(cursor: &mut Cursor<'_>) -> Read<Expression> {
    const OPERATORS: [(&str, Operator); 4] = [
        ("<", Operator::Less),
        ("<=", Operator::LessOrEqual),
        (">", Operator::Greater),
        (">=", Operator::GreaterOrEqual),
    ];
    read_chain(cursor, &OPERATORS, read_bits)
}

fn read_bits(cursor: &mut Cursor<'_>) -> Read<Expression> {
    const OPERATORS: [(&str, Operator); 4] = [
        ("&", Operator::BitAnd),
        ("|", Operator::BitOr),
        ("<<", Operator::ShiftLeft),
        (">>", Operator::ShiftRight),
    ];
    read_chain(cursor, &OPERATORS, read_sums)
}

fn read_sums(cursor: &mut Cursor<'_>) -> Read<Expression> {
    read_chain(cursor, &[("+", Operator::Plus), ("-", Operator::Minus)], read_products)
}

fn read_products(cursor: &mut Cursor<'_>) -> Read<Expression> {
    const OPERATORS: [(&str, Operator); 3] = [
        ("*", Operator::Times),
        ("/", Operator::Divide),
        ("%", Operator::Remainder),
    ];
    read_chain(cursor, &OPERATORS, read_texts)
}

fn read_texts(cursor: &mut Cursor<'_>) -> Read<Expression> {
    const OPERATORS: [(&str, Operator); 3] = [
        ("||", Operator::Join),
        ("->", Operator::Json),
        ("->>", Operator::JsonValue),
    ];
    read_chain(cursor, &OPERATORS, read_collated)
}

/// What stands between operators that bind equally: `a - b + c` is `(a - b) + c`.
fn read_chain(
    cursor: &mut Cursor<'_>,
    operators: &[(&str, Operator)],
    read: fn(&mut Cursor<'_>) -> Read<Expression>,
) -> Read<Expression> {
    let mut left = read(cursor)?;
    for length in 1.. {
        let found = operators.iter().find(|(key, _)| cursor.is(key));
        let Some((_, operator)) = found else { break };
        let at = cursor.at();
        check_length(length, at, MOST_VALUES)?;
        cursor.take();
        left = binary(at, *operator, left, read(cursor)?)?;
    }
    Ok(left)
}

fn binary(at: usize, operator: Operator, left: Expression, right: Expression) -> Read<Expression> {
    Expression::new(at, Kind::Binary(operator, Box::new(left), Box::new(right)))
}

/// What stands behind a value and asks something of it: `= 1`, `IS NULL`, `NOT IN (1, 2)`. Where nothing does, it gives the
/// value back.
fn read_test(cursor: &mut Cursor<'_>, of: Expression) -> Read<Result<Expression, Expression>> {
    let at = cursor.at();
    let test = if cursor.takes("=") || cursor.takes("==") {
        binary(at, Operator::Equal, of, read_comparisons(cursor)?)?
    } else if cursor.takes("<>") || cursor.takes("!=") {
        not(binary(at, Operator::Equal, of, read_comparisons(cursor)?)?, at)?
    } else if cursor.takes("ISNULL") {
        is_nothing(of, at)?
    } else if cursor.takes("NOTNULL") || cursor.takes_all(&["NOT", "NULL"]) {
        not(is_nothing(of, at)?, at)?
    } else if cursor.takes("IS") {
        read_is(cursor, of, at)?
    } else {
        let is_not = cursor.takes("NOT");
        match read_match(cursor, of, at)? {
            Ok(test) if is_not => not(test, at)?,
            Err(_) if is_not => {
                return Err(cursor.missing(
                    || say!("IN, LIKE or BETWEEN is missing at the end"),
                    |found| say!("IN, LIKE or BETWEEN is missing before “{found}”", found = found),
                ));
            }
            other => return Ok(other),
        }
    };
    Ok(Ok(test))
}

fn read_is(cursor: &mut Cursor<'_>, of: Expression, at: usize) -> Read<Expression> {
    let is_not = cursor.takes("NOT");
    let test = if cursor.takes_all(&["DISTINCT", "FROM"]) {
        not(binary(at, Operator::Is, of, read_comparisons(cursor)?)?, at)?
    } else if cursor.takes("TRUE") {
        Expression::new(at, Kind::Truth(Box::new(of), true))?
    } else if cursor.takes("FALSE") {
        Expression::new(at, Kind::Truth(Box::new(of), false))?
    } else {
        binary(at, Operator::Is, of, read_comparisons(cursor)?)?
    };
    if is_not { not(test, at) } else { Ok(test) }
}

fn read_match(cursor: &mut Cursor<'_>, of: Expression, at: usize) -> Read<Result<Expression, Expression>> {
    let kind = if cursor.takes("LIKE") {
        let pattern = read_comparisons(cursor)?;
        let escape = if cursor.takes("ESCAPE") {
            Some(Box::new(read_comparisons(cursor)?))
        } else {
            None
        };
        Kind::Like(Likeness::Like, Box::new([of, pattern]), escape)
    } else if cursor.takes("GLOB") {
        Kind::Like(Likeness::Glob, Box::new([of, read_comparisons(cursor)?]), None)
    } else if cursor.takes("BETWEEN") {
        let from = read_comparisons(cursor)?;
        cursor.expects("AND")?;
        Kind::Between(Box::new([of, from, read_comparisons(cursor)?]))
    } else if cursor.takes("IN") {
        cursor.inside(|cursor| read_among(cursor, of))?
    } else {
        let key = &cursor.peek().key;
        if key == "REGEXP" || key == "MATCH" {
            return Err(Mistake::new(
                cursor.at(),
                say!("{word} isn't there. LIKE and GLOB are", word = key.clone()),
            ));
        }
        return Ok(Err(of));
    };
    Expression::new(at, kind).map(Ok)
}

fn read_among(cursor: &mut Cursor<'_>, of: Expression) -> Read<Kind> {
    let of = Box::new(of);
    if begins_query(cursor) {
        return Ok(Kind::InQuery(of, Rc::new(read_query(cursor)?)));
    }
    let list = if cursor.is(")") {
        Vec::new()
    } else {
        cursor.list(read_expression)?
    };
    // In more brackets than it needs, a query still gives all of its rows.
    if let [
        Expression {
            kind: Kind::Query(query),
            ..
        },
    ] = &list[..]
    {
        return Ok(Kind::InQuery(of, Rc::clone(query)));
    }
    Ok(Kind::In(of, list))
}

fn read_collated(cursor: &mut Cursor<'_>) -> Read<Expression> {
    let of = read_unary(cursor)?;
    let at = cursor.at();
    if !cursor.takes("COLLATE") {
        return Ok(of);
    }
    let named = cursor.at();
    let name = cursor.name()?.to_uppercase();
    let collation = collation_by(&name).ok_or_else(|| {
        Mistake::new(
            named,
            say!(
                "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
                name = name
            ),
        )
    })?;
    Expression::new(at, Kind::Collate(Box::new(of), collation))
}

/// The collation with this name, which is in capitals.
#[must_use]
pub fn collation_by(name: &str) -> Option<Collation> {
    match name {
        "BINARY" => Some(Collation::Binary),
        "NOCASE" => Some(Collation::NoCase),
        "RTRIM" => Some(Collation::RTrim),
        _ => None,
    }
}

/// A value with its sign, and nothing that could stand behind it.
pub fn read_unary(cursor: &mut Cursor<'_>) -> Read<Expression> {
    let at = cursor.at();
    let sign = match &*cursor.peek().key {
        "-" => Sign::Minus,
        "+" => Sign::Plus,
        "~" => Sign::Bits,
        _ => return read_primary(cursor),
    };
    cursor.take();
    // The least whole number has no counterpart above 0, so the sign belongs to the number.
    if sign == Sign::Minus && cursor.kind() == tokens::Kind::Number {
        return Expression::new(at, number_from(&cursor.take().text, true));
    }
    Expression::new(at, Kind::Signed(sign, Box::new(cursor.deeper(read_unary)?)))
}

fn read_primary(cursor: &mut Cursor<'_>) -> Read<Expression> {
    let at = cursor.at();
    match cursor.kind() {
        tokens::Kind::Number => Expression::new(at, number_from(&cursor.take().text, false)),
        tokens::Kind::Text => Ok(Expression::value(at, Cell::text(cursor.take().text))),
        tokens::Kind::Blob => {
            let text = cursor.take().text;
            let digits = text.get(2..text.len().saturating_sub(1)).unwrap_or_default();
            Ok(Expression::value(
                at,
                Cell::Bytes(bytes_from_hex(digits).unwrap_or_default().into()),
            ))
        }
        tokens::Kind::Word => read_word(cursor),
        tokens::Kind::Name => read_column(cursor),
        tokens::Kind::Sign if cursor.is("(") => read_brackets(cursor),
        tokens::Kind::Sign | tokens::Kind::End => Err(missing_value(cursor)),
    }
}

fn read_brackets(cursor: &mut Cursor<'_>) -> Read<Expression> {
    let at = cursor.at();
    cursor.inside(|cursor| {
        if begins_query(cursor) {
            return Expression::new(at, Kind::Query(Rc::new(read_query(cursor)?)));
        }
        let value = read_expression(cursor)?;
        if cursor.is(",") {
            return Err(Mistake::new(
                at,
                say!("Several values in brackets can stand only behind IN"),
            ));
        }
        Ok(value)
    })
}

/// What begins with a word: one that has a meaning of its own, a function, or the name of a column.
fn read_word(cursor: &mut Cursor<'_>) -> Read<Expression> {
    let Token { at, key, .. } = cursor.peek().clone();
    let constant = match &*key {
        "NULL" => Some(Cell::Nothing),
        "TRUE" => Some(Cell::Whole(1)),
        "FALSE" => Some(Cell::Whole(0)),
        _ => None,
    };
    if let Some(value) = constant {
        cursor.take();
        return Ok(Expression::value(at, value));
    }
    // The functions that say what the date and the time are now.
    let now = match &*key {
        "CURRENT_DATE" => Some("date"),
        "CURRENT_TIME" => Some("time"),
        "CURRENT_TIMESTAMP" => Some("datetime"),
        _ => None,
    };
    if let Some(name) = now {
        cursor.take();
        let call = Call {
            text: key,
            name: name.into(),
            values: vec![Expression::value(at, Cell::text("now"))],
            ..Call::default()
        };
        return Expression::new(at, Kind::Call(Box::new(call)));
    }
    if cursor.takes("CASE") {
        return cursor.deeper(|cursor| read_case(cursor, at));
    }
    if cursor.takes("CAST") {
        return read_cast(cursor, at);
    }
    if cursor.takes("EXISTS") {
        return Expression::new(at, Kind::Exists(Rc::new(cursor.inside(read_query)?)));
    }
    if !cursor.is_name() {
        return Err(missing_value(cursor));
    }
    if cursor.is_ahead(1, "(") {
        read_call(cursor)
    } else {
        read_column(cursor)
    }
}

fn read_case(cursor: &mut Cursor<'_>, at: usize) -> Read<Expression> {
    let of = if cursor.is("WHEN") {
        None
    } else {
        Some(Box::new(read_expression(cursor)?))
    };
    let mut cases = Vec::new();
    loop {
        cursor.expects("WHEN")?;
        let when = read_expression(cursor)?;
        cursor.expects("THEN")?;
        cases.push([when, read_expression(cursor)?]);
        if !cursor.is("WHEN") {
            break;
        }
    }
    let otherwise = if cursor.takes("ELSE") {
        Some(Box::new(read_expression(cursor)?))
    } else {
        None
    };
    cursor.expects("END")?;
    Expression::new(at, Kind::Case { of, cases, otherwise })
}

fn read_cast(cursor: &mut Cursor<'_>, at: usize) -> Read<Expression> {
    cursor.inside(|cursor| {
        let of = read_expression(cursor)?;
        cursor.expects("AS")?;
        let mut to = cursor.name()?;
        while cursor.is_name() {
            to.push(' ');
            to.push_str(&cursor.name()?);
        }
        // How long it is, as in VARCHAR(20), changes nothing.
        if cursor.is("(") {
            cursor.inside(|cursor| cursor.list(read_unary))?;
        }
        Expression::new(at, Kind::Cast(Box::new(of), to))
    })
}

fn read_call(cursor: &mut Cursor<'_>) -> Read<Expression> {
    let Token { at, text, .. } = cursor.take();
    let mut call = cursor.inside(|cursor| {
        let mut call = Call::default();
        if cursor.takes("*") {
            call.is_star = true;
        } else if !cursor.is(")") {
            call.is_distinct = cursor.takes("DISTINCT");
            call.values = cursor.list(read_expression)?;
            if cursor.takes_all(&["ORDER", "BY"]) {
                call.order = read_orders(cursor)?;
            }
        }
        Ok(call)
    })?;
    if cursor.takes("FILTER") {
        call.only = Some(cursor.inside(|cursor| {
            cursor.expects("WHERE")?;
            read_expression(cursor)
        })?);
    }
    if cursor.is("OVER") {
        return Err(Mistake::new(
            cursor.at(),
            say!("Functions with OVER aren't there. GROUP BY and queries in FROM are"),
        ));
    }
    call.text = cursor.text_from(at).into();
    call.name = text.to_lowercase();
    Expression::new(at, Kind::Call(Box::new(call)))
}

fn read_column(cursor: &mut Cursor<'_>) -> Read<Expression> {
    let at = cursor.at();
    let is_quoted = cursor.kind() == tokens::Kind::Name;
    let mut name = cursor.name()?;
    let mut table = None;
    // With three, the first one is a file, and the table's name says enough.
    for _ in 0..2 {
        if !cursor.takes(".") {
            break;
        }
        table = Some(std::mem::replace(&mut name, cursor.name()?));
    }
    Expression::new(at, Kind::Column(Named { table, name, is_quoted }))
}

/// Whether a query begins here.
#[must_use]
pub fn begins_query(cursor: &Cursor<'_>) -> bool {
    ["SELECT", "WITH", "VALUES"].iter().any(|key| cursor.is(key))
}

fn missing_value(cursor: &Cursor<'_>) -> Mistake {
    cursor.missing(
        || say!("A value is missing at the end"),
        |found| say!("A value is missing before “{found}”", found = found),
    )
}

fn not(of: Expression, at: usize) -> Read<Expression> {
    Expression::new(at, Kind::Signed(Sign::Not, Box::new(of)))
}

fn is_nothing(of: Expression, at: usize) -> Read<Expression> {
    binary(at, Operator::Is, of, Expression::value(at, Cell::Nothing))
}

/// A number as it is written, with its sign.
fn number_from(written: &str, is_below: bool) -> Kind {
    let digits = written.replace('_', "");
    if let Some(digits) = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
        // Of more than sixteen digits, the last ones are its 64 bits.
        let last = digits.get(digits.len().saturating_sub(16)..).unwrap_or_default();
        let number = u64::from_str_radix(last, 16).unwrap_or_default().cast_signed();
        let value = Cell::Whole(if is_below { number.wrapping_neg() } else { number });
        return Kind::Value { value, long: None };
    }
    let signed = if is_below { format!("-{digits}") } else { digits };
    let is_whole = !signed.contains(['.', 'e', 'E']);
    let whole = is_whole.then(|| whole_from(&signed));
    match whole {
        Some(value @ Cell::Whole(_)) => Kind::Value { value, long: None },
        long => Kind::Value {
            value: Cell::Real(number_in(&signed)),
            long,
        },
    }
}
