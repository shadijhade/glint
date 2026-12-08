//! Text as Windows takes it: UTF-16 ending in a zero.

/// Copies `text` into `buffer` as UTF-16 ending in a zero, cut short to fit, but never between the two halves of a
/// character. An empty buffer is left as it is.
pub(crate) fn fill(buffer: &mut [u16], text: &str) {
    let Some(room) = buffer.len().checked_sub(1) else {
        return;
    };
    let mut length = 0;
    for character in text.chars() {
        let end = length + character.len_utf16();
        if end > room {
            break;
        }
        character.encode_utf16(&mut buffer[length..end]);
        length = end;
    }
    buffer[length] = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cut_short_between_characters_and_ends_in_a_zero() {
        let mut buffer = [0xFFFF; 4];
        fill(&mut buffer, "ab");
        assert_eq!(buffer, [0x61, 0x62, 0, 0xFFFF]);
        // The emoji takes two units, and only one is left before the zero.
        let mut buffer = [0xFFFF; 4];
        fill(&mut buffer, "ab\u{1F600}");
        assert_eq!(buffer, [0x61, 0x62, 0, 0xFFFF]);
        let mut buffer = [0xFFFF; 4];
        fill(&mut buffer, "a\u{1F600}b");
        assert_eq!(buffer, [0x61, 0xD83D, 0xDE00, 0]);
        let mut empty: [u16; 0] = [];
        fill(&mut empty, "a");
    }
}
