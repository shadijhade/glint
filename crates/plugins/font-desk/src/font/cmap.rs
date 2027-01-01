//! Which glyph of a font draws which character: its table `cmap`.

use super::bytes::{Part, i16_at, size_at, u16_at, u32_at};

/// The most characters of a font that are gone through, and the most parts of a list of them.
const MOST: usize = 65_536;

/// The characters that a font has.
#[derive(Debug, Default)]
pub(super) struct Cmap {
    list: List,
}

/// The ways in which a font can list them, of which one is read.
#[derive(Debug, Default)]
enum List {
    #[default]
    None,
    /// A glyph for each of 256.
    Bytes(Part),
    /// Parts of up to 65,536 characters, each with what is to be added to them.
    Parts(Part),
    /// Glyphs for those from this one on.
    Row(Part, u32),
    /// Parts of all characters that there are: their first and their last one, and the glyph of the first.
    Groups(Vec<[u32; 3]>),
}

/// How good it is to have a list that is for this `platform` and `encoding` and written in this `format`.
const fn worth(platform: u16, encoding: u16, format: u16) -> u32 {
    match (platform, encoding, format) {
        // All of Unicode.
        (3, 10, 12) | (0, 4, 12) => 100,
        (3, 10, _) | (0, 4, _) => 70,
        // Its first 65,536 characters.
        (3, 1, 12) | (0, 3, 12) => 95,
        (3, 1, 4) | (0, 3, 4) => 90,
        (3, 1, _) | (0, 3, _) => 50,
        // Signs of a font's own, as Wingdings has.
        (3, 0, 4) => 60,
        (3, 0, _) => 30,
        (0, _, 4) => 85,
        (0, _, 6) => 40,
        (0, _, _) => 20,
        // The Mac before Unicode.
        (1, 0, 0 | 6) => 15,
        (1, 0, _) => 10,
        _ => 0,
    }
}

impl Cmap {
    /// The characters that this table lists.
    #[must_use]
    pub(super) fn read(table: Option<&Part>) -> Self {
        let list = table.and_then(list_in).unwrap_or_default();
        Self { list }
    }

    /// The number of the glyph that draws `character`. 0 is that of a character that the font hasn't got.
    #[must_use]
    pub(super) fn glyph(&self, character: u32) -> usize {
        let glyph = match &self.list {
            List::None => None,
            List::Bytes(glyphs) => usize::try_from(character)
                .ok()
                .filter(|nth| *nth < 256)
                .and_then(|nth| glyphs.get(6 + nth))
                .map(|glyph| u32::from(*glyph)),
            List::Parts(parts) => in_parts(parts, character),
            List::Row(glyphs, first) => character
                .checked_sub(*first)
                .and_then(|nth| usize::try_from(nth).ok())
                .filter(|nth| *nth < count_of(glyphs, 8))
                .and_then(|nth| u16_at(glyphs, 10 + nth * 2))
                .map(u32::from),
            List::Groups(groups) => in_groups(groups, character),
        };
        glyph.and_then(|glyph| usize::try_from(glyph).ok()).unwrap_or(0)
    }

    /// The characters that the font has, in order, but for what a very large one has beyond the first 65,536.
    #[must_use]
    pub(super) fn characters(&self) -> Vec<u32> {
        match &self.list {
            List::None => Vec::new(),
            List::Bytes(_) => (0..256).filter(|character| self.glyph(*character) > 0).collect(),
            List::Row(glyphs, first) => {
                let all = (0..count_of(glyphs, 8)).filter_map(|nth| first.checked_add(u32::try_from(nth).ok()?));
                all.filter(|character| self.glyph(*character) > 0).collect()
            }
            List::Parts(parts) => {
                let half = count_of(parts, 6) / 2;
                let part = |nth: usize| Some((u16_at(parts, 16 + half * 2 + nth * 2)?, u16_at(parts, 14 + nth * 2)?));
                let all = (0..half).map_while(part).take_while(|part| *part != (0xffff, 0xffff));
                let all = all.flat_map(|(first, last)| first..=last).map(u32::from);
                all.filter(|character| self.glyph(*character) > 0).take(MOST).collect()
            }
            List::Groups(groups) => {
                let all = groups.iter().flat_map(|[first, last, glyph]| {
                    let all = *first..=(*last).min(first.saturating_add(65_536));
                    all.filter(move |character| glyph.saturating_add(character - first) > 0)
                });
                all.take(MOST).collect()
            }
        }
    }
}

/// The number of two bytes in a list that says how much there is of something.
fn count_of(list: &[u8], at: usize) -> usize {
    u16_at(list, at).map_or(0, usize::from)
}

/// The best one of the lists in the table.
fn list_in(table: &Part) -> Option<List> {
    let count = usize::from(u16_at(table, 2)?);
    table.get(4..4 + count * 8)?;
    let lists = (0..count).filter_map(|nth| {
        let entry = 4 + nth * 8;
        let at = size_at(table, entry + 4)?;
        let format = u16_at(table, at)?;
        Some((
            worth(u16_at(table, entry)?, u16_at(table, entry + 2)?, format),
            at,
            format,
        ))
    });
    // Of two that are as good, the first one.
    let (_, at, format) = lists.reduce(|best, one| if one.0 > best.0 { one } else { best })?;
    let list = Part::from(table.get(at..)?.to_vec());
    match format {
        0 => Some(List::Bytes(list)),
        4 if list.len() >= 14 => {
            let half = count_of(&list, 6) / 2;
            (list.len() >= 16 + half * 8).then_some(List::Parts(list))
        }
        6 if list.len() >= 10 => {
            let first = u32::from(u16_at(&list, 6)?);
            Some(List::Row(list, first))
        }
        12 if list.len() >= 16 => {
            let count = size_at(&list, 12)?.min(MOST);
            let groups = (0..count).map_while(|nth| {
                let number = |part: usize| u32_at(&list, 16 + nth * 12 + part * 4);
                Some([number(0)?, number(1)?, number(2)?])
            });
            Some(List::Groups(groups.collect()))
        }
        _ => None,
    }
}

/// The glyph of a `character` that is in one of the parts of this list. First there are the last characters of all of
/// them, then their first ones, what is added to each, and where the glyphs are of those that don't just follow.
fn in_parts(list: &[u8], character: u32) -> Option<u32> {
    let character = usize::from(u16::try_from(character).ok()?);
    let half = count_of(list, 6) / 2;
    let (ends, begins) = (14, 16 + half * 2);
    let (adds, places) = (begins + half * 2, begins + half * 4);
    let (mut low, mut high) = (0, half);
    while low < high {
        let middle = usize::midpoint(low, high - 1);
        if character > count_of(list, ends + middle * 2) {
            low = middle + 1;
            continue;
        }
        let first = count_of(list, begins + middle * 2);
        if character < first {
            high = middle;
            continue;
        }
        let place = count_of(list, places + middle * 2);
        let add = i32::from(i16_at(list, adds + middle * 2)?);
        let glyph = if place == 0 {
            i32::try_from(character).ok()?
        } else {
            let glyph = u16_at(list, places + middle * 2 + place + (character - first) * 2)?;
            if glyph == 0 {
                return None;
            }
            i32::from(glyph)
        };
        return u32::try_from((glyph + add) & 0xffff).ok();
    }
    None
}

fn in_groups(groups: &[[u32; 3]], character: u32) -> Option<u32> {
    let nth = groups.partition_point(|[_, last, _]| *last < character);
    let [first, _, glyph] = groups.get(nth)?;
    glyph.checked_add(character.checked_sub(*first)?)
}
