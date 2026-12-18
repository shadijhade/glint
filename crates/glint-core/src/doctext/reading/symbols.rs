//! The symbols that Word's documents have as the codes of a font made of them, and not as characters.

/// From A to Z, by the keys of the font Symbol.
const GREEK_CAPITALS: &str = "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ";
const GREEK: &str = "αβχδεφγηιϕκλμνοπθρστυϖωξψζ";

const SYMBOL: [(u32, char); 27] = [
    (0x22, '∀'),
    (0x24, '∃'),
    (0xA3, '≤'),
    (0xA5, '∞'),
    (0xAB, '↔'),
    (0xAC, '←'),
    (0xAD, '↑'),
    (0xAE, '→'),
    (0xAF, '↓'),
    (0xB0, '°'),
    (0xB1, '±'),
    (0xB3, '≥'),
    (0xB4, '×'),
    (0xB5, '∝'),
    (0xB6, '∂'),
    (0xB7, '•'),
    (0xB8, '÷'),
    (0xB9, '≠'),
    (0xBA, '≡'),
    (0xBB, '≈'),
    (0xCE, '∈'),
    (0xCF, '∉'),
    (0xD6, '√'),
    (0xD7, '⋅'),
    (0xDE, '⇒'),
    (0xE5, '∑'),
    (0xF2, '∫'),
];
const WINGDINGS: [(u32, char); 16] = [
    (0x4A, '☺'),
    (0x4C, '☹'),
    (0x6C, '●'),
    (0x6E, '■'),
    (0x6F, '□'),
    (0x76, '❖'),
    (0xA7, '▪'),
    (0xA8, '◻'),
    (0xD8, '➢'),
    (0xDF, '←'),
    (0xE0, '→'),
    (0xE8, '➔'),
    (0xFB, '✗'),
    (0xFC, '✓'),
    (0xFD, '☒'),
    (0xFE, '☑'),
];
const WINGDINGS_2: [(u32, char); 5] = [(0x4F, '✗'), (0x50, '✓'), (0x52, '☑'), (0x53, '☒'), (0xA3, '□')];

/// Whether `font` shows symbols in place of the characters of its text.
pub(super) fn has_symbols(font: &str) -> bool {
    matches!(font, "Symbol" | "Webdings") || font.starts_with("Wingdings")
}

/// The character that is the symbol `code` of `font`, where one is known.
pub(super) fn symbol(font: &str, code: u32) -> Option<char> {
    // Word writes the codes as characters for private use.
    let code = if (0xF000..0xF100).contains(&code) {
        code - 0xF000
    } else {
        code
    };
    let character = char::from_u32(code).filter(|c| !c.is_control());
    let symbols: &[(u32, char)] = match font {
        "Symbol" => {
            let letter = |first: u32, letters: &str| letters.chars().nth(code.checked_sub(first)?.try_into().ok()?);
            let greek = letter(0x41, GREEK_CAPITALS).or_else(|| letter(0x61, GREEK));
            if greek.is_some() {
                return greek;
            }
            &SYMBOL
        }
        "Wingdings" => &WINGDINGS,
        "Wingdings 2" => &WINGDINGS_2,
        _ if has_symbols(font) => &[],
        _ => return character,
    };
    if let Some((_, symbol)) = symbols.iter().find(|(of, _)| *of == code) {
        return Some(*symbol);
    }
    // Symbol has the digits and most signs where any font has them, and none of these fonts has more than 256 codes.
    character.filter(|c| *c == ' ' || code > 0xFF || (font == "Symbol" && c.is_ascii()))
}

/// `text`, all of which is in `font`, with the characters for its symbols.
pub(super) fn with_symbols(text: &str, font: &str) -> String {
    text.chars().filter_map(|c| symbol(font, c.into())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symbol_is_the_character_its_font_shows() {
        let greek = [0xF041, 0xF05A, 0xF061, 0xF06D, 0xF07A].map(|code| symbol("Symbol", code));
        assert_eq!(greek, ['Α', 'Ζ', 'α', 'μ', 'ζ'].map(Some));
        assert_eq!(symbol("Symbol", 0xB0), Some('°'));
        assert_eq!(symbol("Wingdings", 0xF0FC), Some('✓'));
        assert_eq!(symbol("Wingdings 2", 0xF050), Some('✓'));
        assert_eq!([symbol("Wingdings", 0xF021), symbol("Webdings", 0x61)], [None, None]);
        assert_eq!(symbol("Segoe UI Symbol", 0x2713), Some('✓'));
        assert_eq!(symbol("Arial", 7), None);
        assert_eq!(with_symbols("a = 1.5 \u{B4} \u{3B2}", "Symbol"), "α = 1.5 × β");
        assert_eq!(with_symbols("\u{F0FC} a", "Wingdings"), "✓ ");
    }
}
