//! What came of a step, in plain words. winget says it with a code, and Scoop with a sentence.

use crate::program::Outcome;
use crate::terminal::Ended;
use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::words::say;
use glint_plugin::{say, sentence};

/// What winget's codes mean, those of <https://learn.microsoft.com/windows/package-manager/winget/returnCodes>.
const REASONS: [(u32, &str); 49] = [
    (
        0x8007_04c7,
        sentence!("Windows asked for permission, and the answer was no"),
    ),
    (
        0x8a15_0002,
        sentence!("This winget is too old. Update “App Installer” in the Microsoft Store"),
    ),
    (0x8a15_0005, sentence!("It was stopped")),
    (
        0x8a15_0008,
        sentence!("It couldn't be downloaded. Look at your connection, then try again"),
    ),
    (0x8a15_0010, sentence!("It has nothing for this PC")),
    (
        0x8a15_0011,
        sentence!(
            "What was downloaded isn't what its publisher announced, so it wasn't opened. Try again in a few days"
        ),
    ),
    (0x8a15_0014, sentence!("winget doesn't know it any more")),
    (
        0x8a15_0016,
        sentence!(
            "winget knows more than one program by this name. Do it in Windows' settings, under “Installed apps”"
        ),
    ),
    (
        0x8a15_0019,
        sentence!("It takes an administrator. Do it in a terminal that runs as one"),
    ),
    (
        0x8a15_001b,
        sentence!("This PC allows no programs from the Microsoft Store"),
    ),
    (
        0x8a15_001c,
        sentence!("This PC allows no programs from the Microsoft Store"),
    ),
    (0x8a15_001e, sentence!("The Microsoft Store couldn't install it")),
    (0x8a15_002b, sentence!("Nothing newer fits this PC")),
    (0x8a15_002d, sentence!("Windows' check for harmful files refused it")),
    (0x8a15_002e, sentence!("The download was cut off. Try again")),
    (
        0x8a15_002f,
        sentence!("It doesn't say how it is removed. Do it in Windows' settings, under “Installed apps”"),
    ),
    (
        0x8a15_003a,
        sentence!("This PC doesn't allow it. Ask whoever looks after it"),
    ),
    (0x8a15_0041, sentence!("It has terms that you have to agree to first")),
    (
        0x8a15_0045,
        sentence!("winget can't reach its sources. Look at your connection, then try again"),
    ),
    (
        0x8a15_004b,
        sentence!("winget can't reach its sources. Look at your connection, then try again"),
    ),
    (0x8a15_004f, sentence!("What there is isn't newer than what is here")),
    (0x8a15_0050, sentence!("Nobody knows which version is here")),
    (0x8a15_0052, sentence!("Its files couldn't be put in their place")),
    (
        0x8a15_0056,
        sentence!("It can't be installed by an administrator. Start Glint as you are, then try again"),
    ),
    (
        0x8a15_0057,
        sentence!("Its files couldn't be removed. Close what uses them, then try again"),
    ),
    (0x8a15_0060, sentence!("Windows' check for harmful files refused it")),
    (0x8a15_0061, sentence!("It is installed already")),
    (
        0x8a15_0068,
        sentence!("winget was told to keep this version. In a terminal, “winget pin remove” ends that"),
    ),
    (0x8a15_006d, sentence!("The Microsoft Store is busy. Try again later")),
    (0x8a15_0086, sentence!("The download was empty. Try again later")),
    (
        0x8a15_008e,
        sentence!("The new version installs in another way. Remove the old one first, then install the new one"),
    ),
    (0x8a15_0101, sentence!("It is running. Close it, then try again")),
    (
        0x8a15_0102,
        sentence!("Another installation is under way. Try again when that is done"),
    ),
    (
        0x8a15_0103,
        sentence!("One of its files is in use. Close what uses it, then try again"),
    ),
    (0x8a15_0104, sentence!("It needs another program that isn't here")),
    (0x8a15_0105, sentence!("The disk is full")),
    (
        0x8a15_0106,
        sentence!("There isn't enough memory. Close a few programs, then try again"),
    ),
    (
        0x8a15_0107,
        sentence!("Its installer needs the internet. Look at your connection, then try again"),
    ),
    (0x8a15_0109, sentence!("Restart Windows to finish it")),
    (0x8a15_010a, sentence!("Restart Windows first, then try again")),
    (0x8a15_010b, sentence!("Windows restarts to finish it")),
    (0x8a15_010c, sentence!("It was cancelled")),
    (0x8a15_010d, sentence!("Another version of it is here already")),
    (0x8a15_010e, sentence!("A newer version of it is here already")),
    (
        0x8a15_010f,
        sentence!("This PC doesn't allow it. Ask whoever looks after it"),
    ),
    (0x8a15_0110, sentence!("Something that it needs couldn't be installed")),
    (
        0x8a15_0111,
        sentence!("Another program uses it. Close that, then try again"),
    ),
    (0x8a15_0113, sentence!("It doesn't run on this Windows")),
    (
        0x8a15_0114,
        sentence!("It can't be updated. Remove it first, then install it anew"),
    ),
];

const TERMS: u32 = 0x8a15_0041;

/// With these, all is done but for a restart.
const DONE: [u32; 3] = [0, 0x8a15_0109, 0x8a15_010b];

/// What the code of an installer itself means, which stands at the end of a line of winget's: Windows' own numbers.
const INSTALLERS: [(u32, &str); 8] = [
    (
        5,
        sentence!("It takes an administrator. Do it in a terminal that runs as one"),
    ),
    (112, sentence!("The disk is full")),
    (
        740,
        sentence!("It takes an administrator. Do it in a terminal that runs as one"),
    ),
    (1223, sentence!("Windows asked for permission, and the answer was no")),
    (1602, sentence!("It was cancelled")),
    (
        1618,
        sentence!("Another installation is under way. Try again when that is done"),
    ),
    (1625, sentence!("This PC doesn't allow it. Ask whoever looks after it")),
    (1638, sentence!("Another version of it is here already")),
];

fn meaning(code: u32, of: &[(u32, &'static str)]) -> Option<String> {
    of.iter().find(|(own, _)| *own == code).map(|(_, reason)| say(reason))
}

/// What came of what winget did.
#[must_use]
pub fn outcome_of_winget(Ended { lines, code }: &Ended) -> Outcome {
    let is_done = DONE.contains(code);
    let reason = meaning(*code, &REASONS);
    if is_done || reason.is_some() {
        return Outcome {
            is_done,
            text: reason.unwrap_or_default(),
            has_terms: *code == TERMS,
        };
    }
    let text = match lines.iter().rev().find_map(|line| code_at_end(line)) {
        Some(own) => {
            let known = own.parse().ok().and_then(|code| meaning(code, &INSTALLERS));
            known.unwrap_or_else(|| say!("Its own installer failed, with the code {code}", code = own))
        }
        None => last_of(lines),
    };
    Outcome {
        text,
        ..Outcome::default()
    }
}

/// The number at the end of a line that has a colon before it.
fn code_at_end(line: &str) -> Option<&str> {
    let before = line.trim_end_matches(|sign: char| sign.is_ascii_digit());
    let code = line.strip_prefix(before).filter(|code| !code.is_empty())?;
    before.trim_end_matches(is_space).ends_with([':', '：']).then_some(code)
}

/// A sign of a failure in what Scoop writes: one of these words, in capitals or not where that is said.
struct Sign(&'static [&'static str], bool);

/// What Scoop writes when something fails, and what that means.
const FAILURES: [(Sign, &str); 9] = [
    (
        Sign(&["still running"], false),
        sentence!("It is running. Close it, then try again"),
    ),
    (
        Sign(&["may be in use", "Folder in use", "Access denied"], false),
        sentence!("One of its files is in use. Close what uses it, then try again"),
    ),
    (
        Sign(&["admin rights"], false),
        sentence!("It was installed for all users, so it takes an administrator. Do it in a terminal that runs as one"),
    ),
    (
        Sign(&["hash check failed"], true),
        sentence!(
            "What was downloaded isn't what its publisher announced, so it wasn't opened. Try again in a few days"
        ),
    ),
    (
        Sign(&["download failed", "failed to clone"], true),
        sentence!("It couldn't be downloaded. Look at your connection, then try again"),
    ),
    (
        Sign(&["No manifest available", "Couldn't find manifest"], false),
        sentence!("Scoop doesn't know it any more"),
    ),
    (
        Sign(&["doesn't support current architecture"], false),
        sentence!("It has nothing for this PC"),
    ),
    (
        Sign(&["scoop install git"], false),
        sentence!("Scoop needs Git for that. Install Git with it first"),
    ),
    (
        Sign(&["isn't installed"], false),
        sentence!("It isn't installed any more"),
    ),
];

impl Sign {
    fn is_in(&self, line: &str) -> bool {
        let Self(words, in_any_case) = self;
        if *in_any_case {
            let line = line.to_lowercase();
            return words.iter().any(|word| line.contains(word));
        }
        words.iter().any(|word| line.contains(word))
    }
}

/// What Scoop writes once it is done with something. It ends with the code 0 after most failures, too, and has such a line for
/// each program that comes along with another.
const SUCCESS: [&str; 5] = [
    "was installed successfully",
    "was uninstalled",
    "is already installed",
    "was added successfully",
    "was updated successfully",
];

/// What came of what Scoop did with the program or the bucket that is called `name`.
#[must_use]
pub fn outcome_of_scoop(Ended { lines, code }: &Ended, name: &str) -> Outcome {
    let is_success = |line: &String| {
        let mut words = line.split(|sign| is_space(sign) || sign == '\'');
        SUCCESS.iter().any(|success| line.contains(success)) && words.any(|word| word == name)
    };
    // The notes of a program follow, and they can speak of anything: “This application requires admin rights”.
    if *code == 0 && lines.iter().any(is_success) {
        return Outcome {
            is_done: true,
            ..Outcome::default()
        };
    }
    let failure = |line: &String| {
        FAILURES
            .iter()
            .find(|(sign, _)| sign.is_in(line))
            .map(|(_, reason)| say(reason))
    };
    let failed = lines.iter().find_map(failure);
    Outcome {
        text: failed.or_else(|| error_in(lines)).unwrap_or_else(|| last_of(lines)),
        ..Outcome::default()
    }
}

/// What Scoop calls an error first, if it does.
#[must_use]
pub fn error_in(lines: &[String]) -> Option<String> {
    lines
        .iter()
        .find_map(|line| line.strip_prefix("ERROR "))
        .map(str::to_owned)
}

/// What a program wrote last, which says why it ended when nothing else does.
#[must_use]
pub fn last_of(lines: &[String]) -> String {
    let last = lines
        .iter()
        .rev()
        .map(|line| trimmed(line))
        .find(|line| !line.is_empty());
    last.map_or_else(|| say!("It didn't say why"), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ended(code: u32, lines: &[&str]) -> Ended {
        Ended {
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            code,
        }
    }

    #[test]
    fn a_code_of_winget_s_becomes_a_reason_that_says_what_to_do() {
        let text = |code| outcome_of_winget(&ended(code, &["What winget wrote last", ""])).text;
        assert_eq!(text(0x8a15_0101), "It is running. Close it, then try again");
        assert_eq!(text(0x8a15_0105), "The disk is full");
        // For one that isn't known here, winget has words in the language of Windows.
        assert_eq!(text(0x8a15_ffff), "What winget wrote last");
        assert!(outcome_of_winget(&ended(TERMS, &[])).has_terms);
    }

    #[test]
    fn what_is_done_is_done_though_windows_still_has_to_be_restarted() {
        let restart = outcome_of_winget(&ended(0x8a15_0109, &[]));
        assert_eq!(
            (restart.is_done, restart.text.as_str()),
            (true, "Restart Windows to finish it")
        );
        assert!(outcome_of_winget(&ended(0, &["Nonsense: 5"])).is_done);
        for code in [0x8a15_ffff, 0x8a15_0101, 1] {
            assert!(!outcome_of_winget(&ended(code, &["Installer failed with exit code: 0"])).is_done);
        }
    }

    #[test]
    fn the_code_of_an_installer_says_more_than_that_of_winget() {
        for (line, text) in [
            (
                "Installer failed with exit code: 1618",
                "Another installation is under way. Try again when that is done",
            ),
            ("安装程序失败，退出代码为：1602", "It was cancelled"),
            (
                "Installer failed with exit code: 77",
                "Its own installer failed, with the code 77",
            ),
            (
                "Installer failed with exit code: 99999999999999999999",
                "Its own installer failed, with the code 99999999999999999999",
            ),
            ("It took 77", "It took 77"),
        ] {
            assert_eq!(outcome_of_winget(&ended(0x8a15_0006, &[line, ""])).text, text);
        }
        let log = [
            "Installer failed with exit code: 1602",
            "The log is at: C:\\Logs\\a.log",
        ];
        assert_eq!(outcome_of_winget(&ended(0x8a15_0006, &log)).text, "It was cancelled");
    }

    #[test]
    fn scoop_fails_with_the_code_0_so_what_it_writes_counts() {
        let outcome = |lines: &[&str]| {
            let outcome = outcome_of_scoop(&ended(0, lines), "a");
            (outcome.is_done, outcome.text)
        };
        let done = (true, String::new());
        assert_eq!(
            outcome(&[
                "'a' (1.0) was installed successfully!",
                "Notes",
                "It requires admin rights"
            ]),
            done
        );
        assert_eq!(
            outcome(&["WARN  The latest version of 'a' (1.0) is already installed."]),
            done
        );
        for (lines, text) in [
            (
                &["ERROR Couldn't remove '~\\scoop\\apps\\a\\1.0'; it may be in use."][..],
                "One of its files is in use. Close what uses it, then try again",
            ),
            (
                &[
                    "Uninstalling 'a' (1.0).",
                    "ERROR Exit code was 3!",
                    "Uninstallation aborted.",
                ],
                "Exit code was 3!",
            ),
            (
                &["Couldn't find manifest for 'b' from 'main' bucket"],
                "Scoop doesn't know it any more",
            ),
            (
                &["ERROR HASH Check failed!"],
                "What was downloaded isn't what its publisher announced, so it wasn't opened. Try again in a few days",
            ),
            // Another program that came along with it.
            (
                &["'lib' (1.0) was installed successfully!", "ERROR Exit code was 3!"],
                "Exit code was 3!",
            ),
            (&[], "It didn't say why"),
        ] {
            assert_eq!(outcome(lines), (false, text.to_owned()));
        }
        assert!(!outcome_of_scoop(&ended(1, &["'a' was uninstalled."]), "a").is_done);
    }
}
