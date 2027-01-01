//! Fonts that the tests make up, each with six or seven glyphs: small, and nobody else's. `gold/fonts.json` has what the
//! script of Font Desk 1.0.0 made of the same ones.

#![expect(clippy::cast_possible_truncation, reason = "all that a made-up font has is small")]
#![expect(clippy::cast_possible_wrap, reason = "all that a made-up font has is small")]
#![expect(clippy::cast_sign_loss, reason = "a number below 0 has its bytes all the same")]

use miniz_oxide::deflate::compress_to_vec_zlib;
use std::collections::BTreeMap;
use std::ops::RangeInclusive;

/// What a made-up font is to say of itself.
#[derive(Debug, Clone)]
pub(crate) struct Made {
    /// What it is called.
    pub family: &'static str,
    /// Which of its family it is.
    pub style: &'static str,
    /// How heavy it says it is.
    pub weight: u16,
    /// Whether it leans.
    pub is_italic: bool,
    /// Whether all its letters are as wide as each other.
    pub is_mono: bool,
    /// Who has published it.
    pub foundry: &'static str,
    /// Its license in words, and where that can be read.
    pub license: (&'static str, &'static str),
    /// Which small strokes its letters have: 11 is none.
    pub serif: u8,
    /// Along what it can be changed: the tag, the name, and the least, the usual and the most.
    pub axes: &'static [(&'static str, &'static str, [i32; 3])],
    /// What programs can turn on in it.
    pub features: &'static [&'static str],
    /// The letters that it has beside those of English, each of which is drawn as an "A".
    pub letters: &'static [RangeInclusive<i32>],
}

impl Default for Made {
    fn default() -> Self {
        Self {
            family: "Aurora Sans",
            style: "Regular",
            weight: 400,
            is_italic: false,
            is_mono: false,
            foundry: "Aurora Foundry",
            license: (
                "This Font Software is licensed under the SIL Open Font License, Version 1.1.",
                "https://scripts.sil.org/OFL",
            ),
            serif: 11,
            axes: &[],
            features: &[],
            letters: &[],
        }
    }
}

/// Writes numbers as fonts have them.
#[derive(Default)]
struct Writes(Vec<u8>);

impl Writes {
    fn all(&mut self, bytes: &[u8]) -> &mut Self {
        self.0.extend_from_slice(bytes);
        self
    }

    fn one(&mut self, number: i32) -> &mut Self {
        self.all(&[number as u8])
    }

    fn two(&mut self, numbers: &[i32]) -> &mut Self {
        for number in numbers {
            self.all(&(*number as u16).to_be_bytes());
        }
        self
    }

    fn four(&mut self, numbers: &[u32]) -> &mut Self {
        for number in numbers {
            self.all(&number.to_be_bytes());
        }
        self
    }

    /// Fills it up to a multiple of `each`.
    fn fill(&mut self, each: usize) -> &mut Self {
        self.0.resize(self.0.len().next_multiple_of(each), 0);
        self
    }

    /// What was written, and it begins anew.
    fn done(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0)
    }
}

/// A place that a line goes through, or only bends towards.
type Place = (i32, i32, bool);

const fn on(x: i32, y: i32) -> Place {
    (x, y, true)
}

const fn off(x: i32, y: i32) -> Place {
    (x, y, false)
}

/// A glyph with these lines of its own.
fn drawn(lines: &[&[Place]]) -> Vec<u8> {
    let places = lines.concat();
    let across: Vec<i32> = places.iter().map(|place| place.0).collect();
    let up: Vec<i32> = places.iter().map(|place| place.1).collect();
    let least = |sides: &[i32]| sides.iter().copied().min().unwrap_or(0);
    let most = |sides: &[i32]| sides.iter().copied().max().unwrap_or(0);
    let mut glyph = Writes::default();
    glyph.two(&[lines.len() as i32, least(&across), least(&up), most(&across), most(&up)]);
    let mut count = 0;
    for line in lines {
        count += line.len() as i32;
        glyph.two(&[count - 1]);
    }
    glyph.two(&[0]);
    for (_, _, is_on) in &places {
        glyph.one((*is_on).into());
    }
    for sides in [across, up] {
        let mut before = 0;
        for side in sides {
            glyph.two(&[side - before]);
            before = side;
        }
    }
    glyph.fill(2).done()
}

/// A glyph of the two others `base` and `accent`, of which that is a quarter as large, and above it.
fn composed(base: i32, accent: i32) -> Vec<u8> {
    let mut glyph = Writes::default();
    glyph.two(&[-1, 60, 0, 580, 900]);
    glyph.two(&[0x23, base, 0, 0]);
    glyph.two(&[0x0b, accent, 180, 740, 0x1000]);
    glyph.fill(2).done()
}

/// What a font has for whoever searches `count` things of `each` bytes by halves: how many bytes the largest power of two
/// of them has, which power that is, and the rest.
fn halves(count: usize, each: i32) -> [i32; 3] {
    let power = count.ilog2() as i32;
    let most = each << power;
    [most, power, count as i32 * each - most]
}

/// Which glyph each character has.
fn cmap(glyphs: &BTreeMap<i32, i32>) -> Vec<u8> {
    let mut parts: Vec<[i32; 3]> = Vec::new();
    for (character, glyph) in glyphs {
        let more = (glyph - character) & 0xffff;
        match parts.last_mut() {
            Some(part) if part[1] + 1 == *character && part[2] == more => part[1] = *character,
            _ => parts.push([*character, *character, more]),
        }
    }
    parts.push([0xffff, 0xffff, 1]);
    let count = parts.len();
    let [range, power, rest] = halves(count, 2);
    let list = |nth: usize| parts.iter().map(|part| part[nth]).collect::<Vec<_>>();
    let mut table = Writes::default();
    table.two(&[0, 1, 3, 1]).four(&[12]);
    table.two(&[4, 16 + count as i32 * 8, 0, count as i32 * 2, range, power, rest]);
    table
        .two(&list(1))
        .two(&[0])
        .two(&list(0))
        .two(&list(2))
        .two(&vec![0; count]);
    table.done()
}

/// What it says of itself, by the numbers of that.
fn names(texts: &[(i32, String)]) -> Vec<u8> {
    let texts = texts.iter().filter(|(_, text)| !text.is_empty());
    let texts: Vec<(i32, Vec<u8>)> = texts
        .map(|(number, text)| (*number, text.encode_utf16().flat_map(u16::to_be_bytes).collect()))
        .collect();
    let mut table = Writes::default();
    table.two(&[0, texts.len() as i32, 6 + texts.len() as i32 * 12]);
    let mut at = 0;
    for (number, text) in &texts {
        table.two(&[3, 1, 0x409, *number, text.len() as i32, at]);
        at += text.len() as i32;
    }
    for (_, text) in &texts {
        table.all(text);
    }
    table.done()
}

/// A font of these tables, which begins with `kind`.
fn whole(kind: u32, tables: &BTreeMap<&str, Vec<u8>>) -> Vec<u8> {
    let count = tables.len();
    let mut font = Writes::default();
    font.four(&[kind]).two(&[count as i32]).two(&halves(count, 16));
    let mut at = 12 + count * 16;
    for (tag, table) in tables {
        font.all(tag.as_bytes()).four(&[0, at as u32, table.len() as u32]);
        at += table.len().next_multiple_of(4);
    }
    for table in tables.values() {
        font.all(table).fill(4);
    }
    font.done()
}

impl Made {
    /// The tables that it has however its glyphs are written, of which there are so many.
    fn tables(&self, count: usize, is_cff: bool) -> BTreeMap<&'static str, Vec<u8>> {
        let mut tables = BTreeMap::new();
        let mut table = Writes::default();
        let (weight, is_bold) = (i32::from(self.weight), self.weight >= 700);

        table
            .four(&[0x1_0000, 0x1_0000, 0, 0x5f0f_3cf5])
            .two(&[0, 1_000])
            .four(&[0; 4]);
        let look = i32::from(is_bold) | (i32::from(self.is_italic) << 1);
        tables.insert("head", table.two(&[50, -180, 620, 780, look, 8, 2, 0, 0]).done());

        table
            .four(&[0x1_0000])
            .two(&[800, -200, 100, 650, 40, 40, 600, 1, 0, 0, 0, 0, 0, 0, 0]);
        tables.insert("hhea", table.two(&[count as i32]).done());

        let widths = [600, 300, 650, 540, 560, 600, 650].into_iter().enumerate().take(count);
        for (glyph, width) in widths {
            let is_mono = self.is_mono && (1..5).contains(&glyph);
            table.two(&[if is_mono { 600 } else { width }, 40]);
        }
        tables.insert("hmtx", table.done());

        if is_cff {
            table.four(&[0x5000]).two(&[count as i32]);
        } else {
            table.four(&[0x1_0000]).two(&[count as i32]).two(&[0; 13]);
        }
        tables.insert("maxp", table.done());

        table.two(&[4, 580, weight, 5, 0]).two(&[0; 11]);
        table
            .all(&[2, self.serif, 5, if self.is_mono { 9 } else { 3 }])
            .all(&[0; 6])
            .four(&[0; 4])
            .all(b"GLNT");
        let is_plain = weight == 400 && !self.is_italic;
        let look = i32::from(self.is_italic) | (i32::from(is_bold) << 5) | (i32::from(is_plain) << 6);
        table.two(&[look, 0x20, 0x7e, 800, -200, 100, 820, 220]).four(&[1, 0]);
        tables.insert("OS/2", table.two(&[520, 720, 0, 0x20, 0]).done());

        let angle = if self.is_italic { -11 * 65_536_i32 } else { 0 };
        table.four(&[0x3_0000, angle as u32]).two(&[-100, 50]);
        tables.insert("post", table.four(&[self.is_mono.into(), 0, 0, 0, 0]).done());

        tables.insert("cmap", cmap(&self.glyphs(count)));
        tables.insert("name", names(&self.texts()));
        if !self.axes.is_empty() {
            table.two(&[1, 0, 16, 2, self.axes.len() as i32, 20, 0, 0]);
            for (nth, (tag, _, sizes)) in self.axes.iter().enumerate() {
                table
                    .all(tag.as_bytes())
                    .four(&sizes.map(|size| (size * 65_536) as u32));
                table.two(&[0, 256 + nth as i32]);
            }
            tables.insert("fvar", table.done());
        }
        if !self.features.is_empty() {
            table.two(&[1, 0, 0, 10, 0, self.features.len() as i32]);
            for tag in self.features {
                table.all(tag.as_bytes()).two(&[0]);
            }
            tables.insert("GSUB", table.done());
        }
        tables
    }

    fn texts(&self) -> Vec<(i32, String)> {
        let (family, style) = (self.family.to_owned(), self.style.to_owned());
        let mut texts = vec![
            (0, format!("Copyright 2026 {}", self.foundry)),
            (1, family.clone()),
            (2, style.clone()),
            (4, format!("{family} {style}")),
            (5, "Version 2.100".into()),
            (6, format!("{}-{}", family.replace(' ', ""), style.replace(' ', ""))),
            (8, self.foundry.into()),
            (9, "Ada Lovelace".into()),
            (13, self.license.0.into()),
            (14, self.license.1.into()),
            (16, family),
            (17, style),
        ];
        let axes = self.axes.iter().enumerate();
        texts.extend(axes.map(|(nth, (_, name, _))| (256 + nth as i32, (*name).to_owned())));
        texts
    }

    /// Which glyph each character has: large letters an "A", most others an "a".
    fn glyphs(&self, count: usize) -> BTreeMap<i32, i32> {
        let mut glyphs: BTreeMap<i32, i32> = (0x21..=0x7e).map(|character| (character, 3)).collect();
        glyphs.extend((0x41..=0x5a).map(|character| (character, 2)));
        glyphs.extend([(0x20, 1), (0x67, 4), (0x30, 5)]);
        if count > 6 {
            glyphs.insert(0xc1, 6);
        }
        for letters in self.letters {
            glyphs.extend(letters.clone().map(|character| (character, 2)));
        }
        glyphs
    }

    /// The font with its glyphs as TrueType has them: lines, curves with one place beside them, and one of two others.
    #[must_use]
    pub(crate) fn ttf(&self) -> Vec<u8> {
        let glyphs = [
            drawn(&[&[on(80, 0), on(80, 700), on(520, 700), on(520, 0)]]),
            Vec::new(),
            drawn(&[
                &[
                    on(60, 0),
                    on(320, 720),
                    on(580, 0),
                    on(480, 0),
                    on(420, 200),
                    on(220, 200),
                    on(160, 0),
                ],
                &[on(250, 290), on(390, 290), on(320, 520)],
            ]),
            drawn(&[&[off(100, 260), off(100, 520), off(440, 520), on(440, 0), off(100, 0)]]),
            drawn(&[&[on(90, -160), on(90, 500), on(460, 500), on(460, -160)]]),
            drawn(&[&[on(100, 0), on(100, 700), on(500, 700), on(500, 0)]]),
            composed(2, 0),
        ];
        let (mut drawings, mut places) = (Vec::new(), Writes::default());
        for glyph in &glyphs {
            places.two(&[drawings.len() as i32 / 2]);
            drawings.extend_from_slice(glyph);
        }
        places.two(&[drawings.len() as i32 / 2]);
        let mut tables = self.tables(glyphs.len(), false);
        tables.insert("glyf", drawings);
        tables.insert("loca", places.done());
        whole(0x1_0000, &tables)
    }

    /// The font with its glyphs as PostScript has them: with two places beside each curve.
    #[must_use]
    pub(crate) fn otf(&self) -> Vec<u8> {
        let (name, none) = (list(&[b"AuroraOTF"]), list(&[]));
        // The list with what the font says at first has 13 bytes, and the glyphs come behind it.
        let at = 4 + name.len() + 13 + none.len() * 2;
        let first = Writes::default().one(29).four(&[at as u32]).one(17).done();
        let square = steps(&[(&[100, 0], 21), (&[0, 700], 5), (&[400, 0], 5), (&[0, -700], 5)]);
        let round = steps(&[
            (&[80, 0], 21),
            (&[0, 320, 140, 700, 260, 700], 8),
            (&[120, 0, 260, -380, 260, -700], 8),
        ]);
        let glyphs = list(&[&square, &steps(&[]), &round, &round, &square, &square]);
        let drawings = [vec![1, 0, 4, 1], name, list(&[&first]), none.clone(), none, glyphs].concat();
        let mut tables = self.tables(6, true);
        tables.insert("CFF ", drawings);
        whole(0x4f54_544f, &tables)
    }
}

/// A list as PostScript fonts have it, in which two bytes say where each thing ends.
fn list(items: &[&[u8]]) -> Vec<u8> {
    let mut list = Writes::default();
    list.two(&[items.len() as i32]);
    if items.is_empty() {
        return list.done();
    }
    let mut end = 1;
    list.one(2).two(&[end]);
    for item in items {
        end += item.len() as i32;
        list.two(&[end]);
    }
    list.all(&items.concat()).done()
}

/// A glyph in such a font: numbers, and what is done with them. 21 goes to a place, 5 draws a line, 8 a curve.
fn steps(steps: &[(&[i32], i32)]) -> Vec<u8> {
    let mut glyph = Writes::default();
    for (numbers, does) in steps {
        for number in *numbers {
            glyph.one(28).two(&[*number]);
        }
        glyph.one(*does);
    }
    glyph.one(14).done()
}

/// Where the tables of a `font` are said to be: 16 bytes for each.
fn places(font: &[u8]) -> &[[u8; 16]] {
    font[12..12 + usize::from(font[5]) * 16].as_chunks().0
}

/// These fonts in one file.
#[must_use]
pub(crate) fn collection(fonts: &[Vec<u8>]) -> Vec<u8> {
    let mut file = Writes::default();
    file.all(b"ttcf").four(&[0x1_0000, fonts.len() as u32]);
    let mut at = (12 + fonts.len() * 4) as u32;
    let mut begins = Vec::new();
    for font in fonts {
        file.four(&[at]);
        begins.push(at);
        at += font.len().next_multiple_of(4) as u32;
    }
    for (font, begins) in fonts.iter().zip(begins) {
        // Each says where its tables are in the whole file.
        let mut moved = font[..12].to_vec();
        for place in places(font) {
            let own = u32::from_be_bytes([place[8], place[9], place[10], place[11]]);
            moved.extend_from_slice(&place[..8]);
            moved.extend_from_slice(&(own + begins).to_be_bytes());
            moved.extend_from_slice(&place[12..]);
        }
        let rest = &font[moved.len()..];
        file.all(&moved).all(rest).fill(4);
    }
    file.done()
}

/// The `font` as web pages had it first, with each of its tables packed.
#[must_use]
pub(crate) fn woff(font: &[u8]) -> Vec<u8> {
    let number = |place: &[u8; 16], at: usize| {
        u32::from_be_bytes([place[at], place[at + 1], place[at + 2], place[at + 3]]) as usize
    };
    let tables = places(font).iter().map(|place| {
        let own = &font[number(place, 8)..number(place, 8) + number(place, 12)];
        let packed = compress_to_vec_zlib(own, 6);
        let stored = if packed.len() < own.len() { packed } else { own.to_vec() };
        (&place[..4], own.len() as u32, stored)
    });
    let tables: Vec<(&[u8], u32, Vec<u8>)> = tables.collect();
    let begins = 44 + tables.len() * 20;
    let size: usize = tables
        .iter()
        .map(|(_, _, stored)| stored.len().next_multiple_of(4))
        .sum();
    let mut file = Writes::default();
    file.all(b"wOFF").all(&font[..4]).four(&[(begins + size) as u32]);
    file.two(&[tables.len() as i32, 0])
        .four(&[font.len() as u32])
        .two(&[1, 0])
        .four(&[0; 5]);
    let mut at = begins as u32;
    for (tag, own, stored) in &tables {
        file.all(tag).four(&[at, stored.len() as u32, *own, 0]);
        at += stored.len().next_multiple_of(4) as u32;
    }
    for (_, _, stored) in &tables {
        file.all(stored).fill(4);
    }
    file.done()
}
