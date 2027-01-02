//! Scoop, which keeps programs in a folder of the person's. All it writes is in English, and its codes say little.

use crate::about::{About, about_from, scoop_fields};
use crate::program::{Came, Known, Manager, Outcome, Program, both};
use crate::reasons::{error_in, last_of, outcome_of_scoop};
use crate::tables::powershell_table;
use crate::terminal::{self, Ended, Hears, asks};
use glint_plugin::fault::Fault;
use glint_plugin::letters::{is_letter, is_number, is_space, is_word, trimmed};
use glint_plugin::say;
use serde_json::Value as Json;
use std::collections::BTreeMap;

/// The arguments that have Scoop get its lists of programs anew.
pub const RENEWS: [&str; 1] = ["update"];

/// What is on this PC.
pub async fn look() -> Came<Known> {
    let status = async { asks("scoop", vec!["status".into()]).await };
    let (exported, status) = both(exported(), status).await?;
    let latest: BTreeMap<String, String> = powershell_table(&status.lines)
        .into_iter()
        .map(|mut row| {
            let mut take = |head| row.remove(head).unwrap_or_default();
            (take("Name"), take("Latest Version"))
        })
        .collect();
    let apps = exported["apps"].as_array().into_iter().flatten();
    let programs = apps.map(|app| {
        let text = |key: &str| app[key].as_str().unwrap_or_default();
        let (name, about) = (text("Name"), text("Info"));
        let is_held = about.contains("Held package");
        Program {
            newer: latest.get(name).filter(|newer| !is_held && !newer.is_empty()).cloned(),
            is_for_all: about.contains("Global install"),
            ..program_from(name, text("Version"), text("Source"))
        }
    });
    Ok(Known {
        programs: programs.collect(),
        doubt: doubt_of(&status),
        trouble: trouble_of(&status),
        is_cut: false,
    })
}

/// Looks for programs that can be installed.
pub async fn find(words: &str) -> Came<Vec<Program>> {
    let pattern = pattern_of(words);
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    let ended = asks("scoop", vec!["search".into(), pattern]).await?;
    let programs = powershell_table(&ended.lines).into_iter().filter_map(|row| {
        let text = |head: &str| row.get(head).map(String::as_str).unwrap_or_default();
        let (name, version) = (text("Name"), text("Version"));
        // Those without a version are in a bucket that isn't here.
        (!name.is_empty() && !version.is_empty()).then(|| program_from(name, version, text("Source")))
    });
    Ok(programs.collect())
}

/// Scoop takes a pattern, or shows its help when that is `-h`. Each word is meant as it is, with anything between two of them.
fn pattern_of(words: &str) -> String {
    let is_meant = |letter: &char| {
        is_letter(*letter) || is_number(*letter) || is_space(*letter) || matches!(letter, '_' | '.' | '+' | '-')
    };
    let words: String = words.chars().filter(is_meant).collect();
    let words = words.trim_start_matches(|letter| is_space(letter) || letter == '-');
    let words = words.replace('.', "\\.").replace('+', "\\+");
    let words: Vec<&str> = trimmed(&words)
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(".*")
}

/// What is known of a program.
pub async fn about(program: &Program) -> Came<About> {
    let ended = asks("scoop", vec!["info".into(), name_of(program)]).await?;
    Ok(about_from(&scoop_fields(&ended.lines)))
}

/// The arguments that have it update a program.
#[must_use]
pub fn update(program: &Program) -> Vec<String> {
    for_all(program, vec!["update".into(), program.id.clone()])
}

/// The same for an installation.
#[must_use]
pub fn install(program: &Program) -> Vec<String> {
    vec!["install".into(), name_of(program)]
}

/// The same for a removal.
#[must_use]
pub fn remove(program: &Program) -> Vec<String> {
    for_all(program, vec!["uninstall".into(), program.id.clone()])
}

fn for_all(program: &Program, mut args: Vec<String>) -> Vec<String> {
    if program.is_for_all {
        args.push("--global".into());
    }
    args
}

/// Has it do something with what is called `name`.
pub async fn does(args: Vec<String>, heard: Hears<'_>, name: &str) -> Came<(Outcome, Ended)> {
    let ended = terminal::does("scoop", args, heard).await?;
    Ok((outcome_of_scoop(&ended, name), ended))
}

/// Why `scoop status` can have missed newer versions, if it can.
fn doubt_of(Ended { lines, .. }: &Ended) -> String {
    if lines.iter().any(|line| line == "Scoop is up to date.") {
        return String::new();
    }
    // Without the internet or Git it says neither, and goes by the lists that it has.
    if lines
        .iter()
        .any(|line| line.starts_with("WARN ") && line.contains("out of date"))
    {
        say!("Scoop's lists of programs are old, so newer versions can be missing")
    } else {
        say!("Scoop couldn't look for new lists of programs, so newer versions can be missing")
    }
}

/// What went wrong in `scoop status`, if anything did.
fn trouble_of(Ended { lines, code }: &Ended) -> String {
    let what = error_in(lines).or_else(|| (*code != 0).then(|| last_of(lines)));
    what.map(|what| say!("{name}: {what}", name = Manager::Scoop.title(), what = what))
        .unwrap_or_default()
}

/// What `scoop export` writes: what Scoop has on this PC, and the buckets that it is from. It is JSON, which is all that Scoop
/// has for other programs. What nobody knows is `null`, such as the version of a program whose installation failed.
pub async fn exported() -> Came<Json> {
    let Ended { lines, .. } = asks("scoop", vec!["export".into()]).await?;
    // Its first line and its last one begin with a brace. What Scoop warns of can stand before them and after.
    let begin = lines.iter().position(|line| line.starts_with('{'));
    let end = lines.iter().rposition(|line| line.starts_with(['{', '}']));
    let whole = begin.zip(end).and_then(|(begin, end)| lines.get(begin..=end));
    let json = whole.and_then(|whole| serde_json::from_str(&whole.join("\n")).ok());
    json.ok_or_else(|| {
        // An old one wrote a list for people. One that breaks off writes why below the beginning of its JSON.
        let is_json = |line: &String| line.trim_start_matches(is_space).starts_with(['"', '{', '}', '[', ']']);
        let words: Vec<String> = lines.into_iter().filter(|line| !is_json(line)).collect();
        let reason = last_of(&words);
        Fault::Said(say!("Scoop doesn't say what it has: {reason}", reason = reason)).into()
    })
}

/// The name with the bucket. Some programs come from an address instead, which `scoop install` takes by itself.
fn name_of(program: &Program) -> String {
    if is_name(&program.source) {
        format!("{}/{}", program.source, program.id)
    } else {
        program.id.clone()
    }
}

/// Whether this can be the name of a program or a bucket. Scoop is a script, and gets nothing else from here.
#[must_use]
pub fn is_name(text: &str) -> bool {
    text.starts_with(is_word)
        && text
            .chars()
            .all(|letter| is_word(letter) || matches!(letter, '.' | '+' | '-'))
}

fn program_from(name: &str, version: &str, source: &str) -> Program {
    Program::new(Manager::Scoop, name, name, version, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_person_types_is_no_pattern_and_no_option() {
        for (words, pattern) in [
            ("7zip", "7zip"),
            ("  visual   studio ", "visual.*studio"),
            ("-h", "h"),
            (" - --global x", "global.*x"),
            ("c++ .net", "c\\+\\+.*\\.net"),
            ("a|b(c)*$^", "abc"),
            ("größe 微信 ٣", "größe.*微信.*٣"),
            ("(*)", ""),
            (" \u{feff}-", ""),
        ] {
            assert_eq!(pattern_of(words), pattern, "{words}");
        }
    }

    #[test]
    fn a_name_has_nothing_in_it_that_a_script_could_take_for_something_else() {
        for name in ["7zip", "nodejs-lts", "a_b.c+d"] {
            assert!(is_name(name), "{name}");
        }
        for other in ["", "-h", "a b", "a;b", "https://x", "ü", ".a"] {
            assert!(!is_name(other), "{other}");
        }
    }
}
