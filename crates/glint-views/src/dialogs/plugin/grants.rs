//! What a plugin may do, in words for the person who is asked.

use crate::kit::prelude::*;
use crate::t;
use glint_model::plugins::permission::{Grant, Reach, Read, Write};

/// What `grant` lets a plugin do.
pub(super) fn words(grant: &Grant) -> SharedString {
    match grant {
        Grant::Read(Read::Chosen) => t!("Read the files and folders you choose it for"),
        Grant::Read(Read::Beside) => t!("Read the files beside those you choose it for, and in the folders there"),
        Grant::Read(Read::Shown) => t!("Read the files in the folders you open"),
        Grant::Read(Read::Picked) => t!("Read the files and folders you pick for it"),
        Grant::Read(Read::At(place)) => t!("Read {place}", place = in_order(place)),
        Grant::Write(Write::Beside) => t!("Put new files beside what you choose it for, or into it"),
        Grant::Write(Write::Chosen) => t!("Change the files you choose it for"),
        Grant::Write(Write::Picked) => t!("Change the files and folders you pick for it"),
        Grant::Plan => t!("Suggest what to move, rename or recycle. Glint does it only once you agree"),
        Grant::Reach(Reach::Host(host)) => t!("Exchange data with {host}", host = isolate(host.clone())),
        Grant::Reach(Reach::Added) => t!("Exchange data with the servers you let it reach"),
        Grant::Reach(Reach::Nearby) => t!("Exchange data with devices in your network"),
        Grant::Looks => t!("Change how Glint looks, and save themes"),
        Grant::Agents => t!(
            "Let your own agent, such as Claude Code, work on its pages. The agent uses your account and gets only what the \
             plugin offers. The plugin reads what the agent answers"
        ),
        Grant::Run(program) => t!("Start {program}", program = isolate(program.clone())),
    }
}

/// The sign that stands before it.
pub(super) fn sign(grant: &Grant) -> IconName {
    match grant {
        Grant::Read(_) => IconName::Eye,
        Grant::Write(_) => IconName::FilePen,
        Grant::Plan => IconName::ListChecks,
        Grant::Reach(_) => IconName::Globe,
        Grant::Looks => IconName::Palette,
        Grant::Agents => IconName::Bot,
        Grant::Run(_) => IconName::Terminal,
    }
}

/// `line`, a path or what is run, as it is drawn: its names and words in the order they have. Two that are read from the
/// right would change places over the `/` between them, so a folder would look like the file.
pub(super) fn in_order(line: &str) -> String {
    if line.is_ascii() {
        return line.to_owned();
    }
    // The first mark keeps a line that begins with such a letter from being set from the right.
    let mut drawn = String::from('\u{200E}');
    for c in line.chars() {
        if matches!(c, '/' | '\\' | ' ' | '"' | '&' | '|' | '<' | '>') {
            drawn.extend(['\u{200E}', c, '\u{200E}']);
        } else {
            drawn.push(c);
        }
    }
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two names of a script that is read from the right would change places over the `/` between them.
    #[test]
    fn a_line_is_drawn_in_the_order_it_runs_in() {
        assert_eq!(in_order("{plugin}/half.ps1 {paths}"), "{plugin}/half.ps1 {paths}");
        assert_eq!(
            in_order("{plugin}/\u{5D0}\\\u{5D1}.exe -q"),
            "\u{200E}{plugin}\u{200E}/\u{200E}\u{5D0}\u{200E}\\\u{200E}\u{5D1}.exe\u{200E} \u{200E}-q"
        );
    }
}
