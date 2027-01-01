//! The pictures of a font: its thumbnail, a text in it, its glyphs, and a poster. Each is an SVG that is made of the font's
//! own drawings, so that it looks the same on a PC on which the font isn't installed.

use super::Font;
use super::container::{Format, Outlines};
use super::outline::{Outline, Point, Step};
use glint_plugin::js;
use glint_plugin::letters::{is_space, spaced, trimmed};
use std::fmt::Write as _;
use std::sync::Arc;

/// What is written where the person has written nothing.
const PANGRAM: &str = "The quick brown fox jumps over the lazy dog";

/// Two letters that stand for a font, in the scripts that it can have.
const PAIRS: [&str; 9] = ["Aa", "Ag", "AB", "01", "Аа", "Αα", "أب", "אב", "永文"];

/// The sizes at which a text is shown one below another.
const SIZES: [f64; 5] = [16.0, 22.0, 30.0, 42.0, 58.0];

/// The most lines of a text, and of what is shown in all of those sizes the most letters.
const MOST_LINES: usize = 10;
const MOST_LETTERS: usize = 80;

/// About how many bytes the drawing of a line has at most, and that of a page of glyphs. Only broken fonts come near it: a
/// real one has a tenth of it.
const MOST_DRAWN: usize = 4 << 20;

/// How many glyphs stand in a row, and how large the place of each is.
const IN_ROW: usize = 8;
const CELL: f64 = 88.0;

/// The colors of a picture, on dark or on light paper.
struct Paper {
    ground: &'static str,
    card: &'static str,
    line: &'static str,
    ink: &'static str,
    quiet: &'static str,
}

impl Paper {
    /// What a poster is drawn on.
    const fn of_poster(is_dark: bool) -> Self {
        if is_dark {
            Self {
                ground: "#14131a",
                card: "#1d1b26",
                line: "#2f2d3c",
                ink: "#f5f5f7",
                quiet: "#9390a3",
            }
        } else {
            Self {
                ground: "#faf8f4",
                card: "#ffffff",
                line: "#e3dfd6",
                ink: "#18181b",
                quiet: "#71717a",
            }
        }
    }
}

/// A number in a drawing, with one place behind the point at most.
fn put_number(svg: &mut String, number: f64) {
    if number.abs() < 0.05 {
        svg.push('0');
        return;
    }
    let tenths = glint_num::saturating_i64(js::round(number * 10.0));
    if tenths < 0 {
        svg.push('-');
    }
    let (whole, tenth) = (tenths.unsigned_abs() / 10, tenths.unsigned_abs() % 10);
    let _ = write!(svg, "{whole}");
    if tenth > 0 {
        let _ = write!(svg, ".{tenth}");
    }
}

/// The same as a text.
fn short(number: f64) -> String {
    let mut text = String::new();
    put_number(&mut text, number);
    text
}

/// `text` as it stands in XML.
fn xml(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('"', "&quot;")
}

/// Draws an `outline`, so many times as large, where `left` and `base` are its beginning and the line that it stands on.
fn put_outline(svg: &mut String, outline: &Outline, scale: f64, left: f64, base: f64) {
    let put = |svg: &mut String, sign: char, places: &[Point]| {
        let mut before = sign;
        for place in places {
            svg.push(before);
            put_number(svg, left + place.x * scale);
            svg.push(' ');
            // Up is more in a font, and less in a picture.
            put_number(svg, base - place.y * scale);
            before = ' ';
        }
    };
    for step in &outline.steps {
        match *step {
            Step::Move(to) => put(svg, 'M', &[to]),
            Step::Line(to) => put(svg, 'L', &[to]),
            Step::Quad(bend, to) => put(svg, 'Q', &[bend, to]),
            Step::Cubic(one, other, to) => put(svg, 'C', &[one, other, to]),
            Step::Close => svg.push('Z'),
        }
    }
}

/// A line of text in the units of its font.
struct Run {
    /// The drawing of each letter, if it has one, and where it begins.
    letters: Vec<(Option<Arc<Outline>>, f64)>,
    width: f64,
    /// How far its drawings go.
    left: f64,
    right: f64,
    low: f64,
    high: f64,
}

impl Run {
    /// `text` in this `font`, with so much more room between its letters.
    fn of(font: &Font, text: &str, tracking: f64) -> Self {
        let mut run = Self {
            letters: Vec::new(),
            width: 0.0,
            left: f64::INFINITY,
            right: f64::NEG_INFINITY,
            low: f64::INFINITY,
            high: f64::NEG_INFINITY,
        };
        let mut at = 0.0;
        let mut letters = text.chars().peekable();
        while let Some(letter) = letters.next() {
            let glyph = font.glyph(u32::from(letter));
            let (outline, width) = if glyph > 0 {
                (font.outline(glyph), font.width(glyph))
            } else {
                (None, js::round(font.facts.metrics.units * 0.35))
            };
            if let Some(drawn) = outline.as_deref().filter(|outline| outline.is_drawn()) {
                run.left = run.left.min(at + drawn.bounds.left);
                run.right = run.right.max(at + drawn.bounds.right);
                run.low = run.low.min(drawn.bounds.low);
                run.high = run.high.max(drawn.bounds.high);
            }
            run.letters.push((outline, at));
            at += width + if letters.peek().is_some() { tracking } else { 0.0 };
        }
        if run.left.is_finite() {
            run.width = at.max(run.right - run.left).max(1.0);
        } else {
            run.width = at.max(1.0);
            (run.left, run.right, run.low, run.high) = (0.0, run.width, 0.0, font.facts.metrics.units);
        }
        run
    }

    /// Draws it in the color `ink`.
    fn put(&self, svg: &mut String, scale: f64, left: f64, base: f64, ink: &str) {
        let most = svg.len() + MOST_DRAWN;
        for (outline, at) in &self.letters {
            if svg.len() > most {
                break;
            }
            if let Some(outline) = outline.as_deref().filter(|outline| outline.is_drawn()) {
                svg.push_str("<path d=\"");
                put_outline(svg, outline, scale, left + at * scale, base);
                let _ = write!(svg, "\" fill=\"{ink}\"/>");
            }
        }
    }
}

/// How many units make the size of a letter, but at least so many that nothing gets too large.
fn units(font: &Font) -> f64 {
    font.facts.metrics.units.max(256.0)
}

/// Two letters that the font can draw: those that stand for it.
fn sample_of(font: &Font) -> String {
    let can_draw = |pair: &&&str| pair.chars().all(|letter| font.draws(u32::from(letter)));
    if let Some(pair) = PAIRS.iter().find(can_draw) {
        return (*pair).to_owned();
    }
    // One that has only signs: its first two.
    let signs = font
        .characters()
        .into_iter()
        .filter(|sign| *sign > 0x20 && font.draws(*sign));
    let sample: String = signs.take(2).filter_map(char::from_u32).collect();
    if sample.is_empty() { "Aa".into() } else { sample }
}

/// What a font is known by at a glance: what stands on its badge, in which color, and how wide that is.
struct Badge {
    label: String,
    color: &'static str,
    width: f64,
}

fn badge(font: &Font) -> Badge {
    let facts = &font.facts;
    let (label, color, width) = match facts.format {
        _ if facts.is_variable() => ("VAR".into(), "#7c3aed", 52.0),
        _ if facts.is_mono => ("MONO".into(), "#0d9488", 64.0),
        Format::Woff2 => ("WOFF2".into(), "#2563eb", 70.0),
        Format::Woff => ("WOFF".into(), "#0284c7", 62.0),
        Format::Otf | Format::Otc => ("OTF".into(), "#e11d48", 50.0),
        Format::Ttf | Format::Ttc => (facts.format.name(), "#4f46e5", 50.0),
    };
    Badge { label, color, width }
}

/// The thumbnail of a font: two of its letters on a card, with its name below them.
#[must_use]
pub fn thumbnail(font: &Font) -> String {
    let (run, units) = (Run::of(font, &sample_of(font), 0.0), units(font));
    let (wide, high) = (run.right - run.left, run.high - run.low);
    let scale = (182.0 / wide.max(units * 0.45)).min(134.0 / high.max(units * 0.55));
    let left = (256.0 - wide * scale) / 2.0 - run.left * scale;
    let base = 114.0 + high * scale / 2.0 + run.low * scale;
    let facts = &font.facts;
    let name = if facts.style.is_empty() || facts.style.to_lowercase() == "regular" {
        facts.family.clone()
    } else {
        format!("{} · {}", facts.family, facts.style)
    };
    let name = if js::length(&name) > 20 {
        format!("{}…", js::first(&name, 19))
    } else {
        name
    };
    let (line, color) = (short(base), badge(font).color);
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
<defs><linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffffff"/><stop offset="1" stop-color="#f3f0ea"/></linearGradient></defs>
<rect x="10" y="10" width="236" height="236" rx="34" fill="url(#bg)" stroke="#d6d3cd" stroke-width="3"/>
<line x1="28" y1="{line}" x2="228" y2="{line}" stroke="{color}" stroke-opacity="0.22" stroke-width="2" stroke-dasharray="5 5"/>
"##
    );
    run.put(&mut svg, scale, left, base, "#18181b");
    let _ = write!(
        svg,
        r##"
<line x1="28" y1="202" x2="228" y2="202" stroke="#e4e0d8" stroke-width="1.5"/>
<text x="128" y="226" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="14" font-weight="600" fill="#52525b">{}</text>
</svg>"##,
        xml(&name)
    );
    svg
}

/// How a text is shown in a font.
#[derive(Debug, Clone, PartialEq)]
pub struct Specimen {
    /// The text.
    pub text: String,
    /// How large it is, in pixels.
    pub size: f64,
    /// How much more room there is between its letters, in the font's units.
    pub tracking: f64,
    /// Whether it is shown in several sizes, one below another.
    pub is_waterfall: bool,
    /// Whether lines say how high the letters are.
    pub has_guides: bool,
    /// Whether the paper is dark.
    pub is_dark: bool,
}

/// How wide the picture of a text is, and how much room there is around it.
const WIDE: f64 = 760.0;
const ASIDE: f64 = 32.0;
const ABOVE: f64 = 28.0;

/// A text in a font.
#[must_use]
pub fn specimen(font: &Font, shown: &Specimen) -> String {
    let paper = if shown.is_dark {
        Paper {
            ground: "#16151c",
            card: "",
            line: "#2c2a36",
            ink: "#f4f4f6",
            quiet: "#8b8899",
        }
    } else {
        Paper {
            ground: "#faf9f6",
            card: "",
            line: "#e2dfd7",
            ink: "#18181b",
            quiet: "#71717a",
        }
    };
    let (parts, height) = if shown.is_waterfall {
        waterfall(font, shown, &paper)
    } else {
        lines(font, shown, &paper)
    };
    let Paper { ground, line, .. } = paper;
    let (clip_left, clip_width) = (ASIDE - 4.0, WIDE - ASIDE * 2.0 + 8.0);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDE}" height="{height}" viewBox="0 0 {WIDE} {height}">
<defs><clipPath id="clip"><rect x="{clip_left}" y="0" width="{clip_width}" height="{height}"/></clipPath></defs>
<rect x="1" y="1" width="{}" height="{}" rx="16" fill="{ground}" stroke="{line}" stroke-width="1.5"/>
{}
</svg>"#,
        WIDE - 2.0,
        height - 2.0,
        parts.join("\n")
    )
}

/// The text in several sizes, and how high that is.
fn waterfall(font: &Font, shown: &Specimen, paper: &Paper) -> (Vec<String>, f64) {
    const GUTTER: f64 = 54.0;
    let (units, metrics) = (units(font), font.facts.metrics);
    let text = spaced(&shown.text);
    let text = if text.is_empty() {
        "The quick brown fox jumps over 0123456789"
    } else {
        &text
    };
    let run = Run::of(font, js::first(text, MOST_LETTERS), shown.tracking);
    let Paper { ink, line, quiet, .. } = paper;
    let mut parts = Vec::new();
    let mut at = ABOVE;
    for size in SIZES {
        let up = metrics.ascender / units * size;
        let down = (metrics.descender / units).abs() * size;
        let base = at + up + 6.0;
        parts.push(format!(
            r#"<text x="{ASIDE}" y="{}" font-family="Segoe UI, sans-serif" font-size="11" fill="{quiet}">{size}px</text>"#,
            short(base)
        ));
        let mut drawn = String::from("<g clip-path=\"url(#clip)\">");
        run.put(&mut drawn, size / units, ASIDE + GUTTER, base, ink);
        drawn.push_str("</g>");
        parts.push(drawn);
        at = base + down + 14.0;
        let (below, right) = (short(at - 6.0), WIDE - ASIDE);
        parts.push(format!(
            r#"<line x1="{ASIDE}" y1="{below}" x2="{right}" y2="{below}" stroke="{line}" stroke-width="1"/>"#
        ));
    }
    (parts, (at + 12.0).ceil().max(220.0))
}

/// The text in one size, on as many lines as it needs, and how high that is.
fn lines(font: &Font, shown: &Specimen, paper: &Paper) -> (Vec<String>, f64) {
    let (units, metrics) = (units(font), font.facts.metrics);
    let size = shown.size.clamp(18.0, 96.0);
    let scale = size / units;
    let text = if shown.text.is_empty() { PANGRAM } else { &shown.text };
    let room = WIDE - ASIDE * 2.0 - if shown.has_guides { 68.0 } else { 0.0 };
    let up = (metrics.ascender / units * size).max(size * 0.72);
    let down = ((metrics.descender / units).abs() * size).max(size * 0.22);
    let mut parts = Vec::new();
    let mut at = ABOVE;
    for (number, line) in wrapped(font, text, scale, shown.tracking, room).iter().enumerate() {
        let base = at + up;
        if shown.has_guides && number == 0 {
            let height = |height: Option<f64>| {
                height
                    .filter(|height| *height > 0.0)
                    .map(|height| base - height * scale)
            };
            let mut guides = vec![
                (Some(base - up), "#6366f1", "Asc"),
                (height(metrics.cap_height), "#0ea5e9", "Cap"),
                (height(metrics.x_height), "#10b981", "x-h"),
                (Some(base), "#ec4899", "Base"),
                (Some(base + down), "#f59e0b", "Desc"),
            ];
            guides.sort_by(|(one, ..), (other, ..)| one.unwrap_or(0.0).total_cmp(&other.unwrap_or(0.0)));
            put_guides(&mut parts, &guides);
        }
        let mut drawn = String::from("<g clip-path=\"url(#clip)\">");
        Run::of(font, line, shown.tracking).put(&mut drawn, scale, ASIDE, base, paper.ink);
        drawn.push_str("</g>");
        parts.push(drawn);
        at += (up + down) * 1.24;
    }
    (parts, (at + ABOVE).ceil().max(170.0))
}

/// The lines that say how high the letters are, each with its name at its end. Names that would stand on each other are
/// moved down.
fn put_guides(parts: &mut Vec<String>, guides: &[(Option<f64>, &str, &str)]) {
    let (right, ends) = (WIDE - ASIDE, WIDE - ASIDE - 38.0);
    let mut last = f64::NEG_INFINITY;
    for (at, color, name) in guides {
        let Some(at) = at else { continue };
        let line = short(*at);
        parts.push(format!(
            r#"<line x1="{ASIDE}" y1="{line}" x2="{ends}" y2="{line}" stroke="{color}" stroke-width="1" stroke-dasharray="4 4" stroke-opacity="0.72"/>"#
        ));
        last = (at + 3.0).max(last + 12.0);
        parts.push(format!(
            r#"<text x="{right}" y="{}" text-anchor="end" font-family="Segoe UI, sans-serif" font-size="10" font-weight="600" fill="{color}">{name}</text>"#,
            short(last)
        ));
    }
}

/// The lines of `text` that each have room in so many pixels.
fn wrapped(font: &Font, text: &str, scale: f64, tracking: f64, room: f64) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(is_space).filter(|word| !word.is_empty()) {
            let longer = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && Run::of(font, &longer, tracking).width * scale > room {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = longer;
            }
        }
        // An empty line stays one.
        lines.push(line);
    }
    lines.truncate(MOST_LINES);
    lines
}

/// The glyphs of these `characters`, each with its number in Unicode.
#[must_use]
pub fn glyphs(font: &Font, characters: &[u32], is_dark: bool) -> String {
    const ASIDE: f64 = 16.0;
    let paper = if is_dark {
        Paper {
            ground: "#16151c",
            card: "#1e1d26",
            line: "#2e2c39",
            ink: "#f4f4f6",
            quiet: "#8b8899",
        }
    } else {
        Paper {
            ground: "#faf9f6",
            card: "#ffffff",
            line: "#e5e2da",
            ink: "#18181b",
            quiet: "#71717a",
        }
    };
    let Paper {
        ground,
        card,
        line,
        ink,
        quiet,
    } = paper;
    let across = |count: usize| ASIDE * 2.0 + glint_num::nearest_f64(count) * CELL;
    let (wide, high) = (across(IN_ROW), across(characters.len().div_ceil(IN_ROW).max(1)));
    let units = units(font);
    let (mut cells, mut size) = (Vec::new(), 0);
    for (nth, character) in characters.iter().enumerate() {
        let place = |nth: usize| ASIDE + glint_num::nearest_f64(nth) * CELL;
        let (x, y) = (place(nth % IN_ROW), place(nth / IN_ROW));
        let inside = CELL - 6.0;
        cells.push(format!(
            r#"<rect x="{}" y="{}" width="{inside}" height="{inside}" rx="10" fill="{card}" stroke="{line}" stroke-width="1"/>"#,
            x + 3.0,
            y + 3.0
        ));
        let glyph = font.glyph(*character);
        let outline = (glyph > 0).then(|| font.outline(glyph)).flatten();
        if let Some(outline) = outline.filter(|outline| outline.is_drawn() && size < MOST_DRAWN) {
            let bounds = outline.bounds;
            let fits = (48.0 / bounds.width().max(units * 0.25)).min(42.0 / bounds.height().max(units * 0.35));
            let scale = fits.min(42.0 / units);
            let left = x + (CELL - bounds.width() * scale) / 2.0 - bounds.left * scale;
            let base = y + 36.0 + bounds.height() * scale / 2.0 + bounds.low * scale;
            let mut drawn = String::from("<path d=\"");
            put_outline(&mut drawn, &outline, scale, left, base);
            let _ = write!(drawn, "\" fill=\"{ink}\"/>");
            size += drawn.len();
            cells.push(drawn);
        }
        cells.push(format!(
            r#"<text x="{}" y="{}" text-anchor="middle" font-family="Consolas, monospace" font-size="10" fill="{quiet}">{character:04X}</text>"#,
            x + CELL / 2.0,
            y + CELL - 11.0
        ));
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{wide}" height="{high}" viewBox="0 0 {wide} {high}">
<rect x="1" y="1" width="{}" height="{}" rx="14" fill="{ground}" stroke="{line}" stroke-width="1.5"/>
{}
</svg>"#,
        wide - 2.0,
        high - 2.0,
        cells.join("\n")
    )
}

/// A font beside others: a `phrase` in it, and below that its letters and digits.
#[must_use]
pub fn tile(font: &Font, phrase: &str, is_dark: bool) -> String {
    const WIDE: f64 = 640.0;
    const HIGH: f64 = 360.0;
    let (ground, line, ink, quiet) = if is_dark {
        ("#181720", "#2e2c3a", "#f4f4f6", "#9390a3")
    } else {
        ("#faf9f6", "#e2dfd7", "#18181b", "#71717a")
    };
    let (units, badge) = (units(font), badge(font));
    let phrase = Some(trimmed(phrase)).filter(|phrase| !phrase.is_empty());
    let run = Run::of(font, phrase.unwrap_or("Quick brown fox 0123"), 0.0);
    let scale = ((WIDE - 64.0) / run.width.max(1.0))
        .min(160.0 / units)
        .min(96.0 / units);
    let left = ((WIDE - run.width * scale) / 2.0).max(32.0);
    let base = 186.0 + font.facts.metrics.ascender / units * (scale * units) * 0.34;
    let letters = Run::of(font, "ABCDEFGHIJKLMNOPQRSTUVWXYZ  0123456789", 0.0);
    let small = ((WIDE - 64.0) / letters.width.max(1.0)).min(24.0 / units);
    let (family, style) = (xml(&font.facts.family), xml(&font.facts.style));
    let Badge { label, color, width } = badge;
    let (at, right, stands) = (WIDE - 32.0 - width, WIDE - 32.0, short(base));
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDE}" height="{HIGH}" viewBox="0 0 {WIDE} {HIGH}">
<defs><clipPath id="c"><rect x="24" y="56" width="{}" height="284"/></clipPath></defs>
<rect x="2" y="2" width="{}" height="{}" rx="20" fill="{ground}" stroke="{line}" stroke-width="2"/>
<text x="32" y="42" font-family="Segoe UI, sans-serif" font-size="16" font-weight="600" fill="{quiet}">{family} · {style}</text>
<rect x="{at}" y="18" width="{width}" height="26" rx="13" fill="{color}"/>
<text x="{}" y="36" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="12" font-weight="700" fill="#ffffff">{label}</text>
<line x1="32" y1="{stands}" x2="{right}" y2="{stands}" stroke="{color}" stroke-opacity="0.22" stroke-width="1.5" stroke-dasharray="5 5"/>
<g clip-path="url(#c)">"##,
        WIDE - 48.0,
        WIDE - 4.0,
        HIGH - 4.0,
        WIDE - 32.0 - width / 2.0,
    );
    run.put(&mut svg, scale, left, base, ink);
    let _ = write!(
        svg,
        r#"</g>
<line x1="32" y1="274" x2="{right}" y2="274" stroke="{line}" stroke-width="1"/>
<g clip-path="url(#c)">"#
    );
    letters.put(&mut svg, small, 32.0, 318.0, quiet);
    svg.push_str("</g>\n</svg>");
    svg
}

/// `run` on the poster, which ends where the poster does.
fn clipped(run: &Run, scale: f64, left: f64, base: f64, ink: &str) -> String {
    let mut drawn = String::from("<g clip-path=\"url(#poster-clip)\">");
    run.put(&mut drawn, scale, left, base, ink);
    drawn.push_str("</g>");
    drawn
}

/// A sentence in four sizes on the poster, up to `most` wide.
fn sizes(font: &Font, most: f64, ink: &str, quiet: &str) -> String {
    let (units, sentence) = (units(font), Run::of(font, "Sphinx of black quartz, judge my vow.", 0.0));
    let (mut lines, mut at) = (Vec::new(), 556.0);
    for size in [18.0, 26.0, 36.0, 48.0] {
        let scale = (size / units).min(most / sentence.width.max(1.0));
        lines.push(format!(
            r#"<text x="60" y="{}" font-family="Segoe UI, sans-serif" font-size="13" fill="{quiet}">{size}px</text>"#,
            short(at)
        ));
        lines.push(clipped(&sentence, scale, 120.0, at, ink));
        at += (size * 1.48_f64).max(36.0);
    }
    lines.join("\n")
}

/// A large picture of a font with a `headline` in it, its letters, and a sentence in several sizes.
#[must_use]
pub fn poster(font: &Font, headline: &str, is_dark: bool) -> String {
    const WIDE: f64 = 1_200.0;
    const HIGH: f64 = 860.0;
    let Paper {
        ground,
        card,
        line,
        ink,
        quiet,
    } = Paper::of_poster(is_dark);
    let (facts, units, badge) = (&font.facts, units(font), badge(font));
    let headline = Some(trimmed(headline)).filter(|headline| !headline.is_empty());
    let hero = Run::of(font, headline.unwrap_or(&facts.family), 0.0);
    let hero_scale = (1_080.0 / hero.width.max(1.0)).min(130.0 / units);
    let sets = [
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        "abcdefghijklmnopqrstuvwxyz",
        "0123456789  !@#$%&*()+=[]{}?",
    ];
    let sets = sets.map(|set| Run::of(font, set, 0.0));
    let widest = sets.iter().map(|set| set.width).fold(1.0, f64::max);
    let scale = (1_080.0 / widest).min(46.0 / units);

    let text = |x: f64, y: f64, more: &str, color: &str, text: &str| {
        format!(r#"<text x="{x}" y="{y}" {more}fill="{color}">{text}</text>"#)
    };
    let font_of =
        |size: u32, weight: &str| format!(r#"font-family="Segoe UI, sans-serif" font-size="{size}" {weight}"#);
    let rule = |y: f64, width: &str| {
        let right = WIDE - 60.0;
        format!(r#"<line x1="60" y1="{y}" x2="{right}" y2="{y}" stroke="{line}" stroke-width="{width}"/>"#)
    };
    let (wide, bold) = (badge.width + 14.0, font_of(14, r#"font-weight="700" "#));
    let about = format!(
        "Weight {} · {} glyphs · {}",
        facts.weight,
        facts.glyphs,
        xml(&about_of(font))
    );
    let [large, small, digits] = &sets;
    [
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDE}" height="{HIGH}" viewBox="0 0 {WIDE} {HIGH}">"#
        ),
        format!(
            r#"<defs><clipPath id="poster-clip"><rect x="52" y="0" width="{}" height="{HIGH}"/></clipPath></defs>"#,
            WIDE - 104.0
        ),
        format!(r#"<rect width="{WIDE}" height="{HIGH}" fill="{ground}"/>"#),
        format!(
            r#"<rect x="32" y="32" width="{}" height="{}" rx="24" fill="{card}" stroke="{line}" stroke-width="2"/>"#,
            WIDE - 64.0,
            HIGH - 64.0
        ),
        text(
            60.0,
            84.0,
            &font_of(22, r#"font-weight="700" "#),
            ink,
            &format!("{} — {}", xml(&facts.family), xml(&facts.style)),
        ),
        text(60.0, 110.0, &font_of(14, ""), quiet, &about),
        format!(
            r#"<rect x="{}" y="58" width="{wide}" height="32" rx="16" fill="{}"/>"#,
            WIDE - 60.0 - badge.width - 14.0,
            badge.color
        ),
        text(
            WIDE - 60.0 - wide / 2.0,
            79.0,
            &format!(r#"text-anchor="middle" {bold}"#),
            "#ffffff",
            &badge.label,
        ),
        rule(134.0, "1.5"),
        clipped(&hero, hero_scale, 60.0, 272.0, ink),
        rule(312.0, "1"),
        clipped(large, scale, 60.0, 376.0, ink),
        clipped(small, scale, 60.0, 434.0, ink),
        clipped(digits, scale, 60.0, 492.0, quiet),
        rule(518.0, "1"),
        sizes(font, WIDE - 180.0, ink, quiet),
        rule(766.0, "1"),
        text(60.0, 798.0, &font_of(13, ""), quiet, &xml(&footer_of(font))),
        "</svg>".into(),
    ]
    .join("\n")
}

/// What a font can be changed along, or how it is drawn.
fn about_of(font: &Font) -> String {
    let facts = &font.facts;
    if !facts.is_variable() {
        let outlines = match facts.outlines {
            Outlines::TrueType => "TRUETYPE",
            Outlines::Cff => "CFF",
            Outlines::Unknown => "UNKNOWN",
        };
        return format!("{outlines} · UPM {}", js::text(facts.metrics.units));
    }
    let axes = facts.axes.iter().map(|axis| {
        let (least, most) = (js::text(axis.least), js::text(axis.most));
        format!("{} {least}–{most}", axis.tag)
    });
    format!("Axes: {}", axes.collect::<Vec<_>>().join(", "))
}

/// Who has published a font, which scripts it has, and its version, or else its name.
fn footer_of(font: &Font) -> String {
    let facts = &font.facts;
    let scripts: Vec<&str> = facts.scripts.iter().map(|(script, _)| script.name()).collect();
    let parts = [facts.foundry.clone(), scripts.join(", "), facts.version.clone()];
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    let all = [parts.join(" · "), facts.id.clone(), facts.full_name.clone()];
    all.into_iter().find(|text| !text.is_empty()).unwrap_or_default()
}
