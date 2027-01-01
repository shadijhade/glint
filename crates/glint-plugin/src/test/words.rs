//! Looks whether a plugin has each of its sentences in all of its languages.

use crate::words::{Languages, Text};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// What is wrong with a plugin's languages: a sentence that one hasn't got, one that nobody says, or one that has another
/// `{name}` in it than the English one. Where English says something for one thing alone, without a name, others can too.
/// `source` is the folder with the plugin's code, in which its tables are in `words`.
///
/// # Panics
///
/// When the code can't be read.
#[must_use]
pub fn wrong(source: &Path, languages: Languages) -> Vec<String> {
    let mut said = BTreeSet::new();
    sentences_in(source, &mut said);
    let english = languages.iter().find(|language| language.code == "en");
    let english = english.map_or(&[][..], |language| language.words);
    let mut wrong = Vec::new();
    for language in languages {
        let code = language.code;
        let words: BTreeMap<&str, &Text> = language.words.iter().map(|(own, text)| (*own, text)).collect();
        if words.len() < language.words.len() {
            wrong.push(format!("{code} has a sentence twice"));
        }
        // English has only those of a count: all others stand where they are said.
        if code != "en" {
            let missing = said.iter().filter(|sentence| !words.contains_key(sentence.as_str()));
            wrong.extend(missing.map(|sentence| format!("{code} hasn't got \"{sentence}\"")));
        }
        for (sentence, text) in words {
            if !said.contains(sentence) {
                wrong.push(format!("{code} has \"{sentence}\", which nobody says"));
            }
            let all = names_in(sentence);
            let own = english.iter().filter(|(own, _)| *own == sentence);
            let fewer: Vec<_> = own.flat_map(|(_, text)| forms_of(text)).map(names_in).collect();
            for form in forms_of(text) {
                let names = names_in(form);
                let is_right = match code {
                    "en" => names.is_subset(&all),
                    _ => names == all || fewer.contains(&names),
                };
                if !is_right {
                    wrong.push(format!("{code} has other names in \"{form}\" than \"{sentence}\" has"));
                }
            }
        }
    }
    wrong
}

/// The ways in which a text is said: one, or one for each kind of count.
fn forms_of(text: &Text) -> Vec<&'static str> {
    match text {
        Text::Said(line) => vec![line],
        Text::Counted(forms) => forms.iter().map(|(_, line)| *line).collect(),
    }
}

/// The names that stand in a sentence: "name" of "{n} of {name}". The number isn't one, as one or two needn't be said so.
fn names_in(sentence: &str) -> BTreeSet<String> {
    let parts = sentence.split('{').skip(1);
    let names = parts.filter_map(|part| part.split_once('}'));
    names
        .map(|(name, _)| name.to_owned())
        .filter(|name| name != "n")
        .collect()
}

/// Adds the sentences that are said in the code of a folder.
fn sentences_in(folder: &Path, said: &mut BTreeSet<String>) {
    let entries = fs::read_dir(folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
    for entry in entries {
        let path = entry.expect("an entry of the folder").path();
        let is_words = path.file_stem().is_some_and(|stem| stem == "words");
        if path.is_dir() && !is_words {
            sentences_in(&path, said);
        } else if path.extension().is_some_and(|kind| kind == "rs") && !is_words {
            let code = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            for mark in ["say!(", "sentence!("] {
                let places = code
                    .split(mark)
                    .skip(1)
                    .filter_map(|after| after.trim_start().strip_prefix('"'));
                said.extend(places.map(text_of));
            }
        }
    }
}

/// The text that the literal in `code` is, which begins behind its first quotation mark.
fn text_of(code: &str) -> String {
    let mut text = String::new();
    let mut signs = code.chars();
    while let Some(sign) = signs.next().filter(|sign| *sign != '"') {
        if sign != '\\' {
            text.push(sign);
            continue;
        }
        match signs.next() {
            Some('n') => text.push('\n'),
            // The line goes on below, without the blanks before it. Git can have given the file the ends of lines of Windows.
            Some('\n' | '\r') => signs = signs.as_str().trim_start().chars(),
            Some(other) => text.push(other),
            None => {}
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::{Form, Language};

    #[test]
    fn a_sentence_that_a_language_lacks_is_found() {
        // This file says some, as the code of a plugin does: each stands behind the mark of one.
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gold/said");
        let languages: Languages = &[Language {
            code: "de",
            words: &[
                ("Save", Text::Said("Sichern")),
                (
                    "{n} files in \"{name}\"",
                    Text::Counted(&[(Form::One, "Eine Datei"), (Form::Other, "{n} in {name}")]),
                ),
                ("Gone", Text::Said("Weg")),
            ],
        }];
        let english = Language {
            code: "en",
            words: &[(
                "{n} files in \"{name}\"",
                Text::Counted(&[(Form::One, "The file"), (Form::Other, "{n} in {home}")]),
            )],
        };
        let both = [english, languages[0]];
        assert_eq!(
            wrong(&source, Box::leak(Box::new(both))),
            [
                "en has other names in \"{n} in {home}\" than \"{n} files in \"{name}\"\" has",
                "de hasn't got \"One line that goes on\"",
                "de has \"Gone\", which nobody says",
            ]
        );
        assert_eq!(
            wrong(&source, languages),
            [
                "de hasn't got \"One line that goes on\"",
                "de has \"Gone\", which nobody says",
                "de has other names in \"Eine Datei\" than \"{n} files in \"{name}\"\" has",
            ]
        );
    }
}
