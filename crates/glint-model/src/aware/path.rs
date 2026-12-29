//! A path copied as text, told from any other text by how it is written.
//!
//! File Explorer copies a path as its address bar shows it, or in quotes ("Copy as path"). Pure:
//! `glint_core::fsx::peek_path` finds out whether anything is there.

use crate::paths::{DEVICES, is_device_path};

/// The path that `text` is ([`bare`]): one that starts at a drive (`C:\Users`), at another computer (`\\nas\films`) or at
/// a phone, as Glint writes it (`shell:Devices\Pixel 8\DCIM`). None for any other text, and for several paths.
#[must_use]
pub fn copied_path(text: &str) -> Option<&str> {
    let path = bare(text);
    let below = below_drive(path)
        .or_else(|| below_server(path))
        .or_else(|| below_devices(path))?;
    let in_no_name = |c: char| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*');
    (!below.contains(in_no_name)).then_some(path)
}

/// `text` without the quotes, white space and invisible marks that a copied path can have around it.
#[must_use]
pub fn bare(text: &str) -> &str {
    text.trim_matches(|c: char| c == '"' || c.is_whitespace() || is_direction_mark(c))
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

/// What follows what the path of every phone begins with ([`DEVICES`]).
fn below_devices(path: &str) -> Option<&str> {
    path.get(DEVICES.len()..).filter(|_| is_device_path(path))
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
            // Glint, of a phone.
            (r"shell:Devices\Pixel 8\DCIM", r"shell:Devices\Pixel 8\DCIM"),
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
        ] {
            assert_eq!(copied_path(text), None, "{text:?}");
        }
    }
}
