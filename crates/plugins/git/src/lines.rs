//! Reads the lines of files out of what Git says of them, in whatever encoding they are.

use crate::git::{Came, Git};

/// The lines of what Git answers, up to about so many bytes.
pub async fn lines_of(asked: Git, most: Option<usize>) -> Came<Vec<String>> {
    let mut stream = asked.stream(None).await?;
    let mut bytes = Vec::new();
    while let Some(part) = stream.next().await? {
        bytes.extend_from_slice(&part);
        if most.is_some_and(|most| bytes.len() > most) {
            break;
        }
    }
    Ok(lines_in(&bytes))
}

/// The lines of a text, without what ends them. Each one is read by itself: when a file went from one encoding to another,
/// what Git says of that has both.
fn lines_in(bytes: &[u8]) -> Vec<String> {
    let mut lines: Vec<String> = bytes.split(|byte| *byte == b'\n').map(decoded).collect();
    // After the last break there is nothing.
    if bytes.is_empty() || bytes.ends_with(b"\n") {
        lines.pop();
    }
    lines
}

/// A line in UTF-8 or, as in many old files on Windows, in the encoding of Western Europe.
fn decoded(line: &[u8]) -> String {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    match std::str::from_utf8(line) {
        Ok(text) => text.strip_prefix('\u{feff}').unwrap_or(text).to_owned(),
        Err(_) => line.iter().copied().map(western).collect(),
    }
}

/// What a byte is in Windows' encoding for Western Europe, 1252.
fn western(byte: u8) -> char {
    /// Those from 0x80 on. The others are the same as in Unicode, and so are the five that stand for nothing.
    const SIGNS: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘',
        '’', '“', '”', '•', '–', '—', '\u{2dc}', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    let place = usize::from(byte).checked_sub(0x80);
    place
        .and_then(|place| SIGNS.get(place))
        .map_or_else(|| char::from(byte), |sign| *sign)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_line_is_read_in_its_own_encoding() {
        let bytes = [
            &b"-gr\xf6\xdfe \x80\r\n"[..],
            "+größe €\n\n".as_bytes(),
            b"\xef\xbb\xbfend",
        ]
        .concat();
        assert_eq!(lines_in(&bytes), ["-größe €", "+größe €", "", "end"]);
        assert_eq!(lines_in(b""), [""; 0]);
        assert_eq!(lines_in(b"\n"), [""]);
        assert_eq!(lines_in(b"a\n"), ["a"]);
    }
}
