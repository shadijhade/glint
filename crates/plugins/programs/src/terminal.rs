//! Runs winget and Scoop. Both write for a person at a terminal: lines, and bars that they draw over and over again.

use crate::program::{Came, Wrong};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::programs::program;

/// What a program wrote until it ended, and how it did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ended {
    /// Its lines, without the bars that it drew.
    pub lines: Vec<String>,
    /// The code that it ended with. Windows' codes have 32 bits.
    pub code: u32,
}

/// What hears each line as it comes.
pub type Hears<'a> = &'a dyn Fn(&str) -> Done;

/// Runs a program that only says something, to its end, however it ends: what it wrote says why.
pub async fn asks(name: &str, args: Vec<String>) -> Came<Ended> {
    runs(name, args, None).await
}

/// The same for one that does something. It isn't cut off when the page is closed.
pub async fn does(name: &str, args: Vec<String>, heard: Hears<'_>) -> Came<Ended> {
    runs(name, args, Some(heard)).await
}

async fn runs(name: &str, args: Vec<String>, heard: Option<Hears<'_>>) -> Came<Ended> {
    let mut lines = Vec::new();
    let begun = program(name, args);
    let begun = if heard.is_some() { begun.to_end() } else { begun };
    let reads = async {
        let mut running = begun.start().await?;
        while let Some(written) = running.line().await? {
            let line = uncolored(&written);
            let line = line.trim_end_matches(is_space);
            if is_drawn(line) {
                continue;
            }
            lines.push(line.to_owned());
            if let Some(heard) = heard.filter(|_| !line.is_empty()) {
                heard(line)?;
            }
        }
        Ok(())
    };
    match reads.await {
        Ok(()) => Ok(Ended { lines, code: 0 }),
        Err(Fault::Exited(exited)) => {
            let errors = trimmed(&exited.errors);
            if !errors.is_empty() {
                let errors = errors.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line));
                lines.extend(errors.map(str::to_owned));
            }
            // Those of failures are negative in some places, and large in others.
            let [a, b, c, d, ..] = exited.code.to_le_bytes();
            Ok(Ended {
                lines,
                code: u32::from_le_bytes([a, b, c, d]),
            })
        }
        // Glint has no other fault for this: it is one that says so.
        Err(Fault::Said(why)) => Err(Wrong::NotStarted(why)),
        Err(fault) => Err(Wrong::Here(fault)),
    }
}

/// Whether a line is a bar or a spinner, which the next one is drawn over: `-`, or `██▒▒ 12 MB / 60 MB`.
fn is_drawn(line: &str) -> bool {
    let is_bar = |letter: char| matches!(letter, '█' | '▓' | '▒' | '░');
    line.contains(is_bar) || matches!(trimmed(line), "-" | "\\" | "|" | "/")
}

/// A line without what changes the color of what follows. PowerShell writes that, too, where nobody sees colors.
fn uncolored(line: &str) -> String {
    const BEGIN: &str = "\u{1b}[";
    let mut parts = line.split(BEGIN);
    let mut plain = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let rest = part.trim_start_matches(|letter: char| letter.is_ascii_digit() || letter == ';');
        match rest.strip_prefix('m') {
            Some(rest) => plain.push_str(rest),
            // It is something else.
            None => plain.extend([BEGIN, part]),
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_drawn_over_is_no_line() {
        for drawn in ["-", "  \\", "|", " / ", "██▒▒ 12 MB / 60 MB", "  ░"] {
            assert!(is_drawn(drawn), "{drawn}");
        }
        for line in ["", "--", "- a", "a / b", "12 MB"] {
            assert!(!is_drawn(line), "{line}");
        }
    }

    #[test]
    fn colors_are_left_out_and_nothing_else() {
        for (line, plain) in [
            ("\u{1b}[32;1mName\u{1b}[0m x", "Name x"),
            ("\u{1b}[m", ""),
            ("a\u{1b}[2Kb", "a\u{1b}[2Kb"),
            ("\u{1b}[\u{1b}[1ma", "\u{1b}[a"),
            ("plain", "plain"),
        ] {
            assert_eq!(uncolored(line), plain);
        }
    }
}
