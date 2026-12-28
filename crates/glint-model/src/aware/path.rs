//! A path copied as text, told from any other text by how it is written.
//!
//! File Explorer copies a path as its address bar shows it, or in quotes ("Copy as path"). Pure:
//! `glint_core::fsx::peek_path` finds out whether anything is there.

/// The path that `text` is, without the quotes, white space and invisible marks around it: one that starts at a drive
/// (`C:\Users`), at another computer (`\\nas\films`), or at This PC and a phone (`This PC\Pixel 8\DCIM`). None for any
/// other text, and for several paths.
#[must_use]
pub fn copied_path(text: &str) -> Option<&str> {
    let path = text.trim_matches(|c: char| c == '"' || c.is_whitespace() || is_direction_mark(c));
    let below = below_drive(path)
        .or_else(|| below_server(path))
        .or_else(|| below_this_pc(path, None))?;
    let in_no_name = |c: char| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*');
    (!below.contains(in_no_name)).then_some(path)
}

/// What follows This PC in `path`, when `path` is a phone path File Explorer shows: This PC, in English, as Glint's
/// catalogs name it, or as `windows` names it, then the device and the folders in it. None for any other text.
#[must_use]
pub fn below_this_pc<'a>(path: &'a str, windows: Option<&str>) -> Option<&'a str> {
    let (first, rest) = path.split_once(['\\', '/'])?;
    let named = this_pc_name(first) || windows.is_some_and(|shown| first.eq_ignore_ascii_case(shown));
    (named && !rest.is_empty() && !rest.starts_with(['\\', '/'])).then_some(rest)
}

/// Names File Explorer and Glint's catalogs give This PC. A pasted phone path starts with one of them.
#[must_use]
pub fn this_pc_name(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "This PC",
        "Dieser PC",
        "Este equipo",
        "Este Computador",
        "Ten komputer",
        "Bu bilgisayar",
        "Этот компьютер",
        "此电脑",
        "מחשב זה",
        "هذا الكمبيوتر",
    ];
    NAMES.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// A mark that only says which way text runs. Windows puts one before a path copied from the Security page of a file's
/// properties.
fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// What follows the drive of `C:\Users`, from the separator on.
fn below_drive(path: &str) -> Option<&str> {
    path.strip_prefix(|c: char| c.is_ascii_alphabetic())?
        .strip_prefix(':')
        .filter(|below| below.starts_with(['\\', '/']))
}

/// What follows the server of `\\nas\films`: nothing, or a share's name and on. Text from code looks much like it, so a
/// server's name has two characters or more (`\\n` is none) and one separator after it (`\\bword\\b` has two).
fn below_server(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(r"\\")?;
    let (server, below) = rest.split_once('\\').unwrap_or((rest, ""));
    let in_a_server = |c: char| c.is_alphanumeric() || matches!(c, '-' | '.' | '_' | '$' | '@');
    let named = server.chars().count() > 1 && server.chars().all(in_a_server);
    (named && !below.starts_with('\\')).then_some(below)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_found_in_each_way_file_explorer_copies_it() {
        for (text, path) in [
            (r"C:\Users\me", r"C:\Users\me"),
            (r"C:\", r"C:\"),
            (r"C:\Users\me\", r"C:\Users\me\"),
            (r"C:\Work\pack.zip\docs", r"C:\Work\pack.zip\docs"),
            // "Copy as path".
            ("\"C:\\My folder\\a file.txt\"", r"C:\My folder\a file.txt"),
            (r"\\nas\films", r"\\nas\films"),
            (r"\\nas", r"\\nas"),
            (r"\\192.168.1.6\share\公司相关", r"\\192.168.1.6\share\公司相关"),
            (r"\\wsl.localhost\Ubuntu\home\me", r"\\wsl.localhost\Ubuntu\home\me"),
            (r"D:\ملفات\تقرير.pdf", r"D:\ملفات\تقرير.pdf"),
            // The Security page of a file's properties.
            ("\u{202A}C:\\Users\\me\\notes.txt", r"C:\Users\me\notes.txt"),
            // Other programs: forward slashes, and a line break after it.
            ("c:/work/glint\r\n", "c:/work/glint"),
            // A phone, as File Explorer's address bar shows it.
            (
                r"Dieser PC\POCO X8 Pro Max\Interner gemeinsamer Speicher",
                r"Dieser PC\POCO X8 Pro Max\Interner gemeinsamer Speicher",
            ),
            (r"This PC\POCO X8 Pro Max", r"This PC\POCO X8 Pro Max"),
            ("\"This PC\\Pixel 8\\DCIM\"", r"This PC\Pixel 8\DCIM"),
        ] {
            assert_eq!(copied_path(text), Some(path), "{text:?}");
        }
    }

    #[test]
    fn other_text_is_no_path() {
        for text in [
            "",
            " \r\n",
            "\"\"",
            "notes.txt",
            r"Users\me",
            "/usr/bin",
            "C:",
            "C:notes.txt",
            "Q: where is it? A: here",
            "https://example.com/C:/a",
            "file:///C:/Users",
            "//cdn.example.com/lib.js",
            r"C:\Users\me is where it was: look there",
            r"C:\src\main.rs:12:5",
            r"C:\logs\*.txt",
            // Several paths, as "Copy as path" copies several items.
            "\"C:\\a.txt\"\r\n\"C:\\b.txt\"",
            "C:\\a.txt\nC:\\b.txt",
            // Escapes from code, and Windows' own names for devices and long paths.
            r"\\n",
            r"\\d+\s",
            r"\\bword\\b",
            r"\\\\nas\\films",
            r"\\.\PhysicalDrive0",
            r"\\?\C:\Users",
            "This PC",
            r"This PC\",
            r"Users\me",
            r"This PC\Pixel 8\DCIM\*.jpg",
        ] {
            assert_eq!(copied_path(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_phone_path_under_this_pc_keeps_the_names_after_it() {
        assert_eq!(below_this_pc(r"This PC\Pixel 8\DCIM", None), Some(r"Pixel 8\DCIM"));
        assert_eq!(below_this_pc(r"Dieser PC/Pixel 8", None), Some("Pixel 8"));
        assert_eq!(
            below_this_pc(r"My Computer\Pixel 8", Some("My Computer")),
            Some("Pixel 8")
        );
        assert_eq!(below_this_pc(r"My Computer\Pixel 8", None), None);
        assert_eq!(below_this_pc("This PC", None), None);
        assert_eq!(below_this_pc(r"C:\Users", None), None);
    }
}
