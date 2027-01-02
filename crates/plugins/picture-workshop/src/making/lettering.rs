//! Letters on pictures: an SVG with the words, which Glint draws with the fonts of the PC, whatever script they are in.

use super::Size;
use glint_plugin::js;
use glint_plugin::letters::{is_control, is_space};
use glint_win::unicode::Property;
use std::sync::LazyLock;
use unicode_segmentation::UnicodeSegmentation as _;

/// A line of words.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The words.
    pub text: String,
    /// Where its middle is.
    pub x: f64,
    /// Where its foot is.
    pub y: f64,
    /// How high its letters are.
    pub letters: f64,
    /// How much room there is for it from left to right.
    pub width: f64,
}

/// A picture of this size with nothing on it but the `lines`, in one color and with a `rim` in another.
#[must_use]
pub fn lettering(Size { width, height }: Size, lines: &[Line], color: &str, rim: &str) -> Vec<u8> {
    let texts = lines.iter().map(|line| {
        let words = escaped(&shortened(&line.text, line.width / line.letters));
        let [x, y, letters, rim] = [line.x, line.y, line.letters, line.letters / 12.0].map(js::text);
        format!(r#"<text x="{x}" y="{y}" font-size="{letters}" stroke-width="{rim}">{words}</text>"#)
    });
    let texts = texts.collect::<Vec<String>>().concat();
    let (width, height) = (js::text(width), js::text(height));
    // The rim is drawn first: it lies behind the letters and makes them no thinner.
    let look = format!(r#"fill="{color}" stroke="{rim}" stroke-linejoin="round" paint-order="stroke""#);
    let font = r#"font-family="Segoe UI" text-anchor="middle" xml:space="preserve""#;
    let size = format!(r#"width="{width}" height="{height}""#);
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size} {look} {font}>{texts}</svg>"#).into_bytes()
}

/// A `text` that is wider than `most` without a part of its middle, as the end of a name often tells files apart.
#[must_use]
pub fn shortened(text: &str, most: f64) -> String {
    if width_of(text) <= most {
        return text.to_owned();
    }
    let signs: Vec<&str> = text.graphemes(true).collect();
    for left in (2..signs.len()).rev() {
        let (begin, end) = (left.div_ceil(2), signs.len() - left / 2);
        let short = format!("{}…{}", signs[..begin].concat(), signs[end..].concat());
        if width_of(&short) <= most {
            return short;
        }
    }
    "…".to_owned()
}

/// What Unicode says of signs that are wide, or have no width.
struct Signs {
    marks: Option<Property>,
    pictures: Option<Property>,
    /// The signs of China, Japan and Korea.
    wide: [Option<Property>; 4],
    /// Capitals, and the letters of Georgia, which are as wide.
    capitals: [Option<Property>; 2],
}

static SIGNS: LazyLock<Signs> = LazyLock::new(|| {
    let script = |name: &str| Property::of("Script", Some(name));
    Signs {
        marks: Property::of("Mn", None),
        pictures: Property::of("Emoji_Presentation", None),
        wide: ["Han", "Hiragana", "Katakana", "Hangul"].map(script),
        capitals: [Property::of("Lu", None), script("Georgian")],
    }
});

/// How wide a sign is in Segoe UI, as a part of the height of its letters: rather too much than too little.
fn width_of_sign(sign: char) -> f64 {
    let is = |property: &Option<Property>| property.is_some_and(|property| property.is_of(sign.into()));
    if is(&SIGNS.marks) {
        0.0
    } else if is_space(sign) || "ijlIft.,:;'!()[]".contains(sign) {
        0.35
    } else if is(&SIGNS.pictures) {
        1.4
    } else if SIGNS.wide.iter().any(is)
        // Tamil to Malayalam, and wide Latin letters.
        || matches!(sign, '\u{b80}'..='\u{d7f}' | '\u{ff01}'..='\u{ff60}' | 'Щ' | 'Ю' | '№' | '‰' | '—')
    {
        1.1
    } else if "MWmw@%&©®™…ÆæŒœωώЖжМмШшщыюф".contains(sign)
        // Wide letters of Arabic and Hebrew.
        || matches!(sign, '\u{633}'..='\u{636}' | '\u{5e9}')
    {
        0.92
    } else if SIGNS.capitals.iter().any(is) {
        0.72
    } else {
        0.57
    }
}

/// About how wide a `text` is, as a part of the height of its letters.
#[must_use]
pub fn width_of(text: &str) -> f64 {
    text.chars().fold(0.0, |width, sign| width + width_of_sign(sign))
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '&' => out.push_str("&#38;"),
            '<' => out.push_str("&#60;"),
            '>' => out.push_str("&#62;"),
            '"' => out.push_str("&#34;"),
            _ if is_control(sign) => out.push(' '),
            _ => out.push(sign),
        }
    }
    out
}
