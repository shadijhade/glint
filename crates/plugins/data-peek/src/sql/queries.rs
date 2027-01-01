//! Reads the queries of a question: SELECT with all its parts, WITH, and what UNION and the like put together.

use super::cursor::{Cursor, MOST_QUERIES, MOST_VALUES, check_length};
use super::expressions::{begins_query, read_expression};
use super::mistake::{Mistake, Read};
use super::syntax::{Given, Join, Joins, Limit, Order, Origin, Query, Reads, Result, Select, Union, With};
use super::tokens::Kind;
use glint_plugin::say;
use std::rc::Rc;

/// What would change a file.
const CHANGES: [&str; 9] = [
    "INSERT", "UPDATE", "DELETE", "REPLACE", "CREATE", "DROP", "ALTER", "TRUNCATE", "MERGE",
];

/// The parts of a SELECT, in the order that SQL wants.
const PARTS: [&str; 6] = ["FROM", "WHERE", "GROUP", "HAVING", "ORDER", "LIMIT"];

/// Words behind the name of a table that begin a join, and are no other name for it.
const JOINS: [&str; 7] = ["NATURAL", "LEFT", "RIGHT", "FULL", "INNER", "CROSS", "OUTER"];

/// Reads a whole question.
pub fn read_question(question: &str) -> Read<Query> {
    let mut cursor = Cursor::over(question)?;
    let first = cursor.peek();
    if CHANGES.contains(&&*first.key) {
        return Err(Mistake::new(
            first.at,
            say!(
                "{word} would change the file, and files are only read here",
                word = first.key.clone()
            ),
        ));
    }
    if !begins_query(&cursor) {
        return Err(Mistake::new(
            first.at,
            say!("A question begins with SELECT, as in SELECT * FROM orders"),
        ));
    }
    let query = read_query(&mut cursor)?;
    if cursor.takes(";") && cursor.kind() != Kind::End {
        return Err(Mistake::new(
            cursor.at(),
            say!("One question at a time: another one begins here"),
        ));
    }
    let rest = cursor.peek();
    if rest.kind == Kind::End {
        return Ok(query);
    }
    let words = if PARTS.contains(&&*rest.key) {
        say!("The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT")
    } else {
        let found = question.get(rest.at..rest.end).unwrap_or_default();
        say!("“{found}” can't stand here", found = found)
    };
    Err(Mistake::new(rest.at, words))
}

/// Reads a query with all that can stand around its SELECTs.
pub fn read_query(cursor: &mut Cursor<'_>) -> Read<Query> {
    let at = cursor.at();
    let with = if cursor.takes("WITH") {
        read_with(cursor)?
    } else {
        Vec::new()
    };
    check_length(with.len(), at, MOST_QUERIES)?;
    let first = Rc::new(read_select(cursor)?);
    let mut more = Vec::new();
    while let Some(how) = read_union(cursor) {
        check_length(more.len() + 1, cursor.at(), MOST_QUERIES)?;
        more.push((how, Rc::new(read_select(cursor)?)));
    }
    let order = if takes_with_by(cursor, "ORDER")? {
        read_orders(cursor)?
    } else {
        Vec::new()
    };
    Ok(Query {
        at,
        with,
        first,
        more,
        order: order.into(),
        limit: read_limit(cursor)?,
    })
}

fn read_with(cursor: &mut Cursor<'_>) -> Read<Vec<Rc<With>>> {
    // SQLite wants the word only out of courtesy to other databases.
    cursor.takes("RECURSIVE");
    cursor.list(|cursor| {
        let at = cursor.at();
        let name = cursor.name()?;
        let columns = if cursor.is("(") {
            Some(cursor.inside(|cursor| cursor.list(Cursor::name))?)
        } else {
            None
        };
        cursor.expects("AS")?;
        // How it is worked out makes no difference to the answer.
        if !cursor.takes_all(&["NOT", "MATERIALIZED"]) {
            cursor.takes("MATERIALIZED");
        }
        let query = cursor.inside(read_query)?;
        Ok(Rc::new(With {
            at,
            name,
            columns,
            query,
        }))
    })
}

fn read_union(cursor: &mut Cursor<'_>) -> Option<Union> {
    if cursor.takes_all(&["UNION", "ALL"]) {
        Some(Union::All)
    } else if cursor.takes("UNION") {
        Some(Union::Once)
    } else if cursor.takes("INTERSECT") {
        Some(Union::Both)
    } else {
        cursor.takes("EXCEPT").then_some(Union::Without)
    }
}

/// The rows of VALUES, as `SELECT * FROM` them.
fn read_values(cursor: &mut Cursor<'_>) -> Read<Select> {
    let at = cursor.take().at;
    let rows = cursor.list(|cursor| {
        let at = cursor.at();
        let values = cursor.inside(|cursor| cursor.list(read_expression))?;
        Ok(Given { at, values })
    })?;
    Ok(Select {
        at,
        is_distinct: false,
        results: vec![Result::All { at, table: None }],
        from: Some(Origin::new(at, Reads::Values(rows))?),
        only: None,
        group: Vec::new(),
        having: None,
    })
}

fn read_select(cursor: &mut Cursor<'_>) -> Read<Select> {
    let at = cursor.at();
    if cursor.is("VALUES") {
        return read_values(cursor);
    }
    cursor.expects("SELECT")?;
    let is_distinct = cursor.takes("DISTINCT");
    if !is_distinct {
        cursor.takes("ALL");
    }
    let results = cursor.list(read_result)?;
    let behind = cursor.peek();
    if cursor.is_name() || behind.kind == Kind::Text {
        return Err(Mistake::new(
            behind.at,
            say!(
                "A comma or FROM is missing before “{found}”",
                found = behind.text.clone()
            ),
        ));
    }
    let from = if cursor.takes("FROM") {
        Some(read_from(cursor)?)
    } else {
        None
    };
    let only = if cursor.takes("WHERE") {
        Some(read_expression(cursor)?)
    } else {
        None
    };
    let group = if takes_with_by(cursor, "GROUP")? {
        cursor.list(read_expression)?
    } else {
        Vec::new()
    };
    let having = if cursor.takes("HAVING") {
        Some(read_expression(cursor)?)
    } else {
        None
    };
    Ok(Select {
        at,
        is_distinct,
        results,
        from,
        only,
        group,
        having,
    })
}

/// Goes on if GROUP BY or ORDER BY stands here. The second word is easily forgotten.
fn takes_with_by(cursor: &mut Cursor<'_>, word: &str) -> Read<bool> {
    let is_there = cursor.takes(word);
    if is_there {
        cursor.expects("BY")?;
    }
    Ok(is_there)
}

fn read_result(cursor: &mut Cursor<'_>) -> Read<Result> {
    let at = cursor.at();
    if cursor.takes("*") {
        return Ok(Result::All { at, table: None });
    }
    if cursor.is_name() && cursor.is_ahead(1, ".") && cursor.is_ahead(2, "*") {
        let table = Some(cursor.name()?);
        cursor.takes_all(&[".", "*"]);
        return Ok(Result::All { at, table });
    }
    let value = Rc::new(read_expression(cursor)?);
    let written = cursor.text_from(at);
    let alias = read_alias(cursor)?;
    Ok(Result::One {
        value,
        is_named: alias.is_some(),
        name: alias.unwrap_or_else(|| written.to_owned()),
    })
}

/// Another name for a column or a table: with AS, or only behind it.
fn read_alias(cursor: &mut Cursor<'_>) -> Read<Option<String>> {
    if cursor.takes("AS") {
        return Ok(Some(if cursor.kind() == Kind::Text {
            cursor.take().text
        } else {
            cursor.name()?
        }));
    }
    let is_other_name = cursor.is_name() && !JOINS.iter().any(|key| cursor.is(key));
    if is_other_name {
        cursor.name().map(Some)
    } else {
        Ok(None)
    }
}

fn read_from(cursor: &mut Cursor<'_>) -> Read<Origin> {
    let mut left = read_table(cursor)?;
    for length in 1.. {
        let at = cursor.at();
        let Some((how, is_natural)) = read_join(cursor)? else {
            break;
        };
        check_length(length, at, MOST_VALUES)?;
        let right = read_table(cursor)?;
        let on = if cursor.takes("ON") {
            Some(read_expression(cursor)?)
        } else {
            None
        };
        let has_using = on.is_none() && cursor.takes("USING");
        let using = if has_using {
            cursor.inside(|cursor| cursor.list(Cursor::name))?
        } else {
            Vec::new()
        };
        let join = Join {
            how,
            left,
            right,
            on,
            using,
            is_natural,
        };
        left = Origin::new(at, Reads::Join(Box::new(join)))?;
    }
    Ok(left)
}

fn read_join(cursor: &mut Cursor<'_>) -> Read<Option<(Joins, bool)>> {
    if cursor.takes(",") || cursor.takes("JOIN") {
        return Ok(Some((Joins::Inner, false)));
    }
    if !JOINS.iter().any(|key| cursor.is(key)) {
        return Ok(None);
    }
    let is_natural = cursor.takes("NATURAL");
    let outer = [("LEFT", Joins::Left), ("RIGHT", Joins::Right), ("FULL", Joins::Full)];
    let how = outer
        .into_iter()
        .find(|(word, _)| cursor.takes(word))
        .map_or(Joins::Inner, |(_, how)| how);
    if how != Joins::Inner {
        cursor.takes("OUTER");
    } else if !cursor.takes("INNER") {
        cursor.takes("CROSS");
    }
    cursor.expects("JOIN")?;
    Ok(Some((how, is_natural)))
}

fn read_table(cursor: &mut Cursor<'_>) -> Read<Origin> {
    let at = cursor.at();
    if cursor.is("(") {
        let mut inner = cursor.inside(|cursor| {
            if begins_query(cursor) {
                Origin::new(at, Reads::Query(Box::new(read_query(cursor)?), None))
            } else {
                read_from(cursor)
            }
        })?;
        if let Reads::Query(_, alias) = &mut inner.kind
            && let Some(name) = read_alias(cursor)?
        {
            *alias = Some(name);
        }
        return Ok(inner);
    }
    if !cursor.is_name() {
        return Err(cursor.missing(
            || say!("The name of a table is missing at the end"),
            |found| say!("The name of a table is missing before “{found}”", found = found),
        ));
    }
    let mut name = cursor.name()?;
    let file = if cursor.takes(".") {
        Some(std::mem::replace(&mut name, cursor.name()?))
    } else {
        None
    };
    let alias = read_alias(cursor)?;
    Origin::new(at, Reads::Table { file, name, alias })
}

/// Reads what stands behind ORDER BY.
pub fn read_orders(cursor: &mut Cursor<'_>) -> Read<Vec<Order>> {
    cursor.list(|cursor| {
        let value = read_expression(cursor)?;
        let is_descending = cursor.takes("DESC");
        if !is_descending {
            cursor.takes("ASC");
        }
        let nothing_first = if cursor.takes("NULLS") {
            let is_first = cursor.takes("FIRST");
            if !is_first {
                cursor.expects("LAST")?;
            }
            Some(is_first)
        } else {
            None
        };
        Ok(Order {
            value,
            is_descending,
            nothing_first,
        })
    })
}

fn read_limit(cursor: &mut Cursor<'_>) -> Read<Limit> {
    if !cursor.takes("LIMIT") {
        return Ok(Limit::default());
    }
    let first = Some(read_expression(cursor)?);
    if cursor.takes("OFFSET") {
        return Ok(Limit {
            most: first,
            before: Some(read_expression(cursor)?),
        });
    }
    // The other way round: LIMIT 20, 10 leaves out 20 rows and gives 10.
    Ok(if cursor.takes(",") {
        Limit {
            most: Some(read_expression(cursor)?),
            before: first,
        }
    } else {
        Limit {
            most: first,
            before: None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::syntax::{self, Expression, Operator, Sign};
    use super::*;
    use crate::data::values::Cell;

    /// The expression behind SELECT, with brackets around all of its parts.
    fn shown(expression: &Expression) -> String {
        match &expression.kind {
            syntax::Kind::Value { value, .. } => match value {
                Cell::Text(text) => format!("'{text}'"),
                Cell::Whole(number) => number.to_string(),
                Cell::Nothing => "NULL".into(),
                other => format!("{other:?}"),
            },
            syntax::Kind::Column(column) => match &column.table {
                Some(table) => format!("{table}.{}", column.name),
                None => column.name.clone(),
            },
            syntax::Kind::Signed(sign, of) => {
                let sign = match sign {
                    Sign::Not => "NOT ",
                    Sign::Minus => "-",
                    Sign::Plus => "+",
                    Sign::Bits => "~",
                };
                format!("({sign}{})", shown(of))
            }
            syntax::Kind::Binary(operator, left, right) => {
                let sign = match operator {
                    Operator::Or => "OR",
                    Operator::And => "AND",
                    Operator::Equal => "=",
                    Operator::Is => "IS",
                    Operator::Less => "<",
                    Operator::Plus => "+",
                    Operator::Minus => "-",
                    Operator::Times => "*",
                    Operator::Join => "||",
                    other => return format!("{other:?}"),
                };
                format!("({} {sign} {})", shown(left), shown(right))
            }
            syntax::Kind::Between(parts) => format!(
                "({} BETWEEN {} AND {})",
                shown(&parts[0]),
                shown(&parts[1]),
                shown(&parts[2])
            ),
            syntax::Kind::In(of, list) => format!(
                "({} IN {})",
                shown(of),
                list.iter().map(shown).collect::<Vec<_>>().join(", ")
            ),
            syntax::Kind::Call(call) => format!(
                "{}({})",
                call.name,
                call.values.iter().map(shown).collect::<Vec<_>>().join(", ")
            ),
            other => format!("{other:?}"),
        }
    }

    fn read(question: &str) -> Query {
        read_question(question).unwrap_or_else(|mistake| panic!("{question}: {mistake:?}"))
    }

    fn first(question: &str) -> String {
        match &read(question).first.results[0] {
            Result::One { value, .. } => shown(value),
            Result::All { table, .. } => format!("{}*", table.as_deref().unwrap_or_default()),
        }
    }

    #[test]
    fn operators_bind_as_sql_says() {
        for (question, is) in [
            ("SELECT a OR b AND NOT c = d", "(a OR (b AND (NOT (c = d))))"),
            ("SELECT 1 - 2 + 3 * 4", "((1 - 2) + (3 * 4))"),
            ("SELECT a < b = c", "((a < b) = c)"),
            ("SELECT -2 || 'x' * 3", "((-2 || 'x') * 3)"),
            ("SELECT - a", "(-a)"),
            ("SELECT a NOT IN (1, 2) IS NULL", "((NOT (a IN 1, 2)) IS NULL)"),
            ("SELECT a BETWEEN 1 AND 2 AND b", "((a BETWEEN 1 AND 2) AND b)"),
            ("SELECT x.a <> f(1, b)", "(NOT (x.a = f(1, b)))"),
            ("SELECT t.*", "t*"),
            ("SELECT shop.t.a", "t.a"),
            ("SELECT -9223372036854775808", "-9223372036854775808"),
            ("SELECT 0xff", "255"),
        ] {
            assert_eq!(first(question), is);
        }
    }

    #[test]
    fn a_query_has_all_of_its_parts() {
        let query = read(
            "WITH RECURSIVE w (x) AS MATERIALIZED (SELECT 1) SELECT DISTINCT a AS b, c d FROM shop.t u LEFT OUTER JOIN (w) USING (x), \
             (SELECT 2) AS q WHERE a GROUP BY b, c HAVING d UNION ALL VALUES (1, 2), (3, 4) EXCEPT SELECT 5, 6 \
             ORDER BY 1 DESC NULLS LAST, 2 ASC LIMIT 20, 10;",
        );
        assert_eq!((query.with.len(), query.more.len(), query.order.len()), (1, 2, 2));
        assert_eq!(query.with[0].columns.as_deref(), Some(&["x".to_owned()][..]));
        assert_eq!((query.more[0].0, query.more[1].0), (Union::All, Union::Without));
        assert_eq!(
            (query.order[0].is_descending, query.order[0].nothing_first),
            (true, Some(false))
        );
        let limits = [&query.limit.most, &query.limit.before].map(|limit| limit.as_ref().map(shown));
        assert_eq!(limits, [Some("10".into()), Some("20".into())]);
        let select = &query.first;
        assert!(select.is_distinct && select.only.is_some() && select.having.is_some() && select.group.len() == 2);
        let Some(Origin {
            kind: Reads::Join(join),
            ..
        }) = &select.from
        else {
            panic!("there is a join")
        };
        assert_eq!((join.how, join.using.is_empty()), (Joins::Inner, true));
        let Reads::Join(left) = &join.left.kind else {
            panic!("there are two")
        };
        assert_eq!((left.how, &*left.using), (Joins::Left, &["x".to_owned()][..]));
        assert!(matches!(&join.right.kind, Reads::Query(_, Some(name)) if name == "q"));
    }

    #[test]
    fn what_is_wrong_is_told_with_its_place() {
        for (question, at, words) in [
            (
                "DROP TABLE t",
                0,
                "DROP would change the file, and files are only read here",
            ),
            ("x", 0, "A question begins with SELECT, as in SELECT * FROM orders"),
            ("SELECT a b c", 11, "A comma or FROM is missing before “c”"),
            (
                "SELECT 1 WHERE 2 FROM t",
                17,
                "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
            ),
            (
                "SELECT 1; SELECT 2",
                10,
                "One question at a time: another one begins here",
            ),
            (
                "SELECT (1, 2)",
                7,
                "Several values in brackets can stand only behind IN",
            ),
            ("SELECT a FROM", 13, "The name of a table is missing at the end"),
            ("SELECT a FROM t GROUP a", 22, "“BY” is missing before “a”"),
            ("SELECT (1", 9, "“)” is missing at the end"),
            ("SELECT order", 7, "A value is missing before “order”"),
            (
                "SELECT a AS order",
                12,
                "“order” is a word of SQL. A name like that stands between \"…\"",
            ),
            ("SELECT a NOT b", 13, "IN, LIKE or BETWEEN is missing before “b”"),
            (
                "SELECT a COLLATE x",
                17,
                "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “X”",
            ),
            (
                "SELECT sum(a) OVER ()",
                14,
                "Functions with OVER aren't there. GROUP BY and queries in FROM are",
            ),
            ("SELECT 1 )", 9, "“)” can't stand here"),
        ] {
            assert_eq!(
                read_question(question),
                Err(Mistake::new(at, words.into())),
                "{question}"
            );
        }
    }

    #[test]
    fn nothing_is_too_long_or_too_deep() {
        let long = |count: usize| format!("SELECT 1{}", " + 1".repeat(count));
        assert!(read_question(&long(1000)).is_ok());
        assert!(read_question(&long(1001)).is_err_and(|mistake| mistake.words.contains("1,000 parts stand in a row")));
        let deep = |count: usize| format!("SELECT {}1{}", "(".repeat(count), ")".repeat(count));
        assert!(read_question(&deep(100)).is_ok());
        assert!(
            read_question(&deep(101)).is_err_and(|mistake| mistake.words.contains("100 parts stand in one another"))
        );
        // Brackets before each of many long rows.
        let mut both = String::from("1");
        for _ in 0..3 {
            both = format!("({both}){}", " + 1".repeat(900));
        }
        assert!(read_question(&format!("SELECT {both}")).is_err());
    }
}
