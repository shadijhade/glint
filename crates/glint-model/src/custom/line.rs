//! How programs read the line they are started with. Most part it into words, as Microsoft's C runtime does. Command
//! Prompt and Windows Terminal have rules of their own as well: by them a folder named "R&D" or "a;b" ends one command
//! and starts another, unless it is written as they ask for.

use super::{Piece, Problem, as_written, pieces};
use std::ffi::{OsStr, OsString};
use std::iter::repeat_n;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::Path;

/// The words of `line`, parted by spaces and tabs outside quotes. A backslash before a quote makes it a quote of the
/// text, two quotes inside quoted text are one, and backslashes anywhere else are themselves. None when a quote is
/// never closed.
pub(crate) fn split(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' if !quoted => words.extend(word.take()),
            '\\' => {
                let mut backslashes = 1;
                while chars.next_if_eq(&'\\').is_some() {
                    backslashes += 1;
                }
                let word = word.get_or_insert_default();
                if chars.peek() == Some(&'"') {
                    // Two are one before a quote, and an odd one makes it a quote of the text.
                    word.extend(repeat_n('\\', backslashes / 2));
                    if backslashes % 2 == 1 {
                        word.extend(chars.next());
                    }
                } else {
                    word.extend(repeat_n('\\', backslashes));
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                if quoted && chars.next_if_eq(&'"').is_some() {
                    word.push('"');
                } else {
                    quoted = !quoted;
                }
            }
            c => word.get_or_insert_default().push(c),
        }
    }
    if quoted {
        return None;
    }
    words.extend(word);
    Some(words)
}

/// `words` on one line, quoted so that [`split`] gives them back.
pub(crate) fn join<'a>(words: impl IntoIterator<Item = &'a String>) -> String {
    let mut line = String::new();
    for word in words {
        if !line.is_empty() {
            line.push(' ');
        }
        let quoted = word.is_empty() || word.contains([' ', '\t']);
        if quoted {
            line.push('"');
        }
        let mut backslashes = 0;
        for c in word.chars() {
            if c == '"' {
                // Those before a quote are doubled, and one more makes it a quote of the text.
                line.extend(repeat_n('\\', backslashes + 1));
            }
            backslashes = if c == '\\' { backslashes + 1 } else { 0 };
            line.push(c);
        }
        if quoted {
            // So the closing quote isn't taken for one of the text.
            line.extend(repeat_n('\\', backslashes));
            line.push('"');
        }
    }
    line
}

/// Whether `program` is Command Prompt.
pub(super) fn is_prompt(program: &str) -> bool {
    is(program, "cmd")
}

/// Whether `program` is Windows Terminal.
pub(super) fn is_terminal(program: &str) -> bool {
    is(program, "wt") || is(program, "WindowsTerminal")
}

/// Whether the file of `program` is `name`, with `.exe` after it or not.
fn is(program: &str, name: &str) -> bool {
    let program = Path::new(program);
    program.file_stem().is_some_and(|stem| stem.eq_ignore_ascii_case(name))
        && program
            .extension()
            .is_none_or(|extension| extension.eq_ignore_ascii_case("exe"))
}

/// `line` parted where Command Prompt starts to read it as one typed at a prompt: after the first `/C`, `/K` or `/R`
/// that follows the program, wherever that is. All of it and nothing for any other program.
pub(super) fn split_at_switch(line: &str) -> (&str, &str) {
    let mut quoted = false;
    let program_ends = |c| {
        quoted ^= c == '"';
        !quoted && matches!(c, ' ' | '\t')
    };
    line.trim_start_matches([' ', '\t'])
        .split_once(program_ends)
        .filter(|(program, _)| is_prompt(program.trim_matches('"')))
        .and_then(|(_, args)| {
            let switch = args.as_bytes().windows(2).position(is_switch)?;
            line.split_at_checked(line.len() - args.len() + switch + 2)
        })
        .unwrap_or((line, ""))
}

/// Whether `arg` ends with the switch that [`split_at_switch`] parts a line after.
pub(super) fn ends_in_switch(arg: &str) -> bool {
    arg.as_bytes().last_chunk::<2>().is_some_and(|pair| is_switch(pair))
}

fn is_switch(pair: &[u8]) -> bool {
    matches!(pair, [b'/', b'C' | b'c' | b'K' | b'k' | b'R' | b'r'])
}

/// How Command Prompt reads the quotes of a line, as far as it has come. They alone keep a name with an `&` in it whole.
#[derive(Default)]
struct Quotes {
    /// Whether what comes next is in quotes.
    open: bool,
    /// How many `^` come right before it, outside quotes. After an odd number of them it is plain text, and a quote that
    /// is plain text opens and closes nothing.
    carets: usize,
    /// Whether a quote had any before it. Either side of a `|` is read once more with half of the `^` left: a quote that
    /// opened something may open nothing then, or the other way round, which turns every quote after it around.
    in_doubt: bool,
}

impl Quotes {
    fn read(&mut self, text: &str) {
        for c in text.chars() {
            if c == '"' {
                self.in_doubt |= self.carets > 0;
                self.open ^= self.carets.is_multiple_of(2);
            }
            self.carets = if c == '^' && !self.open { self.carets + 1 } else { 0 };
        }
    }

    /// Whether a name put here, in quotes, stays whole.
    fn keep_a_name(&self) -> bool {
        self.carets == 0 && !self.in_doubt
    }
}

/// Whether the names filled in in `template`, the line after the `/C`, stay whole.
///
/// # Errors
///
/// When a quote isn't closed, or a `^` keeps one from counting.
pub(super) fn check_prompt_line(template: &str) -> Result<(), Problem> {
    let mut quotes = Quotes::default();
    for piece in pieces(in_quotes(template).unwrap_or(template)) {
        match piece {
            Piece::Text(own) => quotes.read(own),
            Piece::Token(token) if !quotes.keep_a_name() => return Err(Problem::EscapedToken(token.to_owned())),
            Piece::Token(_) => {}
        }
    }
    if quotes.open { Err(Problem::OpenQuote) } else { Ok(()) }
}

/// What Command Prompt is started with after its `/C`: `template` as it is typed, with each of the `texts` of its
/// tokens in quotes. `delayed` is whether Command Prompt reads `!` in the line again, as `/V:ON` makes it.
pub(super) fn prompt_line<'a>(template: &str, texts: impl Fn(&str) -> Vec<&'a OsStr>, delayed: bool) -> OsString {
    let inside = in_quotes(template);
    let mut line = OsString::new();
    let mut quotes = Quotes::default();
    for piece in pieces(inside.unwrap_or(template)) {
        match piece {
            Piece::Text(own) => {
                line.push(own);
                quotes.read(own);
            }
            Piece::Token(token) => {
                let names: Vec<OsString> = texts(token).into_iter().map(|name| in_prompt(name, delayed)).collect();
                if names.is_empty() || !quotes.keep_a_name() {
                    line.push(as_written(token));
                    continue;
                }
                let quote = if quotes.open { "" } else { "\"" };
                line.push(quote);
                line.push(names.join(OsStr::new("\" \"")));
                line.push(quote);
            }
        }
    }
    // It takes the first quote and the last off a line that starts with one, after any spaces.
    if inside.is_some() || starts_with_quote(&line) {
        let mut whole = OsString::from("\"");
        whole.push(line);
        whole.push("\"");
        line = whole;
    }
    line
}

/// Whether the first thing in `line` that isn't a space or a tab is a quote: Command Prompt skips them and then takes
/// that quote and the last one off.
fn starts_with_quote(line: &OsStr) -> bool {
    line.as_encoded_bytes()
        .iter()
        .copied()
        .find(|byte| !matches!(*byte, b' ' | b'\t'))
        .is_some_and(|byte| byte == b'"')
}

/// What is in the quotes around all of `line`. None when it has none, or when the first two are around the program that
/// it starts.
fn in_quotes(line: &str) -> Option<&str> {
    let inside = line.strip_prefix('"')?.strip_suffix('"')?;
    let starts_a_program = inside
        .split_once('"')
        .is_some_and(|(_, after)| after.starts_with([' ', '\t', '&', '|', '<', '>']));
    (!starts_a_program).then_some(inside)
}

/// What keeps a name's `%` whole in Command Prompt: a `%` that starts no variable, as `%cd:~,%` is empty. With command
/// extensions off, `%cd:~,%` fills nothing in.
const PERCENT_ESCAPE: &str = "%%cd:~,%";

/// `name` as Command Prompt takes it in quotes, where it still fills in variables: a folder can be named "%TEMP%".
/// `delayed` is whether it reads `!` again too, as delayed expansion makes it.
fn in_prompt(name: &OsStr, delayed: bool) -> OsString {
    // With an empty piece of `%cd%` after it, a `%` starts no variable.
    let mut name = replaced(name, b'%', PERCENT_ESCAPE);
    // A `!` starts one under delayed expansion; a `^` before it makes it plain text.
    if delayed {
        name = replaced(&name, b'!', "^!");
    }
    // The program that gets it would take the quote after a drive's backslash for one of the text. With a second
    // backslash it wouldn't, but `dir` finds no such folder.
    if name.as_encoded_bytes().ends_with(b"\\") {
        name.push(".");
    }
    name
}

/// Whether `line` has a name's `%` in it, kept whole by [`PERCENT_ESCAPE`]: that needs command extensions on.
pub(super) fn needs_extensions(line: &OsStr) -> bool {
    line.as_encoded_bytes()
        .windows(PERCENT_ESCAPE.len())
        .any(|part| part == PERCENT_ESCAPE.as_bytes())
}

/// Whether Command Prompt's delayed expansion is on for `args`, the words before its `/C`: `/V:ON` turns it on and
/// `/V:OFF` off, the last one given winning. None when neither is given, as the registry may set it either way.
pub(super) fn delayed_expansion(args: &[String]) -> Option<bool> {
    let mut delayed = None;
    for arg in args {
        if arg.eq_ignore_ascii_case("/V:ON") {
            delayed = Some(true);
        } else if arg.eq_ignore_ascii_case("/V:OFF") {
            delayed = Some(false);
        }
    }
    delayed
}

/// `name` as Windows Terminal takes it in an argument: a `;` in any of them ends a command, unless there is a backslash
/// before it.
#[must_use]
pub fn for_terminal(name: &OsStr) -> OsString {
    replaced(name, b';', r"\;")
}

/// `name` with `text` for each `sign` in it. It can hold what a string can't: an unpaired surrogate.
fn replaced(name: &OsStr, sign: u8, text: &str) -> OsString {
    let mut units = Vec::new();
    for unit in name.encode_wide() {
        if unit == u16::from(sign) {
            units.extend(text.encode_utf16());
        } else {
            units.push(unit);
        }
    }
    OsString::from_wide(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_is_parted_as_windows_programs_part_theirs() {
        let cases: [(&str, &[&str]); 18] = [
            ("", &[]),
            (" \t ", &[]),
            (" a \t b ", &["a", "b"]),
            (r#""a b" c"#, &["a b", "c"]),
            (r#"a" "b"#, &["a b"]),
            (r#"a "" b"#, &["a", "", "b"]),
            (r#""a""b""#, &[r#"a"b"#]),
            (r"C:\a\\b \", &[r"C:\a\\b", r"\"]),
            (r#"a\"b"#, &[r#"a"b"#]),
            (r#""C:\Program Files\x\\" y"#, &[r"C:\Program Files\x\", "y"]),
            // The examples of Microsoft's "Parsing C command-line arguments".
            (r#""abc" d e"#, &["abc", "d", "e"]),
            (r#"a\\b d"e f"g h"#, &[r"a\\b", "de fg", "h"]),
            (r#"a\\\"b c d"#, &[r#"a\"b"#, "c", "d"]),
            (r#"a\\\\"b c" d e"#, &[r"a\\b c", "d", "e"]),
            // Any other character is itself, whatever a shell makes of it.
            ("a&b|c >d %PATH% ^e", &["a&b|c", ">d", "%PATH%", "^e"]),
            ("ملف 公司", &["ملف", "公司"]),
            ("a\u{3000}b", &["a\u{3000}b"]),
            ("a\nb", &["a\nb"]),
        ];
        for (line, words) in cases {
            assert_eq!(
                split(line),
                Some(words.iter().map(ToString::to_string).collect()),
                "{line}"
            );
        }
        for line in [r#"""#, r#""abc"#, r#"abc""#, r#"a"b"" c d"#, r#""a\""#] {
            assert_eq!(split(line), None, "{line}");
        }
    }

    #[test]
    fn command_prompts_own_line_starts_after_its_first_switch() {
        for (line, own) in [
            ("cmd.exe /C echo hi", " echo hi"),
            (r#" "C:\My Windows\CMD.EXE" /s/k dir /c"#, " dir /c"),
            ("cmd /Q /rdir", "dir"),
            ("cmd.exe a/c x", " x"),
            ("cmd.exe /d /C", ""),
            ("cmd.exe /d /v:on", ""),
            ("cmd.exe", ""),
            ("cmd.bat /C echo hi", ""),
            (r"C:\cmd\a.exe /C echo hi", ""),
            ("a.exe cmd /C echo hi", ""),
        ] {
            let (args, rest) = split_at_switch(line);
            assert_eq!(rest, own, "{line}");
            assert_eq!(format!("{args}{rest}"), line);
        }
    }

    #[test]
    fn every_name_is_in_quotes_in_command_prompts_own_line() {
        let names = [r"D:\R&D\a b.txt", r"D:\R&D\100%.txt"].map(OsStr::new);
        let texts = |token: &str| match token {
            "path" => vec![names[0]],
            "paths" => names.to_vec(),
            "folder" => vec![OsStr::new(r"D:\R&D")],
            "name" => vec![OsStr::new("a b.txt")],
            "root" => vec![OsStr::new(r"D:\")],
            _ => Vec::new(),
        };
        for (template, line) in [
            ("type {path} > out.txt", r#"type "D:\R&D\a b.txt" > out.txt"#),
            ("echo {folder}>out.txt", r#"echo "D:\R&D">out.txt"#),
            (
                r#"type "{folder}\{name}" | find "x""#,
                r#"type "D:\R&D\a b.txt" | find "x""#,
            ),
            ("cd /d {folder} && {path}", r#"cd /d "D:\R&D" && "D:\R&D\a b.txt""#),
            ("dir {root}", r#"dir "D:\.""#),
            ("dir {fodler}", "dir {fodler}"),
            // An argument for each, in the person's own quotes as well.
            (
                "copy {paths} E:",
                r#"copy "D:\R&D\a b.txt" "D:\R&D\100%%cd:~,%.txt" E:"#,
            ),
            (
                r#"copy "{paths}" E:"#,
                r#"copy "D:\R&D\a b.txt" "D:\R&D\100%%cd:~,%.txt" E:"#,
            ),
            // One more pair, for the two quotes that are taken off a line that starts with one.
            ("{path} /s", r#"""D:\R&D\a b.txt" /s""#),
            // A quote after spaces is still the first Command Prompt sees, so the line is wrapped for it.
            (" {name}", r#"" "a b.txt"""#),
            (
                r#""C:\my tools\x.bat" {path}"#,
                r#"""C:\my tools\x.bat" "D:\R&D\a b.txt"""#,
            ),
            (r#""{folder}\x.bat"&"{path}""#, r#"""D:\R&D\x.bat"&"D:\R&D\a b.txt"""#),
            // Where there is such a pair already, what is in it isn't in quotes yet.
            (r#""type {path} > out.txt""#, r#""type "D:\R&D\a b.txt" > out.txt""#),
            (r#""type "{path}" > out.txt""#, r#""type "D:\R&D\a b.txt" > out.txt""#),
            (
                r#"""C:\my tools\x.bat" "{path}"""#,
                r#"""C:\my tools\x.bat" "D:\R&D\a b.txt"""#,
            ),
            (r#""{path}""#, r#"""D:\R&D\a b.txt"""#),
            (r#""C:\my tools\x.bat""#, r#""C:\my tools\x.bat""#),
        ] {
            assert_eq!(prompt_line(template, texts, false), line, "{template}");
        }
    }

    /// What Command Prompt makes of `line`: whether every `&` in it is in quotes, and what it passes on to be read once
    /// more, as it does with either side of a `|`.
    fn read_once(line: &str) -> (bool, String) {
        let (mut whole, mut quoted, mut passed_on) = (true, false, String::new());
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '^' if !quoted => passed_on.extend(chars.next()),
                c => {
                    quoted ^= c == '"';
                    whole &= quoted || c != '&';
                    passed_on.push(c);
                }
            }
        }
        (whole, passed_on)
    }

    #[test]
    fn a_name_is_in_quotes_however_often_a_line_that_isnt_refused_is_read() {
        let mut lines = vec![String::new()];
        let mut tried = 0;
        for _ in 0..6 {
            let longer = |line: &String| ["\"", "^", " ", "x", "{name}"].map(|part| format!("{line}{part}"));
            lines = lines.iter().flat_map(longer).collect();
            for template in lines.iter().filter(|line| check_prompt_line(line).is_ok()) {
                let line = prompt_line(template, |_| vec![OsStr::new("a&b")], false)
                    .into_string()
                    .unwrap();
                // The quotes around all of a line go first.
                let line = line
                    .strip_prefix('"')
                    .and_then(|line| line.strip_suffix('"'))
                    .unwrap_or(&line);
                let (whole, passed_on) = read_once(line);
                assert!(whole && read_once(&passed_on).0, "{template}");
                tried += usize::from(template.contains("{name}"));
            }
        }
        assert!(tried > 1_000, "{tried}");
    }

    #[test]
    fn a_bang_is_escaped_only_where_delayed_expansion_reads_it() {
        let texts = |_: &str| vec![OsStr::new("a!b")];
        assert_eq!(prompt_line("echo {name}", texts, false), r#"echo "a!b""#);
        assert_eq!(prompt_line("echo {name}", texts, true), r#"echo "a^!b""#);
    }

    #[test]
    fn a_percent_that_was_kept_whole_is_told_from_one_that_is_just_text() {
        assert!(needs_extensions(OsStr::new("%100%%cd:~,%.txt")));
        assert!(!needs_extensions(OsStr::new(r"D:\plain.txt")));
        assert!(!needs_extensions(OsStr::new("%PATH%")));
    }

    #[test]
    fn the_last_v_switch_decides_delayed_expansion() {
        let args = |words: &[&str]| words.iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(delayed_expansion(&args(&["/C"])), None);
        assert_eq!(delayed_expansion(&args(&["/V:ON", "/C"])), Some(true));
        assert_eq!(delayed_expansion(&args(&["/V:ON", "/V:OFF", "/C"])), Some(false));
        assert_eq!(delayed_expansion(&args(&["/v:on", "/C"])), Some(true));
    }

    #[test]
    fn windows_terminal_gets_a_backslash_before_a_semicolon() {
        assert_eq!(for_terminal(OsStr::new(r"D:\a;b\;c")), r"D:\a\;b\\;c");
        assert!(is_terminal("wt") && is_terminal(r"D:\Terminal\WT.exe") && is_terminal("WindowsTerminal.exe"));
        assert!(!is_terminal("wt.cmd") && !is_terminal("wtf.exe") && !is_terminal(""));
    }
}
