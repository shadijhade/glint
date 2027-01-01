//! Goes through the tokens of a question, for what reads its expressions and its queries.

use super::mistake::{Mistake, Read};
use super::tokens::{Kind, Token, tokens_of};
use glint_plugin::{letters, say};

/// Words that begin or join parts of a question. As names they need quotes.
const RESERVED: [&str; 34] = [
    "ALL",
    "AND",
    "AS",
    "BETWEEN",
    "CASE",
    "CAST",
    "COLLATE",
    "DISTINCT",
    "ELSE",
    "ESCAPE",
    "EXCEPT",
    "EXISTS",
    "FROM",
    "GROUP",
    "HAVING",
    "IN",
    "INTERSECT",
    "INTO",
    "IS",
    "ISNULL",
    "JOIN",
    "LIMIT",
    "NOT",
    "NOTNULL",
    "NULL",
    "ON",
    "OR",
    "ORDER",
    "SELECT",
    "THEN",
    "UNION",
    "USING",
    "VALUES",
    "WHEN",
];

fn is_reserved(key: &str) -> bool {
    RESERVED.contains(&key) || key == "WHERE"
}

/// How many brackets, signs, NOT and CASE can stand in one another.
const DEEPEST: usize = 100;

/// How many values or tables can stand in a row, as in `1 + 1 + 1`. `SQLite` has this limit too.
pub const MOST_VALUES: usize = 1000;

/// The same for queries.
pub const MOST_QUERIES: usize = 500;

/// Refuses a row of parts that is too long.
pub fn check_length(length: usize, at: usize, most: usize) -> Read {
    if length > most {
        return Err(Mistake::new(
            at,
            say!("More than {n} parts stand in a row here", n = most),
        ));
    }
    Ok(())
}

/// A name as somebody would write it: between quotes only where it needs them.
#[must_use]
pub fn as_written(name: &str) -> String {
    let is_plain = |letter: char| letters::is_letter(letter) || letter == '_';
    let is_part = |letter: char| is_plain(letter) || letters::is_mark(letter) || letters::is_number(letter);
    if name.starts_with(is_plain) && name.chars().all(is_part) && !is_reserved(&name.to_uppercase()) {
        name.to_owned()
    } else {
        // Between quotes, every name can stand in a question.
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

/// Goes through a question.
pub struct Cursor<'q> {
    question: &'q str,
    tokens: Vec<Token>,
    index: usize,
    depth: usize,
}

impl<'q> Cursor<'q> {
    /// Begins at the beginning.
    pub fn over(question: &'q str) -> Read<Self> {
        Ok(Self {
            question,
            tokens: tokens_of(question)?,
            index: 0,
            depth: 0,
        })
    }

    /// The token that stands so many behind the next one.
    fn ahead(&self, ahead: usize) -> &Token {
        /// What stands behind the end.
        const END: &Token = &Token {
            kind: Kind::End,
            text: String::new(),
            key: String::new(),
            at: 0,
            end: 0,
        };
        self.tokens
            .get(self.index + ahead)
            .or_else(|| self.tokens.last())
            .unwrap_or(END)
    }

    /// The next token.
    #[must_use]
    pub fn peek(&self) -> &Token {
        self.ahead(0)
    }

    /// Where it begins.
    #[must_use]
    pub fn at(&self) -> usize {
        self.peek().at
    }

    /// What kind it is of.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.peek().kind
    }

    /// Whether it is this word or sign.
    #[must_use]
    pub fn is(&self, key: &str) -> bool {
        self.peek().key == key
    }

    /// Whether the token so many behind it is this word or sign.
    #[must_use]
    pub fn is_ahead(&self, ahead: usize, key: &str) -> bool {
        self.ahead(ahead).key == key
    }

    /// Goes past the next token.
    pub fn take(&mut self) -> Token {
        let token = self.peek().clone();
        self.index += 1;
        token
    }

    /// Goes on if the next token is this word or sign.
    pub fn takes(&mut self, key: &str) -> bool {
        self.takes_all(&[key])
    }

    /// Goes on if the next tokens are these words or signs.
    pub fn takes_all(&mut self, keys: &[&str]) -> bool {
        let are_there = keys.iter().enumerate().all(|(ahead, key)| self.is_ahead(ahead, key));
        if are_there {
            self.index += keys.len();
        }
        are_there
    }

    /// The mistake that something is missing here: at the end of the question, or before what stands there instead.
    pub fn missing(&self, at_end: impl FnOnce() -> String, before: impl FnOnce(&str) -> String) -> Mistake {
        let Token { kind, at, end, .. } = self.peek();
        let words = if *kind == Kind::End {
            at_end()
        } else {
            before(self.question.get(*at..*end).unwrap_or_default())
        };
        Mistake::new(*at, words)
    }

    /// Goes past this word or sign, which has to stand here.
    pub fn expects(&mut self, key: &str) -> Read {
        if self.takes(key) {
            return Ok(());
        }
        Err(self.missing(
            || say!("“{sign}” is missing at the end", sign = key),
            |found| say!("“{sign}” is missing before “{found}”", sign = key, found = found),
        ))
    }

    /// Whether a name can stand here.
    #[must_use]
    pub fn is_name(&self) -> bool {
        let Token { kind, key, .. } = self.peek();
        *kind == Kind::Name || (*kind == Kind::Word && !is_reserved(key))
    }

    /// The name that has to stand here.
    pub fn name(&mut self) -> Read<String> {
        if self.is_name() {
            return Ok(self.take().text);
        }
        let Token { kind, at, text, .. } = self.peek();
        if *kind == Kind::Word {
            return Err(Mistake::new(
                *at,
                say!(
                    "“{word}” is a word of SQL. A name like that stands between \"…\"",
                    word = text.clone()
                ),
            ));
        }
        Err(self.missing(
            || say!("A name is missing at the end"),
            |found| say!("A name is missing before “{found}”", found = found),
        ))
    }

    /// What `read` finds as a part of what is being read.
    pub fn deeper<Found>(&mut self, read: impl FnOnce(&mut Self) -> Read<Found>) -> Read<Found> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(too_deep(self.at(), DEEPEST));
        }
        let found = read(self)?;
        self.depth -= 1;
        Ok(found)
    }

    /// What `read` finds between ( and ).
    pub fn inside<Found>(&mut self, read: impl FnOnce(&mut Self) -> Read<Found>) -> Read<Found> {
        self.expects("(")?;
        let found = self.deeper(read)?;
        self.expects(")")?;
        Ok(found)
    }

    /// What `read` finds between commas.
    pub fn list<Found>(&mut self, mut read: impl FnMut(&mut Self) -> Read<Found>) -> Read<Vec<Found>> {
        let mut found = vec![read(self)?];
        while self.takes(",") {
            found.push(read(self)?);
        }
        Ok(found)
    }

    /// The question from a place in it up to where the last token ended.
    #[must_use]
    pub fn text_from(&self, at: usize) -> &'q str {
        let end = self
            .index
            .checked_sub(1)
            .and_then(|last| self.tokens.get(last).or_else(|| self.tokens.last()));
        self.question
            .get(at..end.map_or(at, |token| token.end))
            .unwrap_or_default()
    }
}

/// Parts stand too deep in one another.
#[must_use]
pub fn too_deep(at: usize, most: usize) -> Mistake {
    Mistake::new(at, say!("More than {n} parts stand in one another here", n = most))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_quotes_only_where_it_needs_them() {
        for (name, written) in [
            ("größe_2", "größe_2"),
            ("2nd", "\"2nd\""),
            ("a b", "\"a b\""),
            ("Order", "\"Order\""),
            ("a\"b", "\"a\"\"b\""),
            ("", "\"\""),
            ("where", "\"where\""),
        ] {
            assert_eq!(as_written(name), written);
        }
    }
}
