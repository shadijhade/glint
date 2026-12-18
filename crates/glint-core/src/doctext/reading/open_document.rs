//! OpenDocument's texts and presentations (`.odt`, `.odp`), which LibreOffice saves: their text with its headings,
//! lists, tables, notes and pictures.

use super::INSIDE;
use super::markdown::{Block, Height, Line, Markdown, Marker, Says, heading, labelled, one_line, table};
use super::numbers::Signs;
use super::slides::push_slide;
use super::xml::{Element, Node, Xml};
use crate::doctext::Error;
use crate::doctext::formats::{Zip, part_in};
use glint_model::num::saturating_u32;
use std::collections::HashMap;
use std::iter;
use std::mem::take;

/// How deep in one another lists can be.
const DEPTHS: usize = 10;
/// How many times a cell is repeated at most.
const MOST_COLUMNS: usize = 63;

/// Writes the document `zip` to `to`.
///
/// # Errors
///
/// When it has no content, or that can't be read.
pub(super) fn read(zip: &mut Zip, to: &mut Markdown) -> Result<(), Error> {
    let text = part_in(zip, "content.xml")?;
    let mut styles = Styles::default();
    for styled in [&part_in(zip, "styles.xml").unwrap_or_default(), &text] {
        styles.read(&mut Xml::new(styled));
    }
    let mut document = OpenDocument {
        styles,
        notes: Vec::new(),
        numbers: [0; DEPTHS],
        lists: HashMap::new(),
    };
    let mut xml = Xml::new(&text);
    if xml.enter("body").is_some() {
        while let Some(body) = xml.element() {
            if body.name() == "presentation" {
                document.slides(&mut xml, to);
                continue;
            }
            let mut blocks = Vec::new();
            while !to.is_full()
                && let Some(element) = xml.element()
            {
                document.block(&element, &mut xml, &mut blocks);
                blocks.drain(..).for_each(|block| to.push(block));
            }
        }
    }
    for (nth, note) in document.notes.iter().enumerate() {
        to.push_note(nth + 1, note);
    }
    Ok(())
}

/// A style of text or of paragraphs.
#[derive(Default)]
struct Style {
    /// The style that has what it doesn't say itself.
    base: Option<String>,
    says: Says,
}

/// How the items of a list are marked that are as deep as one another.
struct Level {
    /// What their numbers are written in. None for a bullet.
    signs: Option<Signs>,
    before: String,
    after: String,
    first: usize,
    /// How many numbers there are: its own, after those of the lists it is in.
    shown: usize,
}

/// The styles of a document, by their names.
#[derive(Default)]
struct Styles {
    texts: HashMap<String, Style>,
    lists: HashMap<String, HashMap<usize, Level>>,
}

impl Styles {
    /// Reads those in the element that was opened last.
    fn read(&mut self, xml: &mut Xml<'_>) {
        while let Some(element) = xml.element() {
            let name = element.get("name").unwrap_or_default();
            match element.name() {
                "document-styles" | "document-content" | "styles" | "automatic-styles" => self.read(xml),
                "style" if matches!(element.get("family").as_deref(), Some("text" | "paragraph")) => {
                    let mut style = Style {
                        base: element.get("parent-style-name"),
                        says: Says::default(),
                    };
                    xml.each(|element| {
                        if element.name() == "text-properties" {
                            style.says = says(element);
                        }
                    });
                    self.texts.insert(name, style);
                }
                "list-style" => {
                    let levels = self.lists.entry(name).or_default();
                    xml.each(|element| {
                        let depth: Option<usize> = number(element, "level");
                        if let Some(depth) = depth.and_then(|level| level.checked_sub(1)) {
                            levels.insert(depth, Level::of(element));
                        }
                    });
                }
                _ => xml.skip(),
            }
        }
    }

    /// The names of the style `name`, the one it is based on, and so on.
    fn names<'a>(&'a self, name: Option<&'a str>) -> impl Iterator<Item = &'a str> {
        /// There can be styles that are based on each other.
        const MOST: usize = 20;
        iter::successors(name, |name| self.texts.get(*name)?.base.as_deref()).take(MOST)
    }

    /// The number that a list of the style `name` begins with that is in `depth` others.
    fn first(&self, name: &str, depth: usize) -> usize {
        let level = self.lists.get(name).and_then(|levels| levels.get(&depth));
        level.map_or(1, |level| level.first)
    }

    /// What the style `name` says of how text looks.
    fn says(&self, name: Option<&str>) -> Says {
        let styles = self.names(name).filter_map(|name| self.texts.get(name));
        styles.fold(Says::default(), |says, style| says.or(style.says))
    }
}

/// What `properties`, those of a style, say of how text looks.
fn says(properties: &Element<'_>) -> Says {
    let is_drawn = |name: &str| properties.get(name).map(|line| line != "none");
    Says {
        bold: properties
            .get("font-weight")
            .map(|weight| weight == "bold" || weight.parse().is_ok_and(|weight: u32| weight >= 600)),
        italic: properties.get("font-style").map(|style| style != "normal"),
        underlined: is_drawn("text-underline-style"),
        struck: is_drawn("text-line-through-style").or_else(|| is_drawn("text-line-through-type")),
        height: properties.get("text-position").map(|position| {
            if position.starts_with("sub") || position.starts_with('-') {
                Height::Below
            } else if position.starts_with('0') {
                Height::OnLine
            } else {
                Height::Above
            }
        }),
    }
}

/// A number that the attribute `name` of `element` says.
fn number(element: &Element<'_>, name: &str) -> Option<usize> {
    element.get(name)?.parse().ok()
}

impl Level {
    /// The one that `element` says.
    fn of(element: &Element<'_>) -> Self {
        let signs = match element.get("num-format").as_deref() {
            Some("a") => Signs::SMALL_LETTERS,
            Some("A") => Signs::LETTERS,
            Some("i") => Signs::SMALL_ROMAN,
            Some("I") => Signs::ROMAN,
            Some("а" | "а, б, .., аа, бб, ...") => Signs::SMALL_RUSSIAN,
            Some("一, 二, 三, ...") => Signs::Chinese,
            Some("") | None => Signs::Nothing,
            Some(_) => Signs::Digits,
        };
        Self {
            signs: (element.name() == "list-level-style-number").then_some(signs),
            before: element.get("num-prefix").unwrap_or_default(),
            after: element.get("num-suffix").unwrap_or_default(),
            first: number(element, "start-value").unwrap_or(1),
            shown: number(element, "display-levels").unwrap_or(1),
        }
    }
}

/// A paragraph that is being read.
struct Paragraph<'b> {
    line: Line,
    is_heading: bool,
    /// What is written in the boxes beside it.
    boxes: &'b mut Vec<Block>,
}

/// A document that is being read.
struct OpenDocument {
    styles: Styles,
    /// The text of each note that was led to so far.
    notes: Vec<String>,
    /// The numbers of the last items, from the outermost list on.
    numbers: [usize; DEPTHS],
    /// The number of the last item that each style for lists was used for, and how deep that was.
    lists: HashMap<(String, usize), usize>,
}

impl OpenDocument {
    /// Reads `element`, which is a block or has some.
    fn block(&mut self, element: &Element<'_>, xml: &mut Xml<'_>, to: &mut Vec<Block>) {
        match element.name() {
            "p" | "h" => self.paragraph(element, xml, None, to),
            "list" => self.list(element, xml, 0, None, to),
            "table" => {
                let mut rows = Vec::new();
                self.rows(xml, &mut rows);
                to.extend(table(rows));
            }
            "frame" => self.frame_alone(element, xml, to),
            // The preview has a table of contents of its own.
            "table-of-content" | "tracked-changes" | "annotation" | "forms" => xml.skip(),
            _ => self.blocks(xml, to),
        }
    }

    /// Reads the blocks in the element that was opened last.
    fn blocks(&mut self, xml: &mut Xml<'_>, to: &mut Vec<Block>) {
        while let Some(element) = xml.element() {
            self.block(&element, xml, to);
        }
    }

    /// Reads the paragraph or the heading `element`. `item`: how deep in lists it is, and what is before it.
    fn paragraph(
        &mut self,
        element: &Element<'_>,
        xml: &mut Xml<'_>,
        item: Option<(usize, Marker)>,
        to: &mut Vec<Block>,
    ) {
        let style = element.get("style-name");
        let is_title = self.styles.names(style.as_deref()).any(|name| name == "Title");
        let level = if element.name() == "h" {
            Some(number(element, "outline-level").unwrap_or(1))
        } else {
            is_title.then_some(1)
        };
        let mut boxes = Vec::new();
        let mut paragraph = Paragraph {
            line: Line::default(),
            is_heading: level.is_some(),
            boxes: &mut boxes,
        };
        let says = self.styles.says(style.as_deref());
        self.inlines(xml, says, &mut paragraph);
        let text = paragraph.line.finish();
        if !text.is_empty() {
            to.push(match (level, item) {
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

    /// Reads the text in the element that was opened last, of whose look `says` says something.
    fn inlines(&mut self, xml: &mut Xml<'_>, says: Says, to: &mut Paragraph<'_>) {
        let look = says.look(to.is_heading);
        while let Some(node) = xml.node() {
            let element = match node {
                Node::Element(element) => element,
                Node::Text(text) => {
                    to.line.push(&text, look);
                    continue;
                }
            };
            match element.name() {
                "span" => {
                    let own = self.styles.says(element.get("style-name").as_deref());
                    self.inlines(xml, own.or(says), to);
                    continue;
                }
                "a" => {
                    let start = to.line.begin_link();
                    self.inlines(xml, says, to);
                    to.line.end_link(start, &element.get("href").unwrap_or_default());
                    continue;
                }
                "s" | "tab" => to.line.push(" ", look),
                "line-break" => to.line.push_break(),
                "note" => {
                    let mut blocks = Vec::new();
                    while let Some(part) = xml.element() {
                        if part.name() == "note-body" {
                            self.blocks(xml, &mut blocks);
                        } else {
                            xml.skip();
                        }
                    }
                    self.notes.push(one_line(blocks));
                    to.line.push_note(self.notes.len());
                    continue;
                }
                "frame" => {
                    self.frame(&element, xml, to);
                    continue;
                }
                // Words said of the text, and how to say it.
                "annotation" | "ruby-text" => {}
                _ => {
                    self.inlines(xml, says, to);
                    continue;
                }
            }
            xml.skip();
        }
    }

    /// Reads the frame `element` that isn't in a paragraph.
    fn frame_alone(&mut self, element: &Element<'_>, xml: &mut Xml<'_>, to: &mut Vec<Block>) {
        let mut boxes = Vec::new();
        let mut paragraph = Paragraph {
            line: Line::default(),
            is_heading: false,
            boxes: &mut boxes,
        };
        self.frame(element, xml, &mut paragraph);
        let picture = paragraph.line.finish();
        if !picture.is_empty() {
            to.push(Block::Paragraph(picture));
        }
        to.append(&mut boxes);
    }

    /// Reads the frame `element`: a picture, or a box with text or a table.
    fn frame(&mut self, element: &Element<'_>, xml: &mut Xml<'_>, to: &mut Paragraph<'_>) {
        let mut picture = None;
        let mut name = String::new();
        let before = to.boxes.len();
        while let Some(part) = xml.element() {
            match part.name() {
                // One that not every program can show has another after it.
                "image" => {
                    picture = part.get("href").or(picture);
                    xml.skip();
                }
                "title" | "desc" => name = xml.text(),
                _ => self.block(&part, xml, to.boxes),
            }
        }
        let picture = picture.filter(|_| to.boxes.len() == before);
        let part = picture
            .as_deref()
            .map(|address| address.strip_prefix("./").unwrap_or(address));
        // Any other is a file beside the document, or somewhere else.
        if let Some(part) = part.filter(|part| !part.contains(':') && !part.starts_with(['.', '/'])) {
            let width = element.get("width").and_then(|width| pixels(&width));
            to.line.push_picture(&format!("{INSIDE}{part}"), name.trim(), width);
        }
    }

    /// Reads the list `element`, which is in `depth` others. `style` is the one that says how it is marked, if it
    /// doesn't.
    fn list(
        &mut self,
        element: &Element<'_>,
        xml: &mut Xml<'_>,
        depth: usize,
        style: Option<&str>,
        to: &mut Vec<Block>,
    ) {
        let own = element.get("style-name");
        let style = own.as_deref().or(style).unwrap_or_default();
        let goes_on =
            element.get("continue-numbering").as_deref() == Some("true") || element.get("continue-list").is_some();
        let key = (style.to_owned(), depth);
        let mut last = self.lists.get(&key).copied().filter(|_| goes_on);
        let mut has_items = depth > 0;
        while let Some(item) = xml.element() {
            // What is in a header is in the list, but none of its items.
            let mut is_marked = item.name() == "list-item";
            let first = number(&item, "start-value");
            while let Some(element) = xml.element() {
                match element.name() {
                    "p" | "h" => {
                        let marker = is_marked.then(|| {
                            let after = last.map(|last| last.saturating_add(1));
                            let number = first.or(after).unwrap_or_else(|| self.styles.first(style, depth));
                            last = Some(number);
                            if let Some(numbers) = self.numbers.get_mut(depth) {
                                *numbers = number;
                            }
                            self.marker(style, depth, number)
                        });
                        has_items |= take(&mut is_marked);
                        let item = has_items.then(|| (depth, marker.unwrap_or(Marker::Nothing)));
                        self.paragraph(&element, xml, item, to);
                    }
                    "list" => self.list(&element, xml, depth + 1, Some(style), to),
                    _ => self.block(&element, xml, to),
                }
            }
        }
        self.lists.extend(last.map(|last| (key, last)));
    }

    /// What is before the item `number` of a list of the style `style` that is in `depth` others.
    fn marker(&self, style: &str, depth: usize, number: usize) -> Marker {
        let Some(levels) = self.styles.lists.get(style) else {
            return Marker::Bullet;
        };
        let Some((level, signs)) = levels.get(&depth).and_then(|level| Some((level, level.signs?))) else {
            return Marker::Bullet;
        };
        if signs == Signs::Nothing {
            return Marker::Nothing;
        }
        let outer = (depth + 1).saturating_sub(level.shown)..depth;
        let outer = outer.filter_map(|depth| Some(levels.get(&depth)?.signs?.write(*self.numbers.get(depth)?)));
        let numbers: Vec<_> = outer.chain([signs.write(number)]).collect();
        let label = [level.before.as_str(), &numbers.join("."), &level.after].concat();
        let is_number = signs == Signs::Digits
            && level.before.is_empty()
            && level.shown == 1
            && matches!(level.after.as_str(), "." | ")");
        if is_number {
            Marker::Number(number, label)
        } else {
            Marker::Label(label)
        }
    }

    /// Reads the rows in the element that was opened last.
    fn rows(&mut self, xml: &mut Xml<'_>, to: &mut Vec<Vec<Vec<Block>>>) {
        while let Some(element) = xml.element() {
            if element.name() != "table-row" {
                self.rows(xml, to);
                continue;
            }
            let mut cells = Vec::new();
            while let Some(cell) = xml.element() {
                let mut blocks = Vec::new();
                self.blocks(xml, &mut blocks);
                // One that a wider cell covers is empty. So are those that are only there so many times.
                let times = number(&cell, "number-columns-repeated").unwrap_or(1).min(MOST_COLUMNS);
                cells.push(blocks);
                cells.extend(iter::repeat_with(Vec::new).take(times.saturating_sub(1)));
            }
            to.push(cells);
        }
    }

    /// Writes the slides in the element that was opened last to `to`.
    fn slides(&mut self, xml: &mut Xml<'_>, to: &mut Markdown) {
        let mut number = 0;
        while !to.is_full()
            && let Some(page) = xml.element()
        {
            if page.name() != "page" {
                xml.skip();
                continue;
            }
            number += 1;
            let mut title = String::new();
            let mut blocks = Vec::new();
            self.shapes(xml, &mut title, &mut blocks);
            push_slide(number, &title, blocks, to);
        }
    }

    /// Reads the shapes in the element that was opened last: the title of the slide, and the rest.
    fn shapes(&mut self, xml: &mut Xml<'_>, title: &mut String, to: &mut Vec<Block>) {
        while let Some(shape) = xml.element() {
            match (shape.name(), shape.get("class").as_deref()) {
                ("notes" | "forms", _) | (_, Some("header" | "footer" | "date-time" | "page-number")) => xml.skip(),
                (_, Some("title")) if title.is_empty() => {
                    let mut blocks = Vec::new();
                    self.block(&shape, xml, &mut blocks);
                    *title = heading(blocks);
                }
                ("g", _) => self.shapes(xml, title, to),
                _ => self.block(&shape, xml, to),
            }
        }
    }
}

/// How many pixels `length` is, such as `4.5cm`.
fn pixels(length: &str) -> Option<u32> {
    const UNITS: [(&str, f64); 5] = [
        ("cm", 96. / 2.54),
        ("mm", 96. / 25.4),
        ("in", 96.),
        ("pt", 96. / 72.),
        ("px", 1.),
    ];
    UNITS.iter().find_map(|(unit, pixels)| {
        let length: f64 = length.strip_suffix(unit)?.trim().parse().ok()?;
        Some(saturating_u32(length * pixels))
    })
}
