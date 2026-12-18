//! Word's documents (`.docx` and its kind): their text with its headings, lists, tables, notes and pictures. Where it
//! all is on the pages is left out, and so are the headers, the comments and what was deleted while changes were
//! tracked.

use super::INSIDE;
use super::formula::formula;
use super::markdown::{Block, Height, Line, Look, Markdown, Marker, Says, labelled, one_line, table};
use super::office::{Relations, diagram};
use super::symbols::{has_symbols, symbol, with_symbols};
use super::word_lists::Lists;
use super::xml::{Element, Xml};
use crate::doctext::Error;
use crate::doctext::formats::{Zip, part_in};
use std::collections::HashMap;
use std::iter;
use std::mem::take;

/// What a picture's size is counted in: so many are a pixel.
const PER_PIXEL: u32 = 9525;
/// How many columns a table can have in Word.
const MOST_COLUMNS: usize = 63;

/// Writes the document `zip` to `to`.
///
/// # Errors
///
/// When it has no main part, or that can't be read.
pub(super) fn read(zip: &mut Zip, to: &mut Markdown) -> Result<(), Error> {
    let (main, relations) = Relations::of_main(zip, "word/document.xml");
    let text = part_in(zip, &main)?;
    let mut part = |kind| {
        let part = relations.first(kind).and_then(|part| part_in(zip, part).ok());
        part.unwrap_or_default()
    };
    let styles = Styles::read(&part("styles"));
    let lists = Lists::read(&part("numbering"));
    let mut word = Word {
        zip,
        styles,
        lists,
        relations,
        notes: Vec::new(),
    };
    let mut xml = Xml::new(&text);
    let mut blocks = Vec::new();
    if xml.enter("body").is_some() {
        while !to.is_full()
            && let Some(element) = xml.element()
        {
            word.block(&element, &mut xml, &mut blocks);
            blocks.drain(..).for_each(|block| to.push(block));
        }
    }
    word.write_notes(to);
    Ok(())
}

/// A whole number that the attribute `name` of `element` says.
fn number<T: std::str::FromStr>(element: &Element<'_>, name: &str) -> Option<T> {
    element.get(name)?.parse().ok()
}

/// Takes in `property`, one of those of a run or of a style for text.
fn take_property(property: &Element<'_>, to: &mut Says) {
    let is_on = Some(property.is_on());
    match property.name() {
        "b" => to.bold = is_on,
        "i" => to.italic = is_on,
        "u" => to.underlined = is_on,
        "strike" | "dstrike" => to.struck = is_on,
        "vertAlign" => {
            to.height = Some(match property.get("val").as_deref() {
                Some("superscript") => Height::Above,
                Some("subscript") => Height::Below,
                _ => Height::OnLine,
            });
        }
        _ => {}
    }
}

/// What a paragraph, or a style for paragraphs, says of itself.
#[derive(Default)]
struct About {
    style: Option<String>,
    /// How far down the headings it is, 0 being the highest. From `NO_HEADING` on it is none.
    outline: Option<usize>,
    list: Option<String>,
    /// How many other lists that list is in.
    depth: Option<usize>,
}

const NO_HEADING: usize = 9;

impl About {
    /// Reads the properties of a paragraph that were opened last.
    fn read(xml: &mut Xml<'_>) -> Self {
        let mut about = Self::default();
        while let Some(element) = xml.element() {
            match element.name() {
                "pStyle" => about.style = element.get("val"),
                "outlineLvl" => about.outline = number(&element, "val"),
                "numPr" => {
                    xml.each(|element| match element.name() {
                        "numId" => about.list = element.get("val"),
                        "ilvl" => about.depth = number(element, "val"),
                        _ => {}
                    });
                    continue;
                }
                _ => {}
            }
            xml.skip();
        }
        about
    }
}

#[derive(Default)]
struct Style {
    /// Its name in small letters, which is English in every language of Word. Its id isn't.
    name: String,
    /// The style that has what it doesn't say itself.
    base: Option<String>,
    about: About,
    says: Says,
}

impl Style {
    fn read(xml: &mut Xml<'_>) -> Self {
        let mut style = Self::default();
        while let Some(element) = xml.element() {
            match element.name() {
                "name" => style.name = element.get("val").unwrap_or_default().to_lowercase(),
                "basedOn" => style.base = element.get("val"),
                "pPr" => {
                    style.about = About::read(xml);
                    continue;
                }
                "rPr" => {
                    xml.each(|property| take_property(property, &mut style.says));
                    continue;
                }
                _ => {}
            }
            xml.skip();
        }
        style
    }

    /// As [`About::outline`], by its name as well.
    fn outline(&self) -> Option<usize> {
        if self.name == "title" {
            return Some(0);
        }
        let level = self.name.strip_prefix("heading ").and_then(|level| level.parse().ok());
        level
            .and_then(|level: usize| level.checked_sub(1))
            .or(self.about.outline)
    }

    /// Whether it is for the lines of a table of contents.
    fn is_of_contents(&self) -> bool {
        let level = self.name.strip_prefix("toc ");
        level.is_some_and(|level| level.parse::<usize>().is_ok())
    }
}

/// The styles of a document, by their ids.
struct Styles(HashMap<String, Style>);

impl Styles {
    fn read(text: &str) -> Self {
        let mut styles = HashMap::new();
        let mut xml = Xml::new(text);
        if xml.enter("styles").is_some() {
            while let Some(element) = xml.element() {
                match element.get("styleId") {
                    Some(id) if element.name() == "style" => {
                        styles.insert(id, Style::read(&mut xml));
                    }
                    _ => xml.skip(),
                }
            }
        }
        Self(styles)
    }

    /// The style `id`, the one it is based on, and so on.
    fn from<'a>(&'a self, id: Option<&str>) -> impl Iterator<Item = &'a Style> + use<'a> {
        /// There are styles that are based on each other.
        const MOST: usize = 20;
        let first = id.and_then(|id| self.0.get(id));
        iter::successors(first, move |style| self.0.get(style.base.as_ref()?)).take(MOST)
    }

    /// What the style `id` says of how text looks.
    fn says(&self, id: Option<&str>) -> Says {
        self.from(id).fold(Says::default(), |says, style| says.or(style.says))
    }
}

/// A paragraph that is being read.
struct Paragraph<'b> {
    line: Line,
    /// How its text looks, where a run doesn't say.
    says: Says,
    /// Headings are bold by themselves.
    is_heading: bool,
    /// The fields that its text is in: whether it is still in what one does, which isn't shown, and not in what came of
    /// it.
    fields: Vec<bool>,
    /// What is written in the boxes beside it.
    boxes: &'b mut Vec<Block>,
}

/// How the text of a run is shown.
struct Run {
    look: Look,
    is_hidden: bool,
    /// The font it is in, if that has symbols in place of characters.
    symbols: Option<String>,
}

/// What is known of a picture before the picture itself.
#[derive(Clone, Default)]
struct Drawing {
    name: String,
    /// How wide it is, in pixels.
    width: Option<u32>,
}

/// A document that is being read.
struct Word<'z> {
    zip: &'z mut Zip,
    styles: Styles,
    lists: Lists,
    relations: Relations,
    /// The notes that were led to so far: the kind of each, and its id.
    notes: Vec<(&'static str, String)>,
}

impl Word<'_> {
    /// Reads `element`, which is a block or has some.
    fn block(&mut self, element: &Element<'_>, xml: &mut Xml<'_>, to: &mut Vec<Block>) {
        match element.name() {
            "p" => self.paragraph(xml, to),
            "tbl" => {
                let mut rows = Vec::new();
                self.rows(xml, &mut rows);
                to.extend(table(rows));
            }
            "sdt" => self.control(xml, to),
            "del" | "moveFrom" | "Fallback" => xml.skip(),
            _ => self.blocks(xml, to),
        }
    }

    /// Reads the blocks in the element that was opened last.
    fn blocks(&mut self, xml: &mut Xml<'_>, to: &mut Vec<Block>) {
        while let Some(element) = xml.element() {
            self.block(&element, xml, to);
        }
    }

    /// Reads what a content control has. A table of contents is left out: its pages aren't here, and the preview has
    /// one of its own.
    fn control(&mut self, xml: &mut Xml<'_>, to: &mut Vec<Block>) {
        let mut is_contents = false;
        while let Some(element) = xml.element() {
            match element.name() {
                "sdtPr" => {
                    while let Some(property) = xml.element() {
                        xml.each(|part| {
                            is_contents |= property.name() == "docPartObj"
                                && part.name() == "docPartGallery"
                                && part.get("val").as_deref() == Some("Table of Contents");
                        });
                    }
                }
                _ if is_contents => xml.skip(),
                _ => self.block(&element, xml, to),
            }
        }
    }

    fn paragraph(&mut self, xml: &mut Xml<'_>, to: &mut Vec<Block>) {
        let mut heading = None;
        let mut item = None;
        let mut is_of_contents = false;
        let mut boxes = Vec::new();
        let mut paragraph = Paragraph {
            line: Line::default(),
            says: Says::default(),
            is_heading: false,
            fields: Vec::new(),
            boxes: &mut boxes,
        };
        while let Some(element) = xml.element() {
            if element.name() != "pPr" {
                self.inline(&element, xml, &mut paragraph);
                continue;
            }
            let about = About::read(xml);
            let style = about.style.as_deref();
            let mut styles = self.styles.from(style);
            is_of_contents = styles.any(Style::is_of_contents);
            let of_styles = |of: fn(&Style) -> Option<usize>| self.styles.from(style).find_map(of);
            let outline = about.outline.or_else(|| of_styles(Style::outline));
            heading = outline
                .filter(|outline| *outline < NO_HEADING)
                .map(|outline| outline + 1);
            paragraph.is_heading = heading.is_some();
            paragraph.says = self.styles.says(style);
            let depth = about
                .depth
                .or_else(|| of_styles(|style| style.about.depth))
                .unwrap_or_default();
            let list = self.styles.from(style).find_map(|style| style.about.list.as_ref());
            item = about
                .list
                .as_ref()
                .or(list)
                .and_then(|list| Some((depth, self.lists.next(list, depth)?)));
        }
        let text = paragraph.line.finish();
        if !text.is_empty() && !is_of_contents {
            to.push(match (heading, item) {
                (Some(level), Some((_, Marker::Number(_, label) | Marker::Label(label)))) => {
                    Block::Heading(level, labelled(&label, &text))
                }
                (Some(level), _) => Block::Heading(level, text),
                (None, Some((depth, marker))) => Block::Item(depth, marker, text),
                (None, None) => Block::Paragraph(text),
            });
        }
        to.append(&mut boxes);
    }

    /// Reads `element`, which is a run of text or has some.
    fn inline(&mut self, element: &Element<'_>, xml: &mut Xml<'_>, to: &mut Paragraph<'_>) {
        match element.name() {
            "r" => self.run(xml, to),
            "hyperlink" => {
                let id = element.reference();
                let address = id.and_then(|id| Some(self.relations.address(&id)?.to_owned()));
                let start = address.is_some().then(|| to.line.begin_link());
                self.inlines(xml, to);
                if let (Some(address), Some(start)) = (address, start) {
                    to.line.end_link(start, &address);
                }
            }
            "oMath" => to.line.push(&formula(xml), Look::PLAIN),
            "del" | "moveFrom" | "Fallback" | "sdtPr" => xml.skip(),
            _ => self.inlines(xml, to),
        }
    }

    /// Reads the runs in the element that was opened last.
    fn inlines(&mut self, xml: &mut Xml<'_>, to: &mut Paragraph<'_>) {
        while let Some(element) = xml.element() {
            self.inline(&element, xml, to);
        }
    }

    fn run(&mut self, xml: &mut Xml<'_>, to: &mut Paragraph<'_>) {
        let mut run = Run {
            look: to.says.look(to.is_heading),
            is_hidden: false,
            symbols: None,
        };
        while let Some(element) = xml.element() {
            if element.name() != "rPr" {
                self.run_part(&element, xml, &run, to);
                continue;
            }
            let mut says = Says::default();
            let mut style = None;
            xml.each(|property| match property.name() {
                "rStyle" => style = property.get("val"),
                "vanish" => run.is_hidden = property.is_on(),
                "rFonts" => run.symbols = property.get("ascii").filter(|font| has_symbols(font)),
                _ => take_property(property, &mut says),
            });
            let says = says.or(self.styles.says(style.as_deref())).or(to.says);
            run.look = says.look(to.is_heading);
        }
    }

    /// Reads `element`, a piece of a run.
    fn run_part(&mut self, element: &Element<'_>, xml: &mut Xml<'_>, run: &Run, to: &mut Paragraph<'_>) {
        let is_hidden = run.is_hidden || to.fields.contains(&true);
        match element.name() {
            "fldChar" => match element.get("fldCharType").as_deref() {
                Some("begin") => to.fields.push(true),
                Some("separate") => {
                    if let Some(field) = to.fields.last_mut() {
                        *field = false;
                    }
                }
                _ => {
                    to.fields.pop();
                }
            },
            _ if is_hidden => {}
            "t" => {
                let text = xml.text();
                let symbols = run.symbols.as_ref().map(|font| with_symbols(&text, font));
                to.line.push(symbols.as_deref().unwrap_or(&text), run.look);
                return;
            }
            "tab" | "ptab" => to.line.push(" ", run.look),
            "br" if matches!(element.get("type").as_deref(), Some("page" | "column")) => {}
            "br" | "cr" => to.line.push_break(),
            "noBreakHyphen" => to.line.push("\u{2011}", run.look),
            "sym" => {
                let font = element.get("font").unwrap_or_default();
                let code = element.get("char").and_then(|code| u32::from_str_radix(&code, 16).ok());
                if let Some(symbol) = code.and_then(|code| symbol(&font, code)) {
                    to.line.push(symbol.encode_utf8(&mut [0; 4]), run.look);
                }
            }
            "footnoteReference" => self.note("footnotes", element, to),
            "endnoteReference" => self.note("endnotes", element, to),
            "drawing" | "pict" | "object" => {
                self.drawing(xml, Drawing::default(), to);
                return;
            }
            // What is in two editions is here in the newer one.
            "AlternateContent" | "Choice" | "ruby" | "rubyBase" => {
                while let Some(element) = xml.element() {
                    if element.name() == "r" {
                        self.run(xml, to);
                    } else {
                        self.run_part(&element, xml, run, to);
                    }
                }
                return;
            }
            _ => {}
        }
        xml.skip();
    }

    /// Writes the sign that leads to the note that `element` refers to.
    fn note(&mut self, kind: &'static str, element: &Element<'_>, to: &mut Paragraph<'_>) {
        let Some(id) = element.get("id") else { return };
        let note = (kind, id);
        let at = self.notes.iter().position(|other| *other == note).unwrap_or_else(|| {
            self.notes.push(note);
            self.notes.len() - 1
        });
        to.line.push_note(at + 1);
    }

    /// Reads what is in the element that was opened last, of which `drawing` is known: pictures, and boxes with text.
    fn drawing(&mut self, xml: &mut Xml<'_>, mut drawing: Drawing, to: &mut Paragraph<'_>) {
        while let Some(element) = xml.element() {
            match element.name() {
                "Fallback" => {
                    xml.skip();
                    continue;
                }
                "txbxContent" => {
                    self.blocks(xml, to.boxes);
                    continue;
                }
                "extent" => drawing.width = number(&element, "cx").map(|width: u32| width / PER_PIXEL),
                "docPr" | "cNvPr" => {
                    let name = element.get("descr").or_else(|| element.get("title"));
                    if let Some(name) = name.filter(|name| !name.is_empty()) {
                        drawing.name = name;
                    }
                }
                "blip" | "imagedata" => {
                    let id = element.get("embed").or_else(|| element.reference());
                    if let Some(part) = id.and_then(|id| self.relations.part(&id).map(str::to_owned)) {
                        to.line
                            .push_picture(&format!("{INSIDE}{part}"), &drawing.name, drawing.width);
                    }
                }
                "relIds" => {
                    let part = element
                        .get("dm")
                        .and_then(|id| self.relations.part(&id).map(str::to_owned));
                    to.boxes
                        .extend(part.map_or_else(Vec::new, |part| diagram(self.zip, &part)));
                }
                _ => {}
            }
            self.drawing(xml, drawing.clone(), to);
        }
    }

    /// Reads the rows in the element that was opened last.
    fn rows(&mut self, xml: &mut Xml<'_>, to: &mut Vec<Vec<Vec<Block>>>) {
        while let Some(element) = xml.element() {
            match element.name() {
                "tr" => {
                    let mut cells = Vec::new();
                    self.cells(xml, &mut cells);
                    to.push(cells);
                }
                "Fallback" => xml.skip(),
                _ => self.rows(xml, to),
            }
        }
    }

    /// Reads the cells in the element that was opened last.
    fn cells(&mut self, xml: &mut Xml<'_>, to: &mut Vec<Vec<Block>>) {
        while let Some(element) = xml.element() {
            match element.name() {
                "tc" => {
                    let mut blocks = Vec::new();
                    let mut columns = 1;
                    while let Some(element) = xml.element() {
                        if element.name() == "tcPr" {
                            xml.each(|property| {
                                if property.name() == "gridSpan" {
                                    columns = number(property, "val").unwrap_or(1);
                                }
                            });
                        } else {
                            self.block(&element, xml, &mut blocks);
                        }
                    }
                    to.push(blocks);
                    // The other columns it takes are empty.
                    to.extend(iter::repeat_with(Vec::new).take(columns.min(MOST_COLUMNS).saturating_sub(1)));
                }
                "Fallback" => xml.skip(),
                _ => self.cells(xml, to),
            }
        }
    }

    /// Writes the notes that were led to.
    fn write_notes(&mut self, to: &mut Markdown) {
        let mut texts = vec![String::new(); self.notes.len()];
        let main = take(&mut self.relations);
        for (kind, name) in [("footnotes", "footnote"), ("endnotes", "endnote")] {
            let has_any = self.notes.iter().any(|(of, _)| *of == kind);
            let Some(part) = main.first(kind).filter(|_| has_any) else {
                continue;
            };
            let text = part_in(self.zip, part).unwrap_or_default();
            self.relations = Relations::of(self.zip, part);
            let mut xml = Xml::new(&text);
            while let Some(note) = xml.enter(name) {
                let id = note.get("id");
                let at = self
                    .notes
                    .iter()
                    .position(|(of, note)| *of == kind && Some(note) == id.as_ref());
                if let Some(text) = at.and_then(|at| texts.get_mut(at)) {
                    let mut blocks = Vec::new();
                    self.blocks(&mut xml, &mut blocks);
                    *text = one_line(blocks);
                }
            }
        }
        for (nth, text) in texts.iter().enumerate() {
            to.push_note(nth + 1, text);
        }
    }
}
