//! What a font says of itself: its names, how heavy it is, what it can do, and which scripts it has.

use super::bytes::{Part, Tag, byte, fixed_at, i16_at, u16_at, u32_at};
use super::cmap::Cmap;
use super::container::{Container, Format, Outlines};
use super::license::License;
use super::search::{attribute, element, has, has_close};
use glint_plugin::js;
use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::say;
use std::collections::{BTreeMap, BTreeSet};

/// The writing systems that are looked for, each with characters that stand for it. A font has one that has a third of
/// them.
#[rustfmt::skip]
const SCRIPTS: [(Script, &[(u32, u32)]); 10] = [
    (Script::Latin, &[(0x41, 0x5a), (0x61, 0x7a)]),
    (Script::LatinExtended, &[
        (0xc0, 0xc0), (0xc4, 0xc4), (0xc7, 0xc7), (0xc9, 0xc9), (0xd1, 0xd1), (0xd6, 0xd6), (0xdc, 0xdc), (0xdf, 0xe0),
        (0xe4, 0xe4), (0xe7, 0xe7), (0xe9, 0xe9), (0xf1, 0xf1), (0xf6, 0xf6), (0xfc, 0xfc), (0x104, 0x104),
        (0x11e, 0x11e), (0x130, 0x130), (0x141, 0x141), (0x15e, 0x15e),
    ]),
    (Script::Greek, &[(0x391, 0x3a1), (0x3b1, 0x3c9)]),
    (Script::Cyrillic, &[(0x410, 0x44f)]),
    (Script::Arabic, &[(0x627, 0x64a)]),
    (Script::Hebrew, &[(0x5d0, 0x5ea)]),
    (Script::Devanagari, &[(0x905, 0x939)]),
    (Script::Thai, &[(0xe01, 0xe2e)]),
    (Script::Cjk, &[
        (0x4e00, 0x4e01), (0x4e03, 0x4e03), (0x4e09, 0x4e0b), (0x4e2d, 0x4e2d), (0x4eba, 0x4eba), (0x5927, 0x5927),
        (0x5c0f, 0x5c0f), (0x6587, 0x6587), (0x65e5, 0x65e5), (0x6708, 0x6708), (0x6c34, 0x6c34), (0x6c38, 0x6c38),
        (0x751f, 0x751f),
    ]),
    (Script::Symbols, &[
        (0x2022, 0x2022), (0x20ac, 0x20ac), (0x2190, 0x2193), (0x221e, 0x221e), (0x2248, 0x2248), (0x2260, 0x2260),
        (0x2264, 0x2265), (0x2713, 0x2713),
    ]),
];

/// How much of a script's characters a font has to have, of 100.
const ENOUGH: f64 = 35.0;

/// A writing system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Script {
    /// A to Z.
    Latin,
    /// Its letters with marks, as other languages have them.
    LatinExtended,
    /// Greek.
    Greek,
    /// Cyrillic.
    Cyrillic,
    /// Arabic.
    Arabic,
    /// Hebrew.
    Hebrew,
    /// That of Hindi.
    Devanagari,
    /// Thai.
    Thai,
    /// Chinese, Japanese and Korean characters.
    Cjk,
    /// Arrows and signs of mathematics.
    Symbols,
}

impl Script {
    /// What it is called.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Latin => "Latin",
            Self::LatinExtended => "Latin Extended",
            Self::Greek => "Greek",
            Self::Cyrillic => "Cyrillic",
            Self::Arabic => "Arabic",
            Self::Hebrew => "Hebrew",
            Self::Devanagari => "Devanagari",
            Self::Thai => "Thai",
            Self::Cjk => "CJK",
            Self::Symbols => "Symbols & Arrows",
        }
    }
}

/// What kind of letters a font has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    /// Without the small strokes at their ends.
    Sans,
    /// With them.
    Serif,
    /// All of them as wide as each other.
    Mono,
    /// For large words.
    Display,
    /// As by hand.
    Script,
    /// Signs and no letters.
    Symbol,
    /// None of those.
    Other,
}

impl Class {
    /// What it is called.
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Self::Sans => say!("Sans-serif"),
            Self::Serif => say!("Serif"),
            Self::Mono => say!("Monospace"),
            Self::Display => say!("Display"),
            Self::Script => say!("Script"),
            Self::Symbol => say!("Symbol"),
            Self::Other => say!("Other"),
        }
    }
}

/// What a weight is called, from 100 to 900.
#[must_use]
pub fn weight_name(weight: u16) -> String {
    match weight {
        ..=150 => say!("Thin"),
        151..=250 => say!("Extra Light"),
        251..=350 => say!("Light"),
        351..=450 => say!("Regular"),
        451..=550 => say!("Medium"),
        551..=650 => say!("Semi Bold"),
        651..=750 => say!("Bold"),
        751..=850 => say!("Extra Bold"),
        _ => say!("Black"),
    }
}

/// Along what a variable font can be changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    /// What programs call it: "wght".
    pub tag: String,
    /// What people do.
    pub name: String,
    /// The least that it can be.
    pub least: f64,
    /// What it is unless somebody says something else.
    pub usual: f64,
    /// And the most.
    pub most: f64,
}

/// How high its letters are, in its own units.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Metrics {
    /// How many of them make the size of a letter.
    pub units: f64,
    /// How far up the letters go.
    pub ascender: f64,
    /// How far down, which is below 0.
    pub descender: f64,
    /// How high an "x" is, if the font says so.
    pub x_height: Option<f64>,
    /// The same for an "H".
    pub cap_height: Option<f64>,
}

/// All that a font says of itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// What kind of file it is in.
    pub format: Format,
    /// How its drawings are written.
    pub outlines: Outlines,
    /// How many fonts there are in the file.
    pub faces: usize,
    /// How many bytes the file has.
    pub size: f64,
    /// How many the font has without being packed.
    pub unpacked: f64,
    /// What it is called with all that belong to it: "Inter".
    pub family: String,
    /// Which of them it is: "Bold Italic".
    pub style: String,
    /// Both.
    pub full_name: String,
    /// What programs call it.
    pub id: String,
    /// Which version it is.
    pub version: String,
    /// Who has drawn it.
    pub designer: String,
    /// Who has published it.
    pub foundry: String,
    /// Whose it is.
    pub copyright: String,
    /// Under which license it is.
    pub license: License,
    /// How heavy it is, from 100 to 900.
    pub weight: u16,
    /// Whether it leans.
    pub is_italic: bool,
    /// Whether all its letters are as wide as each other.
    pub is_mono: bool,
    /// What kind of letters it has.
    pub class: Class,
    /// How many glyphs it has.
    pub glyphs: usize,
    /// How high its letters are.
    pub metrics: Metrics,
    /// Along what it can be changed. Only a variable font has any.
    pub axes: Vec<Axis>,
    /// What programs can turn on in it: "liga", "smcp".
    pub features: Vec<String>,
    /// The scripts that it has, each with how much of it, of 100.
    pub scripts: Vec<(Script, f64)>,
}

impl Facts {
    /// Whether it can be changed along an axis.
    #[must_use]
    pub fn is_variable(&self) -> bool {
        !self.axes.is_empty()
    }

    /// Whether it has this script.
    #[must_use]
    pub fn has(&self, script: Script) -> bool {
        self.scripts.iter().any(|(own, _)| *own == script)
    }

    /// What the font in `container` says, which has these characters. It is called `name` where it says nothing of that.
    #[must_use]
    pub(super) fn of(container: &Container, characters: &Cmap, name: &str) -> Self {
        let table = |name: &[u8; 4]| container.table(*name).unwrap_or_else(|| Part::from(Vec::new()));
        let (head, hhea) = (Head::read(&table(b"head")), Hhea::read(&table(b"hhea")));
        let (windows, post) = (Os2::read(&table(b"OS/2")), Post::read(&table(b"post")));
        let texts = names_in(&table(b"name"));
        let named = |number: u16| texts.get(&number).cloned().unwrap_or_default();
        let or = |one: String, other: &dyn Fn() -> String| if one.is_empty() { other() } else { one };
        let xml = container.about.as_str();

        let family = or(or(named(16), &|| named(1)), &|| name.to_owned());
        let style = or(or(named(17), &|| named(2)), &|| "Regular".to_owned());
        let full_name = or(named(4), &|| trimmed(&format!("{family} {style}")).to_owned());
        let foundry = or(named(8), &|| {
            js::first(&attribute(xml, "vendor", "name"), 160).to_owned()
        });
        let copyright = or(named(0), &|| js::first(&element(xml, "copyright"), 300).to_owned());
        let license = or(named(13), &|| js::first(&element(xml, "license"), 300).to_owned());
        let address = or(named(14), &|| {
            js::first(&attribute(xml, "license", "url"), 160).to_owned()
        });
        let leans = ["italic", "oblique"]
            .iter()
            .any(|word| style.to_lowercase().contains(word));
        let is_mono = post.is_fixed || windows.look[2] == 9;
        let axes = axes_in(&table(b"fvar"), &texts);
        let typo = |own: Option<i16>, is_it: fn(i16) -> bool, other: f64| {
            own.filter(|own| is_it(*own)).map_or(other, f64::from)
        };
        Self {
            format: container.format,
            outlines: container.outlines,
            faces: container.faces,
            size: container.size,
            unpacked: container.unpacked,
            license: License::of(&format!("{license}\n{address}\n{xml}"), &copyright),
            weight: windows.weight,
            is_italic: windows.is_italic || head.is_italic || post.angle.abs() >= 1.0 || leans,
            is_mono,
            class: class_of(is_mono, windows.look, &family, characters),
            glyphs: u16_at(&table(b"maxp"), 4).map_or(0, usize::from),
            metrics: Metrics {
                units: head.units,
                ascender: typo(windows.ascender, |own| own > 0, hhea.ascender),
                descender: typo(windows.descender, |own| own < 0, hhea.descender),
                x_height: windows.x_height,
                cap_height: windows.cap_height,
            },
            features: features_in(&[table(b"GSUB"), table(b"GPOS")]),
            scripts: scripts_in(characters),
            id: named(6),
            version: without_word(&named(5)),
            designer: named(9),
            family,
            style,
            full_name,
            foundry,
            copyright,
            axes,
        }
    }
}

/// What "Version 1.0" says without the word.
fn without_word(version: &str) -> String {
    let rest = version.get(..7).filter(|word| word.eq_ignore_ascii_case("version"));
    let rest = rest.and_then(|_| version.get(7..)).unwrap_or_default();
    let number = rest.trim_start_matches(is_space);
    if number.len() < rest.len() { number } else { version }.to_owned()
}

/// What goes for all glyphs.
pub(super) struct Head {
    /// How many units make the size of a letter.
    pub(super) units: f64,
    /// Whether four bytes say where each drawing is, and not two.
    pub(super) is_long: bool,
    is_italic: bool,
}

impl Head {
    pub(super) fn read(table: &[u8]) -> Self {
        if table.len() < 54 {
            return Self {
                units: 1_000.0,
                is_long: true,
                is_italic: false,
            };
        }
        let units = u16_at(table, 18).filter(|units| *units > 0);
        Self {
            units: units.map_or(1_000.0, f64::from),
            is_long: i16_at(table, 50) == Some(1),
            is_italic: u16_at(table, 44).is_some_and(|style| style & 2 != 0),
        }
    }
}

/// How high the lines are, and how many glyphs say how wide they are.
pub(super) struct Hhea {
    ascender: f64,
    descender: f64,
    /// All after them are as wide as the last one.
    pub(super) widths: usize,
}

impl Hhea {
    pub(super) fn read(table: &[u8]) -> Self {
        if table.len() < 36 {
            return Self {
                ascender: 800.0,
                descender: -200.0,
                widths: 1,
            };
        }
        let side = |at: usize| i16_at(table, at).map_or(0.0, f64::from);
        Self {
            ascender: side(4),
            descender: side(6),
            widths: u16_at(table, 34).map_or(1, usize::from).max(1),
        }
    }
}

/// What Windows wants to know of a font.
struct Os2 {
    weight: u16,
    is_italic: bool,
    /// What its letters look like: the kind, and then the strokes at their ends and how wide they are (PANOSE).
    look: [u8; 3],
    ascender: Option<i16>,
    descender: Option<i16>,
    x_height: Option<f64>,
    cap_height: Option<f64>,
}

impl Os2 {
    fn read(table: &[u8]) -> Self {
        if table.len() < 68 {
            return Self {
                weight: 400,
                is_italic: false,
                look: [0; 3],
                ascender: None,
                descender: None,
                x_height: None,
                cap_height: None,
            };
        }
        let is_new = u16_at(table, 0).is_some_and(|version| version >= 2);
        let height = |at: usize| {
            let height = i16_at(table, at).filter(|height| is_new && *height != 0);
            height.map(f64::from)
        };
        Self {
            weight: u16_at(table, 4).filter(|weight| *weight > 0).unwrap_or(400),
            is_italic: u16_at(table, 62).is_some_and(|style| style & 0x201 != 0),
            look: [32, 33, 35].map(|at| byte(table, at).unwrap_or(0)),
            ascender: i16_at(table, 68),
            descender: i16_at(table, 70),
            x_height: height(86),
            cap_height: height(88),
        }
    }
}

/// How the letters stand.
struct Post {
    is_fixed: bool,
    angle: f64,
}

impl Post {
    fn read(table: &[u8]) -> Self {
        let is_there = table.len() >= 16;
        Self {
            is_fixed: is_there && u32_at(table, 12) != Some(0),
            angle: fixed_at(table, 4).filter(|_| is_there).unwrap_or(0.0),
        }
    }
}

/// The names in the table, by their numbers. There can be several of one: the best is the one for Windows in English.
fn names_in(table: &[u8]) -> BTreeMap<u16, String> {
    let mut names: BTreeMap<u16, (u8, String)> = BTreeMap::new();
    let count = u16_at(table, 2).map_or(0, usize::from);
    let texts = u16_at(table, 4).map_or(0, usize::from);
    if table.len() < 6 + count * 12 || texts > table.len() {
        return BTreeMap::new();
    }
    for entry in table.get(6..6 + count * 12).unwrap_or_default().as_chunks::<12>().0 {
        let part = |nth: usize| u16_at(entry, nth * 2).unwrap_or(0);
        let (platform, encoding, language, number) = (part(0), part(1), part(2), part(3));
        let (length, from) = (usize::from(part(4)), texts + usize::from(part(5)));
        let Some(bytes) = table.get(from..from + length).filter(|bytes| !bytes.is_empty()) else {
            continue;
        };
        let wide = || {
            let units = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes(*pair));
            let text = char::decode_utf16(units).map(|sign| sign.unwrap_or(char::REPLACEMENT_CHARACTER));
            text.collect::<String>()
        };
        let (worth, text) = match (platform, encoding) {
            (3, 1 | 10) => (if language == 0x409 { 100 } else { 80 }, wide()),
            (0, _) => (90, wide()),
            (1, 0) => {
                let text = bytes.iter().copied().map(char::from).collect();
                (if language == 0 { 60 } else { 40 }, text)
            }
            _ => continue,
        };
        let text = text.replace('\0', "");
        let text = trimmed(&text);
        if !text.is_empty() && names.get(&number).is_none_or(|(before, _)| worth > *before) {
            names.insert(number, (worth, text.to_owned()));
        }
    }
    names.into_iter().map(|(number, (_, text))| (number, text)).collect()
}

/// The axes in the table of a variable font.
fn axes_in(table: &[u8], names: &BTreeMap<u16, String>) -> Vec<Axis> {
    let part = |nth: usize| u16_at(table, nth * 2).map_or(0, usize::from);
    let (at, count, size) = (part(2), part(4), part(5));
    if table.len() < 16 || size < 20 || at + count * size > table.len() {
        return Vec::new();
    }
    let axes = (0..count).filter_map(|nth| {
        let axis = table.get(at + nth * size..)?;
        let tag = Tag::at(axis, 0)?.text();
        let number = |at: usize| fixed_at(axis, at).map(|number| js::round(number * 100.0) / 100.0);
        let name = u16_at(axis, 18).and_then(|name| names.get(&name).cloned());
        Some(Axis {
            name: name.unwrap_or_else(|| axis_name(&tag).to_owned()),
            least: number(4)?,
            usual: number(8)?,
            most: number(12)?,
            tag,
        })
    });
    axes.collect()
}

/// What an axis is called that the font has no name for.
fn axis_name(tag: &str) -> &str {
    match tag {
        "wght" => "Weight",
        "wdth" => "Width",
        "opsz" => "Optical Size",
        "slnt" => "Slant",
        "ital" => "Italic",
        "GRAD" => "Grade",
        other => other,
    }
}

/// What programs can turn on in a font, as its two tables of that list it.
fn features_in(tables: &[Part]) -> Vec<String> {
    let mut features = BTreeSet::new();
    for table in tables {
        let list = u16_at(table, 6)
            .filter(|at| *at > 0 && table.len() >= 10)
            .map_or(0, usize::from);
        if list == 0 {
            continue;
        }
        let count = u16_at(table, list).map_or(0, usize::from).min(512);
        let entries = table
            .get(list + 2..)
            .unwrap_or_default()
            .as_chunks::<6>()
            .0
            .iter()
            .take(count);
        for tag in entries.filter_map(|entry| Tag::at(entry, 0)) {
            if tag.0.iter().all(|sign| sign.is_ascii_alphanumeric() || *sign == b' ') {
                features.insert(tag.text().trim().to_owned());
            }
        }
    }
    features.into_iter().collect()
}

/// The scripts of which a font has enough characters, each with how much of it.
fn scripts_in(characters: &Cmap) -> Vec<(Script, f64)> {
    let scripts = SCRIPTS.iter().map(|(script, parts)| {
        let all = || parts.iter().flat_map(|(first, last)| *first..=*last);
        let there = all().filter(|character| characters.glyph(*character) > 0).count();
        let share = glint_num::nearest_f64(there) / glint_num::nearest_f64(all().count());
        (*script, js::round(share * 100.0))
    });
    scripts.filter(|(_, share)| *share >= ENOUGH).collect()
}

/// What kind of letters a font has: by what it says they look like, or else by what it is called.
fn class_of(is_mono: bool, [kind, strokes, width]: [u8; 3], family: &str, characters: &Cmap) -> Class {
    const MONO: [&str; 7] = ["mono", "code", "console", "consolas", "courier", "fixed", "terminal"];
    const SCRIPT: [&str; 5] = ["script", "hand", "cursive", "brush", "callig"];
    const DISPLAY: [&str; 4] = ["display", "poster", "blackletter", "stencil"];
    const SERIF: [&str; 9] = [
        "serif",
        "times",
        "garamond",
        "georgia",
        "baskerville",
        "cambria",
        "palatino",
        "merriweather",
        "playfair",
    ];
    const SANS: [&str; 11] = [
        "sans",
        "inter",
        "roboto",
        "segoe",
        "arial",
        "helvetica",
        "calibri",
        "fira",
        "alexandria",
        "readex",
        "bahnschrift",
    ];
    let family = family.to_lowercase();
    let is_called = |words: &[&str]| words.iter().any(|word| has(&family, &[word]));
    let has_letters = || [0x41, 0x61, 0x627].iter().any(|letter| characters.glyph(*letter) > 0);
    if is_mono || width == 9 || is_called(&MONO) {
        Class::Mono
    } else if kind == 3 || is_called(&SCRIPT) {
        Class::Script
    } else if kind == 5 || !has_letters() {
        Class::Symbol
    } else if kind == 4 || is_called(&DISPLAY) {
        Class::Display
    } else if kind == 2 && (11..=13).contains(&strokes) {
        Class::Sans
    } else if (kind == 2 && (2..=10).contains(&strokes)) || is_called(&SERIF) {
        Class::Serif
    } else if is_called(&SANS) || has_close(&family, &["open", "sans"]) {
        Class::Sans
    } else {
        Class::Other
    }
}
