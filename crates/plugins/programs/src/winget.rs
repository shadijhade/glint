//! winget, which comes with Windows. All it writes is for people, in the language of Windows, but for its codes and what it calls
//! the programs. So its tables are read as they stand.

use crate::about::{About, Fields, about_from, winget_fields};
use crate::program::{Came, Known, Manager, Outcome, Program, Wrong, both};
use crate::reasons::outcome_of_winget;
use crate::tables::winget_tables;
use crate::terminal::{self, Ended, Hears};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::letters::{is_space, is_word, trimmed};
use glint_plugin::{say, store};
use serde_json::Value as Json;
use std::collections::BTreeMap;

const NOTHING_FOUND: u32 = 0x8a15_0014;
const NOTHING_NEWER: u32 = 0x8a15_002b;
const TERMS_OF_SOURCES: u32 = 0x8a15_0046;

/// How many programs a search gives. The best ones are first.
pub const MOST_FOUND: usize = 200;

/// What winget writes for a version that nobody knows, in every language.
const UNKNOWN: &str = "Unknown";

/// Where the plugin keeps that the person agreed to the terms of winget's sources.
const AGREED: &str = "agreed to winget's sources";

/// The person agrees to the terms of winget's sources.
pub async fn agree_to_sources() -> Done {
    store::set(AGREED, &Json::Bool(true)).await
}

/// Has winget write what it can install again into the file at `path`.
pub async fn export_to(path: &str) -> Came {
    reads(&["export", "--output", path]).await.map(|_| ())
}

/// What is on this PC.
pub async fn look() -> Came<Known> {
    let (listed, upgrades) = both(reads(&["list"]), reads(&["upgrade", "--include-unknown"])).await?;
    let mut newer = Vec::new();
    for table in winget_tables(&upgrades) {
        // The second table has what winget updates only by its name, as it does so itself. A line with a colon says that.
        let updates_itself = table.above.ends_with([':', '：']);
        newer.extend(table.rows.iter().map(|row| Program {
            newer: row.get(3).filter(|newer| !newer.is_empty()).cloned(),
            updates_itself,
            ..program_in(row, 4)
        }));
    }
    let is_newer = |program: &Program| {
        let is_same = |other: &Program| other.id == program.id && other.version == program.version;
        newer.iter().any(is_same)
    };
    let others = programs_in(&listed).into_iter().filter(|program| !is_newer(program));
    let others: Vec<Program> = others.collect();
    let count = newer.len() + others.len();
    let mut programs: Vec<Program> = newer.into_iter().chain(others).filter(is_whole).collect();
    let mut times = BTreeMap::<String, usize>::new();
    for program in &programs {
        *times.entry(program.id.clone()).or_default() += 1;
    }
    for program in &mut programs {
        program.is_twice = times.get(&program.id).is_some_and(|times| *times > 1);
    }
    Ok(Known {
        is_cut: programs.len() < count,
        doubt: doubt_of(&listed),
        programs,
        trouble: String::new(),
    })
}

/// Looks for programs that can be installed.
pub async fn find(words: &str) -> Came<Vec<Program>> {
    let found = reads(&[
        "search",
        &format!("--query={words}"),
        "--count",
        &MOST_FOUND.to_string(),
    ])
    .await?;
    Ok(programs_in(&found).into_iter().filter(is_whole).collect())
}

/// What is known of a program.
pub async fn about(program: &Program) -> Came<About> {
    let shown = async {
        if program.is_elsewhere() {
            return Ok(Vec::new());
        }
        reads(&with(&["show"], &only(program), &[])).await
    };
    let here = async {
        // An old winget has no `--details`. Of two versions it has both, and nobody could tell them apart.
        if program.is_twice {
            return Ok(Fields::default());
        }
        let ended = asks(&with(&["list"], &only(program), &["--details"])).await?;
        Ok(match ended.code {
            0 => winget_fields(&ended.lines),
            _ => Fields::default(),
        })
    };
    let (shown, here) = both(shown, here).await?;
    // The version of what is on this PC is known.
    Ok(about_from(&here.without("Version").and(winget_fields(&shown))))
}

/// The arguments that have it update a program.
#[must_use]
pub fn update(program: &Program) -> Vec<String> {
    let more: &[&str] = if program.version.is_empty() {
        &["--include-unknown"]
    } else {
        &[]
    };
    owned(&with(&["upgrade"], &only(program), more))
}

/// The same for an installation.
#[must_use]
pub fn install(program: &Program) -> Vec<String> {
    owned(&with(&["install"], &only(program), &[]))
}

/// The same for a removal.
#[must_use]
pub fn remove(program: &Program) -> Vec<String> {
    let which = ["--version", program.version.as_str()];
    let more: &[&str] = if program.is_twice && !program.version.is_empty() {
        &which
    } else {
        &[]
    };
    owned(&with(&["uninstall"], &only(program), more))
}

/// Has it do something.
pub async fn does(args: Vec<String>, heard: Hears<'_>) -> Came<(Outcome, Ended)> {
    let ended = terminal::does("winget", silently(args).await?, heard).await?;
    Ok((outcome_of_winget(&ended), ended))
}

/// The arguments that name this program and no other.
fn only(program: &Program) -> Vec<&str> {
    let mut args = vec!["--exact", "--id", &program.id];
    if !program.source.is_empty() {
        args.extend(["--source", &program.source]);
    }
    args
}

fn with<'a>(first: &[&'a str], then: &[&'a str], last: &[&'a str]) -> Vec<&'a str> {
    [first, then, last].concat()
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

/// Why winget can have missed newer versions, if it can. Above its list it says which of its sources it can't reach.
fn doubt_of(listed: &[String]) -> String {
    let above = listed.iter().position(|line| line.starts_with("----")).unwrap_or(0);
    // “Failed in attempting to update the source: winget”. In all of its languages, the source is the last word.
    let what = listed.iter().take(above).find(|line| ends_with_source(line));
    what.map(|what| say!("{name}: {what}", name = Manager::Winget.title(), what = what))
        .unwrap_or_default()
}

/// Whether the last word of a line stands behind a colon or a full stop, maybe in quotes: `source: 'winget'`.
fn ends_with_source(line: &str) -> bool {
    let line = line.strip_suffix('\'').unwrap_or(line);
    let before = line.trim_end_matches(|letter| is_word(letter) || letter == '.' || letter == '-');
    let word = line.len() - before.len();
    let before = before.strip_suffix('\'').unwrap_or(before);
    let sign = before.trim_end_matches(is_space);
    word > 0 && sign.len() < before.len() && sign.ends_with([':', '：', '.'])
}

/// Whether an old winget has written all of its name. It has only 120 places for a row, and cuts the names that don't fit.
fn is_whole(program: &Program) -> bool {
    !program.id.is_empty() && !program.id.ends_with('…')
}

/// The programs in the first table of `lines`: their names, what winget calls them, their versions, and maybe more.
fn programs_in(lines: &[String]) -> Vec<Program> {
    let Some(table) = winget_tables(lines).into_iter().next() else {
        return Vec::new();
    };
    // The source is last. A winget that has only one leaves it out, and then a newer version is there, or "Tag: browser".
    let is_source = |text: &String| !text.contains(|sign: char| sign.is_ascii_digit() || sign == ':');
    let has_source = table
        .rows
        .iter()
        .all(|row| row.len() > 4 || (row.len() == 4 && is_source(&row[3])));
    let source = |row: &Vec<String>| {
        if has_source {
            row.len().saturating_sub(1)
        } else {
            usize::MAX
        }
    };
    table.rows.iter().map(|row| program_in(row, source(row))).collect()
}

/// The program in a row, with its source in this column.
fn program_in(row: &[String], source: usize) -> Program {
    let text = |column: usize| row.get(column).map(String::as_str).unwrap_or_default();
    let version = Some(text(2)).filter(|version| *version != UNKNOWN).unwrap_or_default();
    Program::new(Manager::Winget, text(1), text(0), version, text(source))
}

/// `args` without a question that nobody would see.
async fn silently(mut args: Vec<String>) -> Done<Vec<String>> {
    args.push("--disable-interactivity".into());
    if matches!(store::get(AGREED).await?, Json::Bool(true)) {
        args.push("--accept-source-agreements".into());
    }
    Ok(args)
}

async fn asks(args: &[&str]) -> Came<Ended> {
    terminal::asks("winget", silently(owned(args)).await?).await
}

/// What winget writes when it only looks something up. Nothing stands there when it finds nothing.
async fn reads(args: &[&str]) -> Came<Vec<String>> {
    let ended = asks(args).await?;
    match ended.code {
        0 => Ok(ended.lines),
        NOTHING_FOUND | NOTHING_NEWER => Ok(Vec::new()),
        TERMS_OF_SOURCES => Err(Wrong::WantsAgreement(trimmed(&ended.lines.join("\n")).to_owned())),
        _ => Err(Fault::Said(outcome_of_winget(&ended).text).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_source_is_the_last_word_of_what_is_wrong_with_it() {
        for line in [
            "Failed in attempting to update the source: winget",
            "Errore durante la ricerca nell'origine; i risultati non verranno inclusi: 'msstore'",
            "尝试更新源失败： winget",
            "원본을 업데이트하지 못했습니다. winget",
        ] {
            assert!(ends_with_source(line), "{line}");
        }
        for line in [
            "The `msstore` source requires that you view the following agreements before using.",
            "Terms of Transaction: https://aka.ms/microsoft-store-terms-of-transaction",
            "source:winget",
            "a source: with two words",
            "source: ",
            "winget",
            "",
        ] {
            assert!(!ends_with_source(line), "{line}");
        }
    }
}
