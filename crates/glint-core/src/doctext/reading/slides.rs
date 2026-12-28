//! PowerPoint's presentations (`.pptx` and its kind): what is written on each slide, with its tables and pictures.

use super::INSIDE;
use super::markdown::{Block, Height, Line, Look, Markdown, Marker, heading, table};
use super::numbers::Signs;
use super::office::{Relations, diagram};
use super::symbols::{has_symbols, symbol};
use super::xml::{Element, Xml};
use crate::doctext::Error;
use crate::doctext::formats::{Zip, part_in};
use crate::said;
use glint_model::english;
use std::collections::HashMap;

/// What a picture's size is counted in: so many are a pixel.
const PER_PIXEL: u32 = 9525;
/// How deep in one another lists can be on a slide.
const DEPTHS: usize = 9;

/// The parts of the presentation `zip` that have its slides, in the order they are shown in. The numbers in the names of
/// their files are those of when they were made.
///
/// # Errors
///
/// When it has no main part, or that can't be read.
pub(in crate::doctext) fn slide_parts(zip: &mut Zip) -> Result<Vec<String>, Error> {
    let (main, relations) = Relations::of_main(zip, "ppt/presentation.xml");
    let text = part_in(zip, &main)?;
    let mut xml = Xml::new(&text);
    let mut parts = Vec::new();
    if xml.enter("sldIdLst").is_some() {
        xml.each(|slide| {
            let id = slide.reference();
            parts.extend(id.and_then(|id| relations.part(&id).map(str::to_owned)));
        });
    }
    Ok(parts)
}

/// Writes the presentation `zip` to `to`.
///
/// # Errors
///
/// When it has no main part, or that can't be read.
pub(super) fn read(zip: &mut Zip, to: &mut Markdown) -> Result<(), Error> {
    let mut layouts = HashMap::new();
    for (nth, part) in slide_parts(zip)?.iter().enumerate() {
        if to.is_full() {
            break;
        }
        let relations = Relations::of(zip, part);
        let layout = relations.first("slideLayout").unwrap_or_default().to_owned();
        let layout = layouts.entry(layout).or_insert_with_key(|part| Layout::read(zip, part));
        let mut slide = Slide {
            zip,
            relations,
            layout,
            title: String::new(),
            blocks: Vec::new(),
        };
        if let Ok(text) = part_in(slide.zip, part) {
            let mut xml = Xml::new(&text);
            if xml.enter("spTree").is_some() {
                slide.shapes(&mut xml);
            }
        }
        push_slide(nth + 1, &slide.title, slide.blocks, to);
    }
    Ok(())
}

/// Writes the slide `number` to `to`.
pub(super) fn push_slide(number: usize, title: &str, blocks: Vec<Block>, to: &mut Markdown) {
    let title = if title.is_empty() {
        let mut line = Line::default();
        let name = said(english!("Slide {number}"), &[("number", &number.to_string())]);
        line.push(&name, Look::PLAIN);
        line.finish()
    } else {
        format!("{number}. {title}")
    };
    to.begin_slide(&title);
    for block in blocks {
        to.push(block);
    }
}

/// Which paragraphs have a bullet, by how far in they are. None where it isn't said.
type Bullets = [Option<bool>; DEPTHS];

/// Reads the bullets that a list of styles has, the element that was opened last.
fn bullets(xml: &mut Xml<'_>) -> Bullets {
    let mut bullets = Bullets::default();
    while let Some(element) = xml.element() {
        let level = element
            .name()
            .strip_prefix("lvl")
            .and_then(|name| name.strip_suffix("pPr"));
        let depth = level.and_then(|level| level.parse::<usize>().ok()?.checked_sub(1));
        let mut bullet = None;
        xml.each(|element| match element.name() {
            "buNone" => bullet = Some(false),
            "buChar" | "buBlip" | "buAutoNum" => bullet = Some(true),
            _ => {}
        });
        if let Some(of_depth) = depth.and_then(|depth| bullets.get_mut(depth)) {
            *of_depth = bullet;
        }
    }
    bullets
}

/// What `bullets` say, and `others` where they say nothing.
fn bullets_or(bullets: Bullets, others: Bullets) -> Bullets {
    std::array::from_fn(|depth| bullets[depth].or(others[depth]))
}

/// What a shape is in the layout of its slide.
#[derive(Clone, Default, PartialEq, Eq)]
struct Place {
    /// `body`, or `title`, or another name of PowerPoint's for what is in it.
    kind: String,
    index: Option<String>,
}

impl Place {
    fn of(element: &Element<'_>) -> Self {
        let kind = match element.get("type") {
            None => "body".to_owned(),
            Some(kind) if kind == "ctrTitle" => "title".to_owned(),
            Some(kind) => kind,
        };
        Self {
            kind,
            index: element.get("idx"),
        }
    }

    /// Whether it is for the date, the number of the slide or the line at its foot.
    fn is_margin(&self) -> bool {
        matches!(self.kind.as_str(), "dt" | "ftr" | "hdr" | "sldNum")
    }
}

/// What a shape has beside its text: its place, if it has one, and the bullets it says itself.
#[derive(Default)]
struct Shape {
    place: Option<Place>,
    bullets: Bullets,
}

impl Shape {
    /// Reads `element`, a part of the shape, unless it is its text.
    fn read(&mut self, element: &Element<'_>, xml: &mut Xml<'_>) {
        if element.name() != "nvSpPr" {
            xml.skip();
            return;
        }
        while let Some(element) = xml.element() {
            let has_place = element.name() == "nvPr";
            xml.each(|element| {
                if has_place && element.name() == "ph" {
                    self.place = Some(Place::of(element));
                }
            });
        }
    }
}

/// The places of a layout, with the bullets of each.
#[derive(Default)]
struct Layout {
    places: Vec<(Place, Bullets)>,
    /// Those of its master.
    of_master: Vec<(Place, Bullets)>,
    /// The bullets of any text in a body.
    body: Bullets,
}

impl Layout {
    /// Reads the layout `part`, with what it has from its master.
    fn read(zip: &mut Zip, part: &str) -> Self {
        let mut layout = Self::default();
        layout.places = layout.places(&part_in(zip, part).unwrap_or_default());
        if let Some(master) = Relations::of(zip, part).first("slideMaster") {
            layout.of_master = layout.places(&part_in(zip, master).unwrap_or_default());
        }
        layout
    }

    /// The places in `text`, the XML of a layout or of its master, which has the bullets of any body too.
    fn places(&mut self, text: &str) -> Vec<(Place, Bullets)> {
        let mut places = Vec::new();
        let mut xml = Xml::new(text);
        while let Some(element) = xml.enter_any(&["sp", "bodyStyle"]) {
            if element.name() == "bodyStyle" {
                self.body = bullets(&mut xml);
                continue;
            }
            let mut shape = Shape::default();
            while let Some(element) = xml.element() {
                if element.name() != "txBody" {
                    shape.read(&element, &mut xml);
                    continue;
                }
                while let Some(element) = xml.element() {
                    if element.name() == "lstStyle" {
                        shape.bullets = bullets(&mut xml);
                    } else {
                        xml.skip();
                    }
                }
            }
            if let Some(place) = shape.place {
                places.push((place, shape.bullets));
            }
        }
        places
    }

    /// The bullets of `place`.
    fn bullets(&self, place: &Place) -> Bullets {
        // A layout has its places by number, and a master by what is in them.
        let is_same = |other: &Place| other.index == place.index && (place.index.is_some() || other.kind == place.kind);
        let own = self.places.iter().find(|(other, _)| is_same(other));
        let of_master = self.of_master.iter().find(|(other, _)| other.kind == place.kind);
        let body = matches!(place.kind.as_str(), "body" | "obj").then_some(self.body);
        let all = [own, of_master]
            .into_iter()
            .flatten()
            .map(|(_, bullets)| *bullets)
            .chain(body);
        all.reduce(bullets_or).unwrap_or_default()
    }
}

/// A slide that is being read.
struct Slide<'z> {
    zip: &'z mut Zip,
    relations: Relations,
    layout: &'z Layout,
    title: String,
    blocks: Vec<Block>,
}

impl Slide<'_> {
    /// Reads the shapes in the element that was opened last.
    fn shapes(&mut self, xml: &mut Xml<'_>) {
        while let Some(element) = xml.element() {
            match element.name() {
                "sp" => self.shape(xml),
                "pic" => self.picture(xml),
                "tbl" => self.table(xml),
                "relIds" => {
                    let part = element
                        .get("dm")
                        .and_then(|id| self.relations.part(&id).map(str::to_owned));
                    let blocks = part.map_or_else(Vec::new, |part| diagram(self.zip, &part));
                    self.blocks.extend(blocks);
                    xml.skip();
                }
                "Fallback" => xml.skip(),
                _ => self.shapes(xml),
            }
        }
    }

    fn shape(&mut self, xml: &mut Xml<'_>) {
        let mut shape = Shape::default();
        while let Some(element) = xml.element() {
            let place = shape.place.as_ref();
            if element.name() != "txBody" || place.is_some_and(Place::is_margin) {
                shape.read(&element, xml);
                continue;
            }
            let bullets = place.map(|place| self.layout.bullets(place)).unwrap_or_default();
            let is_title = place.is_some_and(|place| place.kind == "title");
            let blocks = self.text(xml, bullets);
            if is_title && self.title.is_empty() {
                self.title = heading(blocks);
            } else {
                self.blocks.extend(blocks);
            }
        }
    }

    /// Reads the paragraphs in the element that was opened last, which have these `bullets` unless they say otherwise.
    fn text(&mut self, xml: &mut Xml<'_>, mut bullets: Bullets) -> Vec<Block> {
        let mut blocks = Vec::new();
        // How the last items were numbered and with what, from the outermost list on.
        let mut lists = [const { None::<(Numbers, usize)> }; DEPTHS];
        while let Some(element) = xml.element() {
            match element.name() {
                "p" => {}
                "lstStyle" => {
                    bullets = bullets_or(self::bullets(xml), bullets);
                    continue;
                }
                _ => {
                    xml.skip();
                    continue;
                }
            }
            let mut line = Line::default();
            let mut depth = 0;
            let mut has_bullet = None;
            let mut numbers = None;
            while let Some(element) = xml.element() {
                match element.name() {
                    "pPr" => {
                        let level = element.get("lvl").and_then(|level| level.parse().ok());
                        depth = level.unwrap_or(0).min(DEPTHS - 1);
                        xml.each(|element| match element.name() {
                            "buNone" => has_bullet = Some(false),
                            "buChar" | "buBlip" => has_bullet = Some(true),
                            "buAutoNum" => {
                                let first = element.get("startAt").and_then(|first| first.parse().ok());
                                numbers = Some(Numbers {
                                    kind: element.get("type").unwrap_or_default(),
                                    first: first.unwrap_or(1),
                                });
                            }
                            _ => {}
                        });
                    }
                    "r" | "fld" => self.run(xml, &mut line),
                    "br" => {
                        line.push_break();
                        xml.skip();
                    }
                    _ => xml.skip(),
                }
            }
            let text = line.finish();
            if text.is_empty() {
                continue;
            }
            // An item that isn't numbered as the last one begins another list.
            let last = lists[depth].take().filter(|(of, _)| Some(of) == numbers.as_ref());
            lists[depth..].fill(None);
            let has_bullet = has_bullet.or(bullets[depth]).unwrap_or_default();
            let mut marker = has_bullet.then_some(Marker::Bullet);
            if let Some(numbers) = numbers {
                let number = last.map_or(numbers.first, |(_, number)| number.saturating_add(1));
                marker = Some(numbers.marker(number));
                lists[depth] = Some((numbers, number));
            }
            blocks.push(match marker {
                Some(marker) => Block::Item(depth, marker, text),
                None => Block::Paragraph(text),
            });
        }
        blocks
    }

    fn run(&mut self, xml: &mut Xml<'_>, to: &mut Line) {
        let mut look = Look::PLAIN;
        let mut address = None;
        let mut symbols = None;
        while let Some(element) = xml.element() {
            match element.name() {
                "rPr" => {
                    let is = |name: &str| {
                        let value = element.get(name);
                        value.is_some_and(|value| !matches!(value.as_str(), "0" | "false" | "none" | "noStrike"))
                    };
                    let rise: Option<i32> = element.get("baseline").and_then(|rise| rise.parse().ok());
                    look = Look {
                        bold: is("b"),
                        italic: is("i"),
                        underlined: is("u"),
                        struck: is("strike"),
                        height: match rise.unwrap_or_default() {
                            0 => Height::OnLine,
                            1.. => Height::Above,
                            _ => Height::Below,
                        },
                    };
                    xml.each(|element| match element.name() {
                        "hlinkClick" => {
                            let id = element.reference();
                            address = id.and_then(|id| self.relations.address(&id).map(str::to_owned));
                        }
                        "sym" => symbols = element.get("typeface"),
                        _ => {}
                    });
                }
                "t" => {
                    let mut text = xml.text();
                    if let Some(with_symbol) = symbols.as_ref().and_then(|font| begun_with_symbol(&text, font)) {
                        text = with_symbol;
                    }
                    let start = address.is_some().then(|| to.begin_link());
                    to.push(&text, look);
                    if let (Some(address), Some(start)) = (&address, start) {
                        to.end_link(start, address);
                    }
                }
                _ => xml.skip(),
            }
        }
    }

    fn table(&mut self, xml: &mut Xml<'_>) {
        let mut rows = Vec::new();
        while let Some(element) = xml.element() {
            if element.name() != "tr" {
                xml.skip();
                continue;
            }
            let mut cells = Vec::new();
            while let Some(element) = xml.element() {
                if element.name() != "tc" {
                    xml.skip();
                    continue;
                }
                let mut blocks = Vec::new();
                while let Some(element) = xml.element() {
                    if element.name() == "txBody" {
                        blocks = self.text(xml, Bullets::default());
                    } else {
                        xml.skip();
                    }
                }
                cells.push(blocks);
            }
            rows.push(cells);
        }
        self.blocks.extend(table(rows));
    }

    fn picture(&mut self, xml: &mut Xml<'_>) {
        let mut picture = Picture::default();
        picture.read(xml);
        if let Some(part) = picture.id.and_then(|id| self.relations.part(&id).map(str::to_owned)) {
            let mut line = Line::default();
            line.push_picture(&format!("{INSIDE}{part}"), &picture.name, picture.width);
            self.blocks.push(Block::Paragraph(line.finish()));
        }
    }
}

/// `text` with the symbol of `font` that it begins with, where it does: PowerPoint makes an arrow of `-->`, which is
/// the letter à in the font Wingdings. The letters after it are in the font of the rest.
fn begun_with_symbol(text: &str, font: &str) -> Option<String> {
    let first = text.chars().next().filter(|c| has_symbols(font) && !c.is_ascii())?;
    let rest = text.strip_prefix(first)?;
    let is_alone = rest.is_empty() || rest.starts_with(char::is_whitespace);
    let symbol = symbol(font, first.into()).filter(|_| is_alone)?;
    Some(format!("{symbol}{rest}"))
}

/// A picture that is being read.
#[derive(Default)]
struct Picture {
    id: Option<String>,
    name: String,
    /// How wide it is, in pixels.
    width: Option<u32>,
}

impl Picture {
    /// Reads what is said of it in the element that was opened last.
    fn read(&mut self, xml: &mut Xml<'_>) {
        while let Some(element) = xml.element() {
            match element.name() {
                "cNvPr" => self.name = element.get("descr").unwrap_or_default(),
                "blip" => self.id = element.get("embed"),
                "ext" => {
                    let width: Option<u32> = element.get("cx").and_then(|width| width.parse().ok());
                    self.width = width.map(|width| width / PER_PIXEL).or(self.width);
                }
                _ => {}
            }
            self.read(xml);
        }
    }
}

/// How the items of a list are numbered.
#[derive(Clone, PartialEq, Eq)]
struct Numbers {
    /// What PowerPoint calls it, such as `alphaLcParenR` for a), b), c).
    kind: String,
    first: usize,
}

impl Numbers {
    /// What is before the item `number`.
    fn marker(&self, number: usize) -> Marker {
        const SIGNS: [(&str, Signs); 5] = [
            ("alphaLc", Signs::SMALL_LETTERS),
            ("alphaUc", Signs::LETTERS),
            ("romanLc", Signs::SMALL_ROMAN),
            ("romanUc", Signs::ROMAN),
            ("arabic", Signs::Digits),
        ];
        let known = SIGNS
            .iter()
            .find_map(|(name, signs)| Some((*signs, self.kind.strip_prefix(name)?)));
        let (signs, around) = known.unwrap_or((Signs::Digits, "Period"));
        let written = signs.write(number);
        let label = match around {
            "ParenBoth" => format!("({written})"),
            "ParenR" => format!("{written})"),
            "Plain" => written,
            _ => format!("{written}."),
        };
        if signs == Signs::Digits && label.ends_with(['.', ')']) && !label.starts_with('(') {
            Marker::Number(number, label)
        } else {
            Marker::Label(label)
        }
    }
}
