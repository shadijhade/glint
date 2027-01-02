//! The names and numbers by which HTML writes characters: "&eacute;" and "&#233;" are both "é".

use encoding_rs::WINDOWS_1252;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Those from 160 to 255, in their order.
const LATIN: &str = "\
    nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute \
    micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig \
    Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash \
    Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute \
    ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc \
    uuml yacute thorn yuml";

/// All others that HTML 4 has, and some newer ones that mail uses.
const OTHERS: &str = "\
    amp & lt < gt > quot \" apos ' OElig Œ oelig œ Scaron Š scaron š Yuml Ÿ fnof ƒ circ ˆ tilde ˜ Alpha Α Beta Β \
    Gamma Γ Delta Δ Epsilon Ε Zeta Ζ Eta Η Theta Θ Iota Ι Kappa Κ Lambda Λ Mu Μ Nu Ν Xi Ξ Omicron Ο Pi Π Rho Ρ \
    Sigma Σ Tau Τ Upsilon Υ Phi Φ Chi Χ Psi Ψ Omega Ω alpha α beta β gamma γ delta δ epsilon ε zeta ζ eta η theta θ \
    iota ι kappa κ lambda λ mu μ nu ν xi ξ omicron ο pi π rho ρ sigmaf ς sigma σ tau τ upsilon υ phi φ chi χ psi ψ \
    omega ω thetasym ϑ upsih ϒ piv ϖ ndash – mdash — lsquo ‘ rsquo ’ sbquo ‚ ldquo “ rdquo ” bdquo „ dagger † \
    Dagger ‡ bull • hellip … permil ‰ prime ′ Prime ″ lsaquo ‹ rsaquo › oline ‾ frasl ⁄ euro € image ℑ weierp ℘ \
    real ℜ trade ™ alefsym ℵ larr ← uarr ↑ rarr → darr ↓ harr ↔ crarr ↵ lArr ⇐ uArr ⇑ rArr ⇒ dArr ⇓ hArr ⇔ forall ∀ \
    part ∂ exist ∃ empty ∅ nabla ∇ isin ∈ notin ∉ ni ∋ prod ∏ sum ∑ minus − lowast ∗ radic √ prop ∝ infin ∞ ang ∠ \
    and ∧ or ∨ cap ∩ cup ∪ int ∫ there4 ∴ sim ∼ cong ≅ asymp ≈ ne ≠ equiv ≡ le ≤ ge ≥ sub ⊂ sup ⊃ nsub ⊄ sube ⊆ \
    supe ⊇ oplus ⊕ otimes ⊗ perp ⊥ sdot ⋅ lceil ⌈ rceil ⌉ lfloor ⌊ rfloor ⌋ lang ⟨ rang ⟩ loz ◊ spades ♠ clubs ♣ \
    hearts ♥ diams ♦ check ✓ checkmark ✓ star ☆ starf ★ phone ☎ num # dollar $ percnt % lpar ( rpar ) ast * plus + \
    comma , period . sol / colon : semi ; equals = quest ? commat @ lsqb [ rsqb ] lbrack [ rbrack ] lowbar _ \
    lbrace { rbrace } lcub { rcub } vert | verbar | grave ` excl ! bsol \\ Hat ^";

/// Those that nobody sees.
const UNSEEN: [(&str, char); 11] = [
    ("ensp", '\u{2002}'),
    ("emsp", '\u{2003}'),
    ("thinsp", '\u{2009}'),
    ("hairsp", '\u{200a}'),
    ("numsp", '\u{2007}'),
    ("zwnj", '\u{200c}'),
    ("zwj", '\u{200d}'),
    ("lrm", '\u{200e}'),
    ("rlm", '\u{200f}'),
    ("Tab", '\t'),
    ("NewLine", '\n'),
];

/// A character, and whether its name can stand there without a semicolon.
type Named = (char, bool);

static CHARACTERS: LazyLock<HashMap<&'static str, Named>> = LazyLock::new(|| {
    let unseen = UNSEEN.iter().map(|(name, character)| (*name, (*character, false)));
    let latin = LATIN
        .split_ascii_whitespace()
        .zip('\u{a0}'..)
        .map(|(name, character)| (name, (character, true)));
    let others = OTHERS
        .split_ascii_whitespace()
        .zip(OTHERS.split_ascii_whitespace().skip(1))
        .step_by(2);
    let others = others.filter_map(|(name, character)| {
        let is_short = matches!(name, "amp" | "lt" | "gt" | "quot");
        Some((name, (character.chars().next()?, is_short)))
    });
    unseen.chain(latin).chain(others).collect()
});

/// The text with the characters that its names and numbers stand for.
#[must_use]
pub fn named(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let (mut plain, mut left) = (String::with_capacity(text.len()), text);
    while let Some((before, rest)) = left.split_once('&') {
        plain.push_str(before);
        if let Some((character, length)) = character_at(rest) {
            plain.push(character);
            left = rest.get(length..).unwrap_or_default();
        } else {
            plain.push('&');
            left = rest;
        }
    }
    plain.push_str(left);
    Cow::Owned(plain)
}

/// The character that stands behind a "&", and how long its name is.
fn character_at(text: &str) -> Option<(char, usize)> {
    let count = |text: &str, most: usize, is: fn(&u8) -> bool| text.bytes().take(most).take_while(is).count();
    let ending = |end: usize| usize::from(text.get(end..).is_some_and(|rest| rest.starts_with(';')));
    if let Some(number) = text.strip_prefix('#') {
        let hexadecimal = number
            .strip_prefix(['x', 'X'])
            .filter(|digits| digits.starts_with(|digit: char| digit.is_ascii_hexdigit()));
        let (digits, radix, skipped, is) = match hexadecimal {
            Some(digits) => (digits, 16, 2, u8::is_ascii_hexdigit as fn(&u8) -> bool),
            None => (number, 10, 1, u8::is_ascii_digit as fn(&u8) -> bool),
        };
        let length = count(digits, 8, is);
        let code = u32::from_str_radix(digits.get(..length)?, radix).ok()?;
        let end = skipped + length;
        return Some((numbered(code), end + ending(end)));
    }
    let length = count(text, 22, u8::is_ascii_alphanumeric);
    let name = text
        .get(..length)
        .filter(|name| name.starts_with(|first: char| first.is_ascii_alphabetic()))?;
    let (character, is_short) = CHARACTERS.get(name)?;
    let semicolon = ending(length);
    // In the address of a page, "&copy=2" is a value called "copy".
    let is_value = text.get(length..).is_some_and(|rest| rest.starts_with('='));
    (semicolon > 0 || (*is_short && !is_value)).then_some((*character, length + semicolon))
}

/// The character of a number. Those from 128 to 159 are none, and old programs wrote those of Windows there.
fn numbered(code: u32) -> char {
    let character = match u8::try_from(code) {
        Ok(byte @ 128..160) => WINDOWS_1252.decode_without_bom_handling(&[byte]).0.chars().next(),
        _ => char::from_u32(code).filter(|_| code > 0),
    };
    character.unwrap_or(char::REPLACEMENT_CHARACTER)
}
