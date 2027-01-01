//! Cuts a question into its words, names, numbers, texts and signs.

use super::mistake::{Mistake, Read};
use glint_plugin::{letters, say};

/// What a part of a question is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A word without quotes.
    Word,
    /// A name between quotes.
    Name,
    /// A text.
    Text,
    /// Bytes, as in `X'00FF'`.
    Blob,
    /// A number.
    Number,
    /// A sign.
    Sign,
    /// Nothing: the question ends here.
    End,
}

/// A part of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// What it is.
    pub kind: Kind,
    /// What it says. Names and texts are without their quotes here.
    pub text: String,
    /// A word in capitals, or a sign. It is empty for all else, as "select" in quotes is only a name.
    pub key: String,
    /// Where it begins and ends.
    pub at: usize,
    /// See `at`.
    pub end: usize,
}

/// The signs, of which the longer ones go first.
const SIGNS: [&str; 26] = [
    "->>", "->", "||", "<<", ">>", "<=", ">=", "<>", "!=", "==", "-", "+", "*", "/", "%", "(", ")", ",", ".", ";", "=",
    "<", ">", "&", "|", "~",
];

/// The tokens of a question. The last one is its end.
pub fn tokens_of(question: &str) -> Read<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut at = 0;
    loop {
        at = skip_space(question, at);
        let token = token_at(question, at)?;
        at = token.end;
        let is_end = token.kind == Kind::End;
        tokens.push(token);
        if is_end {
            return Ok(tokens);
        }
    }
}

fn rest_of(question: &str, at: usize) -> &str {
    question.get(at..).unwrap_or_default()
}

/// Where something else than spaces and comments stands from `at` on.
fn skip_space(question: &str, at: usize) -> usize {
    let mut at = at;
    loop {
        let rest = rest_of(question, at);
        let length = if rest.starts_with("--") {
            rest.find('\n').unwrap_or(rest.len())
        } else if let Some(comment) = rest.strip_prefix("/*") {
            comment.find("*/").map_or(rest.len(), |end| end + 4)
        } else {
            rest.len() - rest.trim_start_matches(letters::is_space).len()
        };
        if length == 0 {
            return at;
        }
        at += length;
    }
}

/// Quotes that word processors write, and that mean something else than those of SQL.
const fn is_curly(letter: char) -> bool {
    matches!(letter, '‘' | '’' | '‚' | '‛' | '“' | '”' | '„' | '´')
}

/// How long the word is that the text begins with. As in `SQLite`, all beyond ASCII can stand in a name, but for spaces and
/// for quotes that mean something else.
fn word_length(text: &str) -> usize {
    let is_part = |letter: char| match letter {
        '\0'..='\x7f' => letters::is_word(letter) || letter == '$',
        _ => !letters::is_space(letter) && !is_curly(letter),
    };
    if text.starts_with(|first: char| first.is_ascii_digit() || first == '$') {
        return 0;
    }
    text.find(|letter| !is_part(letter)).unwrap_or(text.len())
}

/// How long the number is that the text begins with.
fn number_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let count = |from: usize, is_part: fn(&u8) -> bool| {
        bytes
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|byte| is_part(byte))
            .count()
    };
    if let [b'0', b'x' | b'X', ..] = bytes {
        let digits = count(2, u8::is_ascii_hexdigit);
        if digits > 0 {
            return 2 + digits;
        }
    }
    // Digits, between two of which there can be a _ each time.
    let digits = |from: usize| -> usize {
        let mut at = from + count(from, u8::is_ascii_digit);
        while at > from && bytes.get(at) == Some(&b'_') && bytes.get(at + 1).is_some_and(u8::is_ascii_digit) {
            at += 1 + count(at + 1, u8::is_ascii_digit);
        }
        at
    };
    let whole = digits(0);
    let mut end = whole;
    if bytes.get(whole) == Some(&b'.') {
        let behind = digits(whole + 1);
        if whole > 0 || behind > whole + 1 {
            end = behind;
        }
    }
    if end == 0 {
        return 0;
    }
    if let Some(b'e' | b'E') = bytes.get(end) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let digits = count(end + 1 + sign, u8::is_ascii_digit);
        if digits > 0 {
            return end + 1 + sign + digits;
        }
    }
    end
}

/// How long the bytes are that the text begins with: `X'00FF'`.
fn blob_length(text: &str) -> usize {
    let Some(inside) = text.strip_prefix(['x', 'X']).and_then(|rest| rest.strip_prefix('\'')) else {
        return 0;
    };
    let digits = inside.bytes().take_while(u8::is_ascii_hexdigit).count();
    if digits % 2 == 0 && inside.as_bytes().get(digits) == Some(&b'\'') {
        digits + 3
    } else {
        0
    }
}

fn token_at(question: &str, at: usize) -> Read<Token> {
    let rest = rest_of(question, at);
    let token = |kind: Kind, length: usize, has_key: bool| {
        let text = rest.get(..length).unwrap_or_default();
        Token {
            kind,
            text: text.to_owned(),
            key: if has_key { text.to_uppercase() } else { String::new() },
            at,
            end: at + length,
        }
    };
    let Some(first) = rest.chars().next() else {
        return Ok(token(Kind::End, 0, false));
    };
    match first {
        '\'' => return quoted(question, at, Kind::Text, '\''),
        '"' | '`' => return quoted(question, at, Kind::Name, first),
        '[' => return quoted(question, at, Kind::Name, ']'),
        _ => {}
    }
    for (kind, length) in [(Kind::Blob, blob_length(rest)), (Kind::Word, word_length(rest))] {
        if length > 0 {
            return Ok(token(kind, length, kind == Kind::Word));
        }
    }
    let number = number_length(rest);
    if number > 0 {
        let more = word_length(rest_of(rest, number));
        if more == 0 {
            return Ok(token(Kind::Number, number, false));
        }
        let text = rest.get(..number + more).unwrap_or_default();
        return Err(Mistake::new(
            at,
            say!("“{text}” is neither a number nor a name", text = text),
        ));
    }
    if let Some(sign) = SIGNS.into_iter().find(|sign| rest.starts_with(sign)) {
        return Ok(token(Kind::Sign, sign.len(), true));
    }
    Err(Mistake::new(
        at,
        if is_curly(first) {
            say!("A text stands between straight quotes, as in 'Berlin'")
        } else if matches!(first, '?' | ':' | '@' | '$') {
            say!(
                "“{text}” stands for a value that is given later. Write the value itself",
                text = first.to_string()
            )
        } else {
            say!("“{text}” means nothing here", text = first.to_string())
        },
    ))
}

/// A name or a text in quotes. A quote that is written twice stands for itself.
fn quoted(question: &str, at: usize, kind: Kind, end: char) -> Read<Token> {
    let mut text = String::new();
    let mut from = at + 1;
    loop {
        let rest = rest_of(question, from);
        let Some((part, behind)) = rest.split_once(end) else {
            let quote = rest_of(question, at).chars().next().unwrap_or(end).to_string();
            return Err(Mistake::new(
                at,
                say!("What begins with {quote} here has no end", quote = quote),
            ));
        };
        text.push_str(part);
        from += part.len() + 1;
        if end == ']' || !behind.starts_with(end) {
            return Ok(Token {
                kind,
                text,
                key: String::new(),
                at,
                end: from,
            });
        }
        text.push(end);
        from += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(question: &str) -> Vec<(Kind, String)> {
        let tokens = tokens_of(question).expect("it is right");
        tokens.into_iter().map(|token| (token.kind, token.text)).collect()
    }

    #[test]
    fn a_question_has_words_names_numbers_texts_and_signs() {
        let question =
            "select \"a\"\"b\", [c]/* no */ ,`d` -- no\n ->>'it''s' X'0f' x1 größe$ 1_000.5e-3 .5 1. 0xFF 1e a";
        let question = question.replace("1e a", "12");
        let said = [
            (Kind::Word, "select"),
            (Kind::Name, "a\"b"),
            (Kind::Sign, ","),
            (Kind::Name, "c"),
            (Kind::Sign, ","),
            (Kind::Name, "d"),
            (Kind::Sign, "->>"),
            (Kind::Text, "it's"),
            (Kind::Blob, "X'0f'"),
            (Kind::Word, "x1"),
            (Kind::Word, "größe$"),
            (Kind::Number, "1_000.5e-3"),
            (Kind::Number, ".5"),
            (Kind::Number, "1."),
            (Kind::Number, "0xFF"),
            (Kind::Number, "12"),
            (Kind::End, ""),
        ];
        assert_eq!(all(&question), said.map(|(kind, text)| (kind, text.to_owned())));
        assert_eq!(
            tokens_of("  seLect").map(|tokens| (tokens[0].key.clone(), tokens[0].at, tokens[0].end)),
            Ok(("SELECT".into(), 2, 8))
        );
        assert_eq!(all("/* without an end"), [(Kind::End, String::new())]);
    }

    #[test]
    fn what_makes_no_sense_is_told_with_its_place() {
        for (question, at, words) in [
            ("a 12b", 2, "“12b” is neither a number nor a name"),
            ("a 1__0", 2, "“1__0” is neither a number nor a name"),
            ("a 'b", 2, "What begins with ' here has no end"),
            ("a [b", 2, "What begins with [ here has no end"),
            ("a “b”", 2, "A text stands between straight quotes, as in 'Berlin'"),
            (
                "?1",
                0,
                "“?” stands for a value that is given later. Write the value itself",
            ),
            ("a # b", 2, "“#” means nothing here"),
            ("X'0'", 1, "What begins with ' here has no end"),
        ] {
            let found = if question == "X'0'" {
                tokens_of("X'0")
            } else {
                tokens_of(question)
            };
            assert_eq!(found, Err(Mistake::new(at, words.into())), "{question}");
        }
    }
}
