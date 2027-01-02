//! Encoded words, by which a head has more than ASCII in it (RFC 2047): "=?utf-8?Q?Caf=C3=A9?=".

use crate::bytes::charsets::text_in;
use crate::bytes::encodings::{from_base64, from_quoted_printable};
use glint_plugin::js;
use glint_plugin::letters::is_space;

struct Word {
    charset: String,
    bytes: Vec<u8>,
    /// Where the text goes on behind it.
    end: usize,
}

/// Words that are one text: many programs cut a character in two, one half in each of two words.
fn join(words: &mut Vec<Word>, plain: &mut String) {
    if let Some(first) = words.first() {
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.bytes.iter().copied()).collect();
        plain.push_str(&text_in(&bytes, &first.charset));
    }
    words.clear();
}

/// The text with its encoded words as what they stand for.
#[must_use]
pub fn decoded(text: &str) -> String {
    let find = |from: usize| Some(from + text.get(from..)?.find("=?")?);
    let (mut plain, mut done, mut end, mut words) = (String::new(), 0, 0, Vec::new());
    let mut next = find(0);
    while let Some(at) = next {
        // Without an end here, no word that begins later has one either.
        let Some(last) = end_of_word(text, at, end) else { break };
        end = last;
        if let Some(word) = word_at(text, at, end) {
            let between = text.get(done..at).unwrap_or_default();
            // Blanks between two words are only there to keep them apart.
            if words.is_empty() || !between.chars().all(is_space) {
                join(&mut words, &mut plain);
                plain.push_str(between);
            } else if words.first().is_some_and(|first: &Word| first.charset != word.charset) {
                join(&mut words, &mut plain);
            }
            done = word.end;
            words.push(word);
        }
        next = find(done.max(at + 2));
    }
    join(&mut words, &mut plain);
    plain.push_str(text.get(done..).unwrap_or_default());
    plain
}

/// Where the "?=" of a word begins, which can't be before its third "?". It is the `last` one if that is far enough.
fn end_of_word(text: &str, at: usize, last: usize) -> Option<usize> {
    let find = |sign: &str, from: usize| Some(from + text.get(from..)?.find(sign)?);
    let encoding = find("?", at + 2)?;
    let content = find("?", encoding + 1)?;
    if last > content {
        Some(last)
    } else {
        find("?=", content + 1)
    }
}

/// The word between `at` and the `end` of its content.
fn word_at(text: &str, at: usize, end: usize) -> Option<Word> {
    let (charset, rest) = text.get(at + 2..end)?.split_once('?')?;
    let (encoding, content) = rest.split_once('?')?;
    let is_name = (1..=60).contains(&js::length(charset)) && !charset.contains(is_space);
    let bytes = match encoding {
        "b" | "B" if is_name => from_base64(content.as_bytes()),
        "q" | "Q" if is_name => from_quoted_printable(content.as_bytes(), true),
        _ => return None,
    };
    // Behind a "*" the language can stand (RFC 2231).
    let charset = charset.split('*').next().unwrap_or_default();
    Some(Word {
        charset: charset.to_lowercase(),
        bytes,
        end: end + 2,
    })
}
