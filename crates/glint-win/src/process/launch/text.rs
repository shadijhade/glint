//! What a new process is given as text: its command line and its environment.
//!
//! Windows hands the line on as it is, and each program takes it apart by itself. Most do so by the rules of Microsoft's
//! C library. A script is run by Command Prompt, which has others, and hands its line on to a program by those.

use std::cmp::Ordering;
use std::ffi::{OsStr, OsString};
use std::io;
use std::iter::repeat_n;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;
use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const PERCENT: u16 = b'%' as u16;
const SPACE: u16 = b' ' as u16;
const TAB: u16 = b'\t' as u16;

/// What stands before a `%` so that it begins no variable's name for Command Prompt, but ends one: the part from nowhere
/// to nowhere of the current folder, which is nothing.
const BEFORE_PERCENT: &str = "%%cd:~,";

/// The characters besides letters and digits that mean nothing to Command Prompt outside quotes.
const PLAIN: &[u8] = br"#$*+-./:?@\_";

/// The line that starts `program` with `args`, each of which it gets as it is, and then with `rest` as that is written.
///
/// # Errors
///
/// When there is a zero in any of it, where Windows would take it to end.
pub(super) fn program_line(program: &Path, args: &[OsString], rest: &OsStr) -> io::Result<Vec<u16>> {
    let mut line = quoted(&units(program)?);
    for arg in args {
        line.push(SPACE);
        add(&mut line, &units(arg)?);
    }
    add_rest(&mut line, rest)?;
    line.push(0);
    Ok(line)
}

/// The line for Command Prompt that runs `script` with `args`, each of which it gets as it is, and then with `rest` as
/// that is written.
///
/// # Errors
///
/// When there is a zero in any of it or an argument has a second line, where it would end, or Command Prompt can't take
/// the script's name for what it is.
pub(super) fn script_line(script: &Path, args: &[OsString], rest: &OsStr) -> io::Result<Vec<u16>> {
    let script = units(script)?;
    if script
        .iter()
        .any(|unit| [QUOTE, PERCENT, u16::from(b'^')].contains(unit))
    {
        return Err(refused(
            "Command Prompt can't run a script with a \", % or ^ in its path",
        ));
    }
    // With its extensions, by which `BEFORE_PERCENT` is nothing, but without `!` for variables and what the person has it
    // run first. It takes the first quote and the last one away.
    let mut line: Vec<u16> = "cmd.exe /e:ON /v:OFF /d /c \"".encode_utf16().collect();
    line.extend(quoted(&script));
    for arg in args {
        let arg = units(arg)?;
        if arg
            .iter()
            .any(|unit| [u16::from(b'\r'), u16::from(b'\n')].contains(unit))
        {
            return Err(refused("a script can't be given more than one line"));
        }
        line.push(SPACE);
        add_for_script(&mut line, &arg);
    }
    add_rest(&mut line, rest)?;
    line.extend([QUOTE, 0]);
    Ok(line)
}

/// The environment of a new process as Windows takes one: what this process has in its own, unless it `is_bare`, with
/// these `changes`. One without a value takes the name away.
///
/// # Errors
///
/// When there is a zero in a name or a value.
pub(super) fn environment(is_bare: bool, changes: &[(OsString, Option<OsString>)]) -> io::Result<Vec<u16>> {
    let mut all = Vec::new();
    if !is_bare {
        for (name, value) in std::env::vars_os() {
            all.push((units(&name)?, units(&value)?));
        }
    }
    for (name, value) in changes {
        let name = units(name)?;
        all.retain(|(other, _)| compared(other, &name).is_ne());
        if let Some(value) = value {
            all.push((name, units(value)?));
        }
    }
    all.sort_by(|(one, _), (other, _)| compared(one, other));
    let mut block = Vec::new();
    for (name, value) in all {
        block.extend(name);
        block.push(u16::from(b'='));
        block.extend(value);
        block.push(0);
    }
    // It ends in a zero more, and one with nothing in it in two all the same.
    block.extend(repeat_n(0, if block.is_empty() { 2 } else { 1 }));
    Ok(block)
}

/// `text` in UTF-16, with a zero at its end.
///
/// # Errors
///
/// When there is another one in it, where Windows would take it to end.
pub(super) fn ended(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut units = units(text)?;
    units.push(0);
    Ok(units)
}

/// `text` in UTF-16.
///
/// # Errors
///
/// When there is a zero in it, where Windows would take it to end.
fn units(text: impl AsRef<OsStr>) -> io::Result<Vec<u16>> {
    let units: Vec<u16> = text.as_ref().encode_wide().collect();
    if units.contains(&0) {
        return Err(refused("a program can't be given a zero"));
    }
    Ok(units)
}

/// Which of two names in an environment comes first, by Windows' order. Upper and lower case are the same there.
fn compared(one: &[u16], other: &[u16]) -> Ordering {
    // SAFETY: the call only reads the two, as far as they go.
    let order = unsafe { CompareStringOrdinal(one, other, true) };
    order.0.cmp(&CSTR_EQUAL.0)
}

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, why)
}

/// A path in quotes. It can have none itself.
fn quoted(path: &[u16]) -> Vec<u16> {
    [&[QUOTE], path, &[QUOTE]].concat()
}

/// Adds `arg` to `line` for a program. It takes a quote for the start or the end of what may have spaces in it, unless a
/// backslash is before it, and two backslashes for one, but only before a quote.
fn add(line: &mut Vec<u16>, arg: &[u16]) {
    let is_quoted = arg.is_empty() || arg.iter().any(|unit| [SPACE, TAB].contains(unit));
    line.extend(is_quoted.then_some(QUOTE));
    let mut backslashes = 0;
    for &unit in arg {
        if unit == QUOTE {
            line.extend(repeat_n(BACKSLASH, backslashes + 1));
        }
        backslashes = if unit == BACKSLASH { backslashes + 1 } else { 0 };
        line.push(unit);
    }
    if is_quoted {
        line.extend(repeat_n(BACKSLASH, backslashes));
        line.push(QUOTE);
    }
}

/// Adds `arg` to `line` for a script. Whatever could mean something to Command Prompt is in quotes, where only a quote and
/// a `%` still do. The script can hand it on to a program, which takes two quotes for one there.
fn add_for_script(line: &mut Vec<u16>, arg: &[u16]) {
    // A script that puts quotes of its own around it would have a backslash before the last one.
    let is_quoted = arg.last().is_none_or(|last| *last == BACKSLASH) || !arg.iter().all(|unit| is_plain(*unit));
    line.extend(is_quoted.then_some(QUOTE));
    let mut backslashes = 0;
    for &unit in arg {
        match unit {
            QUOTE => line.extend(repeat_n(BACKSLASH, backslashes).chain([QUOTE])),
            PERCENT => line.extend(BEFORE_PERCENT.encode_utf16()),
            _ => {}
        }
        backslashes = if unit == BACKSLASH { backslashes + 1 } else { 0 };
        line.push(unit);
    }
    if is_quoted {
        line.extend(repeat_n(BACKSLASH, backslashes));
        line.push(QUOTE);
    }
}

/// Whether a character means nothing to Command Prompt outside quotes.
fn is_plain(unit: u16) -> bool {
    match u8::try_from(unit) {
        Ok(byte) if byte.is_ascii() => byte.is_ascii_alphanumeric() || PLAIN.contains(&byte),
        // The first of these are controls as well.
        Ok(byte) => byte >= 0xA0,
        Err(_) => true,
    }
}

/// Adds `rest` to `line` as it is written.
///
/// # Errors
///
/// When there is a zero in it.
fn add_rest(line: &mut Vec<u16>, rest: &OsStr) -> io::Result<()> {
    if !rest.is_empty() {
        line.push(SPACE);
        line.extend(units(rest)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::from_wide;
    use windows::Win32::Foundation::HLOCAL;
    use windows::Win32::UI::Shell::CommandLineToArgvW;
    use windows::core::{Owned, PCWSTR};

    /// The arguments that Windows reads in `line`, without the program's name.
    fn read(line: &[u16]) -> Vec<OsString> {
        assert_eq!(line.last(), Some(&0));
        let mut count = 0;
        // SAFETY: `line` ends in a zero and outlives the call, and `count` is a live local that the call fills in.
        let args = unsafe { CommandLineToArgvW(PCWSTR(line.as_ptr()), &raw mut count) };
        assert!(!args.is_null());
        // SAFETY: the call allocated the list with `LocalAlloc`, and nothing else frees it.
        let _memory = unsafe { Owned::new(HLOCAL(args.cast())) };
        let count = usize::try_from(count).unwrap();
        // SAFETY: the list has `count` texts, which end in a zero, and is freed after this.
        let args = unsafe { std::slice::from_raw_parts(args, count) };
        // SAFETY: as above.
        let texts = args.iter().map(|arg| from_wide(unsafe { arg.as_wide() }));
        texts.skip(1).collect()
    }

    fn text(line: &[u16]) -> String {
        from_wide(line.strip_suffix(&[0]).unwrap()).into_string().unwrap()
    }

    fn args<const N: usize>(args: [&str; N]) -> [OsString; N] {
        args.map(OsString::from)
    }

    #[test]
    fn a_program_reads_each_argument_as_it_is() {
        let args = args([
            "",
            "plain",
            "a b",
            "tab\there",
            "\"",
            "\"a b\"",
            r"\",
            r"a\",
            r"a b\",
            r"a b\\",
            r#"\""#,
            r#"a \\"b"#,
            "%PATH%",
            "a&b|c^d",
            "two\nlines",
            "é漢字",
        ]);
        let line = program_line(Path::new(r"C:\my tools\a.exe"), &args, OsStr::new("")).unwrap();
        assert_eq!(read(&line), args);
        let line = program_line(Path::new("a.exe"), &args[..3], OsStr::new("and  \"so on")).unwrap();
        assert_eq!(text(&line), r#""a.exe" "" plain "a b" and  "so on"#);
    }

    #[test]
    fn a_script_gets_in_quotes_what_command_prompt_would_read() {
        let args = args([
            "",
            "plain-1.txt",
            r"C:\a\b",
            r"C:\a\",
            "a b",
            "a&b",
            "100%",
            "\"a\"",
            r#"\""#,
            "é漢字",
            "a\u{85}b",
        ]);
        let line = script_line(Path::new(r"C:\my tools\a.cmd"), &args, OsStr::new("rest")).unwrap();
        let expected = [
            r#""C:\my tools\a.cmd""#,
            r#""""#,
            "plain-1.txt",
            r"C:\a\b",
            r#""C:\a\\""#,
            r#""a b""#,
            r#""a&b""#,
            r#""100%%cd:~,%""#,
            r#""""a""""#,
            r#""\\""""#,
            "é漢字",
            "\"a\u{85}b\"",
            "rest",
        ];
        assert_eq!(
            text(&line),
            format!("cmd.exe /e:ON /v:OFF /d /c \"{}\"", expected.join(" "))
        );
    }

    #[test]
    fn what_would_end_before_its_end_is_refused() {
        let line = |program: &str, arg: &str, rest: &str| {
            let (program, args, rest) = (Path::new(program), args([arg]), OsStr::new(rest));
            let is_refused =
                |line: io::Result<Vec<u16>>| line.is_err_and(|error| error.kind() == io::ErrorKind::InvalidInput);
            [program_line(program, &args, rest), script_line(program, &args, rest)].map(is_refused)
        };
        assert_eq!(line("a", "b", "c"), [false, false]);
        for (program, arg, rest) in [("a\0", "b", "c"), ("a", "b\0", "c"), ("a", "b", "\0c")] {
            assert_eq!(line(program, arg, rest), [true, true], "{program:?} {arg:?} {rest:?}");
        }
        for (program, arg) in [("100%", "b"), ("a^", "b"), ("a", "b\nc"), ("a", "b\r")] {
            assert_eq!(line(program, arg, ""), [false, true], "{program:?} {arg:?}");
        }
        let change = |name: &str, value: &str| [(OsString::from(name), Some(OsString::from(value)))];
        assert!(environment(true, &change("A\0", "b")).is_err());
        assert!(environment(true, &change("A", "b\0")).is_err());
    }

    #[test]
    fn an_environment_has_each_name_once_and_in_order() {
        let change = |name: &str, value: Option<&str>| (OsString::from(name), value.map(OsString::from));
        let changes = [
            change("b", Some("1")),
            change("_", Some("under")),
            change("C", Some("2")),
            change("a", Some("first=1")),
            change("B", Some("3")),
            change("c", None),
        ];
        let block = environment(true, &changes).unwrap();
        assert_eq!(from_wide(&block), "a=first=1\0B=3\0_=under\0\0");
        assert_eq!(environment(true, &changes[5..]).unwrap(), [0, 0]);
        // This process has both of these, in whatever case.
        let block = environment(false, &[change("systemroot", None)]).unwrap();
        let block = from_wide(&block).into_string().unwrap().to_lowercase();
        let has = |name: &str| block.split('\0').any(|entry| entry.starts_with(name));
        assert!(has("path=") && !has("systemroot="), "{block}");
    }
}
