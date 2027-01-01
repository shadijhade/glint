//! Fonts: what is in their files, what they say of themselves, and how their glyphs are drawn. All of it is read here, with
//! no program and no part of Windows: what a stranger's font holds reaches nothing else.

mod bytes;
mod cff;
mod cmap;
pub mod container;
pub mod draw;
pub mod facts;
mod glyf;
pub mod license;
pub mod outline;
mod pack;
mod search;
pub mod sort;
#[cfg(test)]
mod tests;
mod woff2;

use bytes::{Part, u16_at};
use cff::Cff;
use cmap::Cmap;
use container::{Container, LARGEST, Outlines};
use facts::{Facts, Head, Hhea};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::{js, say, threads};
use glyf::Glyf;
use outline::Outline;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use woff2::Woff2;

/// The types of the files that fonts are in.
pub const TYPES: [&str; 6] = ["ttf", "otf", "ttc", "otc", "woff", "woff2"];

/// A font whose glyphs can be drawn.
#[derive(Debug)]
pub struct Font {
    /// What it says of itself.
    pub facts: Facts,
    characters: Cmap,
    widths: Widths,
    drawings: Drawings,
    /// Those that were drawn already, by their glyphs.
    drawn: RefCell<HashMap<usize, Option<Arc<Outline>>>>,
}

/// The drawings of a font, in the way that it has them.
#[derive(Debug)]
enum Drawings {
    None,
    TrueType(Glyf),
    Woff2(Woff2),
    Cff(Cff),
}

impl Font {
    /// The font with the number `face` in a file with these `bytes`. It is called `name` where it says nothing of that.
    ///
    /// # Errors
    ///
    /// With words for the person, when it is none.
    pub fn read(bytes: Vec<u8>, name: &str, face: usize) -> Done<Self> {
        let container = Container::read(bytes, face)?;
        let characters = Cmap::read(container.table(*b"cmap").as_ref());
        let facts = Facts::of(&container, &characters, name);
        let table = |name: &[u8; 4]| container.table(*name);
        let head = Head::read(&table(b"head").unwrap_or_else(|| Part::from(Vec::new())));
        let hhea = Hhea::read(&table(b"hhea").unwrap_or_else(|| Part::from(Vec::new())));
        let drawings = match (container.outlines, table(b"glyf"), table(b"loca")) {
            (Outlines::Cff, ..) => table(b"CFF ").and_then(Cff::read).map_or(Drawings::None, Drawings::Cff),
            (_, Some(glyf), _) if container.has_own_drawings => Drawings::Woff2(Woff2::read(&glyf)),
            (_, Some(glyf), Some(loca)) => Drawings::TrueType(Glyf::new(glyf, loca, head.is_long, facts.glyphs)),
            _ => Drawings::None,
        };
        Ok(Self {
            widths: Widths {
                table: table(b"hmtx").filter(|table| table.len() >= 2),
                own: hhea.widths,
                is_apart: container.has_own_widths,
                usual: js::round(head.units * 0.55),
            },
            facts,
            characters,
            drawings,
            drawn: RefCell::default(),
        })
    }

    /// The number of the glyph that draws `character`. 0 is that of one that the font hasn't got.
    #[must_use]
    pub fn glyph(&self, character: u32) -> usize {
        self.characters.glyph(character)
    }

    /// The characters that the font has, in order.
    #[must_use]
    pub fn characters(&self) -> Vec<u32> {
        self.characters.characters()
    }

    /// How wide a `glyph` is with the room around it.
    #[must_use]
    pub fn width(&self, glyph: usize) -> f64 {
        self.widths.of(glyph)
    }

    /// The drawing of a `glyph`, and `None` where there is none.
    #[must_use]
    pub fn outline(&self, glyph: usize) -> Option<Arc<Outline>> {
        if let Some(drawn) = self.drawn.borrow().get(&glyph) {
            return drawn.clone();
        }
        let outline = match &self.drawings {
            Drawings::None => None,
            Drawings::TrueType(glyf) => glyf.outline(glyph),
            Drawings::Woff2(woff2) => woff2.outline(glyph),
            Drawings::Cff(cff) => cff.outline(glyph),
        };
        let outline = outline.map(Arc::new);
        self.drawn.borrow_mut().insert(glyph, outline.clone());
        outline
    }

    /// Whether there is something to see of `character`.
    #[must_use]
    pub fn draws(&self, character: u32) -> bool {
        let glyph = self.glyph(character);
        glyph > 0 && self.outline(glyph).is_some_and(|outline| outline.is_drawn())
    }
}

/// How wide the glyphs are.
#[derive(Debug)]
struct Widths {
    table: Option<Part>,
    /// How many glyphs say so. All after them are as wide as the last one.
    own: usize,
    /// Whether the widths stand by themselves, as WOFF2 can have them: behind a byte, and without what is left of each.
    is_apart: bool,
    /// How wide one is that the font says nothing of.
    usual: f64,
}

impl Widths {
    fn of(&self, glyph: usize) -> f64 {
        let Some(table) = &self.table else { return self.usual };
        let nth = glyph.min(self.own - 1);
        if self.is_apart {
            // Of one that the table is too short for it says 0.
            return u16_at(table, 1 + nth * 2).map_or(0.0, f64::from);
        }
        u16_at(table, nth * 4).map_or(self.usual, f64::from)
    }
}

/// The font in `item`, whose glyphs can be drawn.
///
/// # Errors
///
/// With words for the person, when it is none or can't be read.
pub async fn open(item: &Item, face: usize) -> Done<Font> {
    checks(item)?;
    if item.size > LARGEST {
        return Err(Fault::said(say!("The font file is larger than 48 MB")));
    }
    let (bytes, name) = (item.bytes().await?, item.stem().to_owned());
    threads::elsewhere(move || Font::read(bytes, &name, face)).await?
}

/// What the font in `item` says of itself. Its drawings aren't read for that.
///
/// # Errors
///
/// As [`open`].
pub async fn facts_of(item: &Item) -> Done<Facts> {
    checks(item)?;
    let container = container::read_facts(item, 0).await?;
    let characters = Cmap::read(container.table(*b"cmap").as_ref());
    Ok(Facts::of(&container, &characters, item.stem()))
}

/// What is only online would have to be downloaded to be read.
fn checks(item: &Item) -> Done {
    if item.is_online {
        return Err(Fault::said(say!("This font is online-only and not on disk yet")));
    }
    Ok(())
}
