//! What is wrong with a folder among the plugins that can't be used, in words for who wrote it.

use crate::components::settings::custom_menu;
use crate::kit::prelude::*;
use crate::t;
use glint_core::plugins::{LARGEST_PROGRAM, LONGEST_MANIFEST, NotRead, Unsigned};
use glint_model::custom::{LONGEST_LABEL, Problem as InCommand};
use glint_model::format::format_size;
use glint_model::plugins::permission::LONGEST_REASON;
use glint_model::plugins::{Fault, LONGEST_KEYWORD, MANIFEST, MOST_NAMES, Part, Problem};

/// Why the folder is no plugin.
pub(crate) fn words(why: &NotRead) -> SharedString {
    match why {
        NotRead::NoManifest => t!("There is no {file} in this folder", file = MANIFEST),
        NotRead::TooLong => t!(
            "Its {file} is over {size}",
            file = MANIFEST,
            size = format_size(LONGEST_MANIFEST)
        ),
        NotRead::NotUtf8 => t!("Its {file} isn't saved as UTF-8", file = MANIFEST),
        NotRead::Unreadable(reason) => t!("Couldn't read its {file}: {reason}", file = MANIFEST, reason = reason),
        // For translators: {reason} is in English, and says what isn't as JSON has it, and in which line.
        NotRead::Fault(Fault::Json(reason)) => t!("Its {file} is wrong: {reason}", file = MANIFEST, reason = reason),
        NotRead::Fault(Fault::NeedsGlint(version)) => t!("It needs Glint {version} or later", version = version),
        NotRead::Fault(Fault::NotAVersion { key, written }) => t!(
            "“{key}”: “{written}” isn't a version. Write three numbers, such as 1.0.0.",
            key = key,
            written = written
        ),
        NotRead::Fault(Fault::NotCode(written)) => t!(
            "“main”: “{written}” isn't a file with code in the plugin's folder. Its name ends in .js, .mjs or .ts.",
            written = written
        ),
        NotRead::Fault(Fault::NotAProgram(written)) => t!(
            "“native”: “{written}” isn't a program in the plugin's folder. Its name ends in .exe.",
            written = written
        ),
        NotRead::Fault(Fault::NotSigned) => t!("“native” needs “sig”, the signature of its program"),
        NotRead::Unsigned(why) => unsigned(why),
        // For translators: {key} is a word of the file, such as “commands”.
        NotRead::Fault(Fault::TooMany(part)) => {
            t!(
                "“{key}” has {count} entries at most",
                key = part.key(),
                count = part.most()
            )
        }
        NotRead::Fault(Fault::In { part, number, problem }) => t!(
            "Entry {number} of “{key}”: {problem}",
            number = number,
            key = part.key(),
            problem = words_of_part(*part, problem)
        ),
    }
}

/// Why the program that is the plugin's code doesn't run.
fn unsigned(why: &Unsigned) -> SharedString {
    match why {
        Unsigned::NoKey => t!("Its code is a program, and this build of Glint can't check who made one"),
        Unsigned::Missing => t!("Its program isn't in its folder"),
        Unsigned::TooLarge => t!("Its program is over {size}", size = format_size(LARGEST_PROGRAM)),
        Unsigned::Unreadable(reason) => t!("Couldn't read its program: {reason}", reason = reason),
        Unsigned::DoesNotHold => t!("Its code is a program that Glint's makers didn't sign, so it doesn't run"),
        Unsigned::ForAnother => {
            t!("Its program was signed as something else: another plugin, or another version of this one")
        }
    }
}

/// What is wrong in this `part`.
fn words_of_part(part: Part, problem: &Problem) -> SharedString {
    match problem {
        // What is said of a command's name names the command.
        Problem::Command(InCommand::EmptyLabel) if part != Part::Command => t!("Give it a name"),
        Problem::Command(InCommand::LongLabel) if part != Part::Command => {
            t!("Its name is {count} characters at most", count = LONGEST_LABEL)
        }
        Problem::Command(InCommand::DuplicateLabel) if part != Part::Command => t!("Another one is called that"),
        Problem::Command(problem) => custom_menu::words(problem),
        Problem::NotOneWay => t!("Give it either “run”, a line that starts a program, or “call”, a function"),
        Problem::NoCode => t!("“call” needs the plugin to have code: name its file as “main”"),
        Problem::NotAFunction(written) => t!("“{written}” can't be the name of a function", written = written),
        Problem::NoTypes => t!("Say in “types” which files it is for"),
        Problem::TypesOfFolders => t!("“types” are for files, and “kinds” says that it is for folders"),
        Problem::NotAName(written) => t!("“within”: nothing can be called “{written}”", written = written),
        Problem::TooManyNames => t!("“within” has {count} names at most", count = MOST_NAMES),
        Problem::NoCount => t!("“atLeast” is more than “atMost”"),
        Problem::NotAKeyword(written) => t!(
            "“{written}” can't be a keyword. Write up to {count} small letters and digits.",
            written = written,
            count = LONGEST_KEYWORD
        ),
        Problem::NoKeyword => {
            t!("Give it a “keyword”: a plugin that reaches servers doesn't get all that is typed in the palette")
        }
        Problem::NotOnePermission => t!("Ask for one thing in each entry: “read”, “write”, “plan”, “reach” or “run”"),
        Problem::UnknownPermission(written) => t!("Glint has no “{written}” to give", written = written),
        Problem::NoReason => t!("Say in “why” what the plugin needs it for"),
        Problem::LongReason => t!("“why” has {count} characters at most", count = LONGEST_REASON),
        Problem::Hidden(hidden) => custom_menu::words(&InCommand::HiddenCharacter(*hidden)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use glint_model::plugins::Version;

    #[test]
    fn every_reason_a_folder_is_no_plugin_is_said() {
        let _guard = testing::lock();
        testing::set_rtl(false);
        for (why, said) in [
            (NotRead::NoManifest, "There is no plugin.json in this folder"),
            (NotRead::TooLong, "Its plugin.json is over 256 KB"),
            (NotRead::NotUtf8, "Its plugin.json isn't saved as UTF-8"),
            (
                NotRead::Unreadable("Access is denied.".into()),
                "Couldn't read its plugin.json: Access is denied.",
            ),
            (
                NotRead::Fault(Fault::Json("trailing comma at line 3 column 1".into())),
                "Its plugin.json is wrong: trailing comma at line 3 column 1",
            ),
            (
                NotRead::Fault(Fault::NeedsGlint(Version::read("1.2.0").unwrap())),
                "It needs Glint 1.2.0 or later",
            ),
            (
                NotRead::Fault(Fault::NotAVersion {
                    key: "version",
                    written: "new".into(),
                }),
                "“version”: “new” isn't a version. Write three numbers, such as 1.0.0.",
            ),
            (
                NotRead::Fault(Fault::NotCode("../main.js".into())),
                "“main”: “../main.js” isn't a file with code in the plugin's folder. Its name ends in .js, .mjs or .ts.",
            ),
            (
                NotRead::Fault(Fault::NotAProgram("../studio.exe".into())),
                "“native”: “../studio.exe” isn't a program in the plugin's folder. Its name ends in .exe.",
            ),
            (
                NotRead::Fault(Fault::NotSigned),
                "“native” needs “sig”, the signature of its program",
            ),
            (
                NotRead::Unsigned(Unsigned::NoKey),
                "Its code is a program, and this build of Glint can't check who made one",
            ),
            (NotRead::Unsigned(Unsigned::Missing), "Its program isn't in its folder"),
            (NotRead::Unsigned(Unsigned::TooLarge), "Its program is over 32 MB"),
            (
                NotRead::Unsigned(Unsigned::Unreadable("Access is denied.".into())),
                "Couldn't read its program: Access is denied.",
            ),
            (
                NotRead::Unsigned(Unsigned::DoesNotHold),
                "Its code is a program that Glint's makers didn't sign, so it doesn't run",
            ),
            (
                NotRead::Unsigned(Unsigned::ForAnother),
                "Its program was signed as something else: another plugin, or another version of this one",
            ),
            (
                NotRead::Fault(Fault::TooMany(Part::Command)),
                "“commands” has 50 entries at most",
            ),
            (
                NotRead::Fault(Fault::TooMany(Part::Permission)),
                "“may” has 20 entries at most",
            ),
            (
                NotRead::Fault(Fault::In {
                    part: Part::Search,
                    number: 2,
                    problem: Problem::NoCode,
                }),
                "Entry 2 of “search”: “call” needs the plugin to have code: name its file as “main”",
            ),
        ] {
            assert_eq!(words(&why).as_ref(), said);
        }
    }

    #[test]
    fn what_is_wrong_in_an_entry_is_said() {
        let _guard = testing::lock();
        testing::set_rtl(false);
        for (part, problem, said) in [
            (
                Part::Command,
                Problem::NotOneWay,
                "Give it either “run”, a line that starts a program, or “call”, a function",
            ),
            (
                Part::Column,
                Problem::NotAFunction("a b".into()),
                "“a b” can't be the name of a function",
            ),
            (Part::Preview, Problem::NoTypes, "Say in “types” which files it is for"),
            (
                Part::Command,
                Problem::TypesOfFolders,
                "“types” are for files, and “kinds” says that it is for folders",
            ),
            (
                Part::Command,
                Problem::NotAName("a/b".into()),
                "“within”: nothing can be called “a/b”",
            ),
            (Part::Command, Problem::TooManyNames, "“within” has 10 names at most"),
            (Part::Command, Problem::NoCount, "“atLeast” is more than “atMost”"),
            (
                Part::Search,
                Problem::NotAKeyword("Two words".into()),
                "“Two words” can't be a keyword. Write up to 20 small letters and digits.",
            ),
            (
                Part::Permission,
                Problem::NotOnePermission,
                "Ask for one thing in each entry: “read”, “write”, “plan”, “reach” or “run”",
            ),
            (
                Part::Permission,
                Problem::UnknownPermission("fly".into()),
                "Glint has no “fly” to give",
            ),
            (
                Part::Permission,
                Problem::NoReason,
                "Say in “why” what the plugin needs it for",
            ),
            (
                Part::Permission,
                Problem::LongReason,
                "“why” has 100 characters at most",
            ),
            (
                Part::Permission,
                Problem::Hidden('\u{202E}'),
                "Take out the character U+202E: it can't be seen, or turns the text around",
            ),
        ] {
            assert_eq!(words_of_part(part, &problem).as_ref(), said);
        }
    }

    /// What is said of the name of a command names the command, which nothing else is.
    #[test]
    fn what_is_wrong_with_a_name_is_said_of_what_has_it() {
        let _guard = testing::lock();
        testing::set_rtl(false);
        for (problem, of_command, of_place) in [
            (InCommand::EmptyLabel, "Give the command a name", "Give it a name"),
            (
                InCommand::LongLabel,
                "A command's name is 80 characters at most",
                "Its name is 80 characters at most",
            ),
            (
                InCommand::DuplicateLabel,
                "Another command is called that",
                "Another one is called that",
            ),
        ] {
            let problem = Problem::Command(problem);
            assert_eq!(words_of_part(Part::Command, &problem).as_ref(), of_command);
            assert_eq!(words_of_part(Part::Place, &problem).as_ref(), of_place);
        }
    }

    #[test]
    fn what_is_wrong_in_the_line_of_a_command_is_said() {
        let _guard = testing::lock();
        testing::set_rtl(false);
        for (problem, said) in [
            (
                InCommand::HiddenCharacter('\u{202E}'),
                "Take out the character U+202E: it can't be seen, or turns the text around",
            ),
            (
                InCommand::WideGap,
                "Take out the long row of spaces: what comes after it is easy to miss",
            ),
            (InCommand::LongLine, "A command line has 2,000 characters at most"),
            (
                InCommand::Unread("{plugin}/.git/a.exe".into()),
                "Glint doesn't check “{plugin}/.git/a.exe” before each run. Use an ordinary file in the plugin's folder instead.",
            ),
            (
                InCommand::NotAnExtension("tar.gz".into()),
                "“tar.gz” isn't an extension. Write what comes after the last dot of a name, such as png.",
            ),
        ] {
            assert_eq!(words_of_part(Part::Command, &Problem::Command(problem)).as_ref(), said);
        }
    }
}
