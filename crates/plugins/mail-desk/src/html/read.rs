//! Reads HTML as a text: its paragraphs, lists, quotes and tables. How they are laid out, and all that would be fetched
//! or run, stays behind.

use super::seen::{Seen, is_unseen, parts_of, style_of};
use super::tables::table_in;
use super::tokens::Attributes;
use super::tree::{Element, Node};
use crate::text::blocks::{Block, DEEPEST, Look, Shown, Span, words_of};
use crate::text::links::link_to;
use crate::text::plain::read_plain;
use glint_num::saturating_u32;
use glint_plugin::js;
use glint_plugin::letters::{is_space, is_word, trimmed};

/// What is around the tag that is read.
#[derive(Clone)]
pub struct Around<'a> {
    look: Look,
    /// How many lists and quotes it is in.
    depth: usize,
    /// Whether a picture with this source is in the message itself.
    is_inside: &'a dyn Fn(&str) -> bool,
}

/// What was read so far: the blocks, and the paragraph that isn't at its end yet.
#[derive(Default)]
struct Flow {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    /// The last sign of the paragraph.
    end: Option<char>,
}

/// What HTML says. Of the pictures there are those that are in the message, as `is_inside` knows by their sources.
#[must_use]
pub fn read_html(nodes: &[Node], is_inside: &dyn Fn(&str) -> bool) -> Vec<Block> {
    let around = Around {
        look: Look::default(),
        depth: 0,
        is_inside,
    };
    around.blocks_in(nodes)
}

/// What stands on lines of its own.
const LINES: [&str; 23] = [
    "address",
    "article",
    "aside",
    "caption",
    "center",
    "dd",
    "details",
    "dialog",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "header",
    "legend",
    "li",
    "main",
    "nav",
    "p",
    "section",
];

fn is_line(name: &str) -> bool {
    LINES.contains(&name) || matches!(name, "summary" | "td" | "th" | "tr")
}

impl Around<'_> {
    fn blocks_in(&self, nodes: &[Node]) -> Vec<Block> {
        let mut flow = Flow::default();
        self.read(nodes, &mut flow);
        flow.end_paragraph();
        flow.blocks
    }

    /// What is in a part of a list or of a table.
    pub(super) fn blocks_of_part(&self, part: Seen<'_>) -> Vec<Block> {
        let mut flow = Flow::default();
        self.read_element(part, &mut flow);
        flow.end_paragraph();
        flow.blocks
    }

    fn read(&self, nodes: &[Node], flow: &mut Flow) {
        for node in nodes {
            match node {
                Node::Text(text) => flow.add(&with_single_blanks(text), &self.look),
                Node::Element(element) if is_unseen(element) => {}
                Node::Element(element) => self.read_element(Seen::from(element), flow),
            }
        }
    }

    fn read_element(&self, element: Seen<'_>, flow: &mut Flow) {
        let Seen {
            name,
            attributes,
            children,
        } = element;
        if name == "br" {
            return flow.add("\n", &Look::default());
        }
        if name == "img" && !self.is_shown(attributes) {
            return flow.add(attributes.get("alt").unwrap_or_default(), &self.look);
        }
        let inside = Around {
            look: look_of(element, &self.look),
            ..self.clone()
        };
        if is_line(name) {
            let is_paragraph = is_paragraph(element);
            let end = |flow: &mut Flow| {
                if is_paragraph {
                    flow.end_paragraph();
                } else {
                    flow.end_line();
                }
            };
            end(flow);
            inside.read(children, flow);
            end(flow);
            return;
        }
        match inside.blocks_from(element) {
            None => inside.read(children, flow),
            Some(blocks) => {
                flow.end_paragraph();
                flow.blocks.extend(blocks);
            }
        }
    }

    /// What a tag stands for that is more than a part of a paragraph.
    fn blocks_from(&self, element: Seen<'_>) -> Option<Vec<Block>> {
        let Seen {
            name,
            attributes,
            children,
        } = element;
        match name {
            "hr" => return Some(vec![Block::Line]),
            "img" => return Some(vec![picture_in(attributes)]),
            "table" => return Some(table_in(children, self)),
            "pre" => return Some(read_plain(&text_in(children))),
            _ => {}
        }
        if let Some(level) = name
            .strip_prefix('h')
            .and_then(|level| level.parse().ok())
            .filter(|_| name.len() == 2)
            && (1..=6).contains(&level)
        {
            let blocks = self.blocks_in(children).into_iter().map(|block| match block {
                Block::Paragraph(spans) => Block::Heading { level, spans },
                other => other,
            });
            return Some(blocks.collect());
        }
        if self.depth == DEEPEST {
            return None;
        }
        let deeper = Around {
            depth: self.depth + 1,
            ..self.clone()
        };
        match name {
            "ul" | "ol" => Some(deeper.list_in(element)),
            "blockquote" => {
                let blocks = deeper.blocks_in(children);
                Some(if blocks.is_empty() {
                    Vec::new()
                } else {
                    vec![Block::Quote(blocks)]
                })
            }
            _ => None,
        }
    }

    fn list_in(&self, element: Seen<'_>) -> Vec<Block> {
        let items = parts_of(element.children, &["li"]).map(|item| self.blocks_of_part(item));
        let items: Vec<Vec<Block>> = items.filter(|blocks| !blocks.is_empty()).collect();
        let start = element.attributes.get("start").map_or(1.0, js::number);
        let first = if (0.0..1e6).contains(&start) {
            saturating_u32(start)
        } else {
            1
        };
        if items.is_empty() {
            return Vec::new();
        }
        let first = (element.name == "ol").then_some(first);
        vec![Block::List { first, items }]
    }

    /// Whether there is something to see. For all others stands what they are called, as in a mail program.
    fn is_shown(&self, attributes: &Attributes) -> bool {
        /// Pictures that are smaller than this, in pixels, are signs in a text or beside an address.
        const SMALLEST: u32 = 50;
        let source = source_of(attributes);
        let is_here = is_picture_itself(source) || (self.is_inside)(source);
        is_here && width_of(attributes).is_none_or(|width| width >= SMALLEST)
    }
}

/// Whether an address is a picture itself: "data:image/png;base64,iVBOR".
#[must_use]
pub fn is_picture_itself(address: &str) -> bool {
    let begin = "data:image/";
    address
        .get(..begin.len())
        .is_some_and(|own| own.eq_ignore_ascii_case(begin))
}

/// A text with one space for each run of blanks.
fn with_single_blanks(text: &str) -> String {
    let (mut plain, mut was_blank) = (String::with_capacity(text.len()), false);
    for sign in text.chars() {
        let is_blank = matches!(sign, ' ' | '\t' | '\r' | '\n' | '\u{c}');
        if !is_blank {
            plain.push(sign);
        } else if !was_blank {
            plain.push(' ');
        }
        was_blank = is_blank;
    }
    plain
}

/// Outlook writes each line as a paragraph without room around it, and an empty one where there is a gap.
fn is_paragraph(element: Seen<'_>) -> bool {
    let class = element.attributes.get("class").unwrap_or_default();
    let is_of_outlook = class.char_indices().any(|(at, _)| {
        let (before, rest) = class.split_at(at);
        (rest.starts_with("Mso") || rest.starts_with("PlainText")) && !before.ends_with(is_word)
    });
    element.name == "p" && !is_of_outlook && !style_of(element.attributes).contains(";margin:0")
}

fn text_in(nodes: &[Node]) -> String {
    let texts = nodes.iter().map(|node| match node {
        Node::Text(text) => text.clone(),
        Node::Element(Element { name, .. }) if name == "br" => "\n".to_owned(),
        Node::Element(element) => text_in(&element.children),
    });
    texts.collect()
}

fn look_of(element: Seen<'_>, around: &Look) -> Look {
    let Seen { name, attributes, .. } = element;
    let style = if attributes.get("style").is_some() {
        style_of(attributes)
    } else {
        String::new()
    };
    let weights = style.split(";font-weight:").skip(1);
    let mut weights = weights.map(|rest| rest.split(|sign| !is_word(sign)).next().unwrap_or_default());
    let weight = weights.find(|weight| !weight.is_empty());
    let is_heavy = |weight: &str| matches!(weight, "bold" | "600" | "700" | "800" | "900");
    Look {
        is_bold: weight.map_or(around.is_bold || matches!(name, "b" | "strong" | "th"), is_heavy),
        is_italic: around.is_italic
            || matches!(name, "i" | "em" | "cite" | "dfn" | "var")
            || style.contains(";font-style:italic"),
        is_struck: around.is_struck || matches!(name, "s" | "strike" | "del") || style.contains("line-through"),
        is_code: around.is_code || matches!(name, "code" | "tt" | "kbd" | "samp"),
        link: if name == "a" {
            link_to(attributes.get("href").unwrap_or_default())
        } else {
            around.link.clone()
        },
    }
}

fn source_of(attributes: &Attributes) -> &str {
    trimmed(attributes.get("src").unwrap_or_default())
}

fn picture_in(attributes: &Attributes) -> Block {
    Block::Picture(Shown {
        source: source_of(attributes).to_owned(),
        alt: trimmed(attributes.get("alt").unwrap_or_default()).to_owned(),
        width: width_of(attributes),
    })
}

/// How wide a picture wants to be, in pixels.
fn width_of(attributes: &Attributes) -> Option<u32> {
    let style = style_of(attributes);
    let of_style = style.match_indices(";width:").find_map(|(at, begin)| {
        let (width, rest) = pixels(style.get(at + begin.len()..)?)?;
        rest.starts_with("px").then_some(width)
    });
    of_style.or_else(|| {
        let (width, rest) = pixels(attributes.get("width")?)?;
        matches!(rest, "" | "px").then_some(width)
    })
}

/// The number of up to five digits with which a text begins, and what stands behind it.
fn pixels(text: &str) -> Option<(u32, &str)> {
    let count = text.bytes().take(5).take_while(u8::is_ascii_digit).count();
    let (digits, rest) = text.split_at(count);
    Some((digits.parse().ok()?, rest))
}

impl Flow {
    /// Adds to the paragraph. Two spaces are as good as one, and one at the start of a line is none.
    fn add(&mut self, text: &str, look: &Look) {
        let is_after_space = self.end.is_none_or(|end| matches!(end, ' ' | '\n'));
        let added = if is_after_space {
            text.strip_prefix(' ').unwrap_or(text)
        } else {
            text
        };
        let Some(end) = added.chars().next_back() else { return };
        match self.spans.last_mut() {
            Some(last) if last.look == *look => last.text.push_str(added),
            _ => self.spans.push(Span {
                text: added.to_owned(),
                look: look.clone(),
            }),
        }
        self.end = Some(end);
    }

    fn end_line(&mut self) {
        if self.end.is_some_and(|end| end != '\n') {
            self.add("\n", &Look::default());
        }
    }

    /// Ends the paragraph. Where a line in it is empty, there are two of them.
    fn end_paragraph(&mut self) {
        let mut paragraph: Vec<Span> = Vec::new();
        let mut finish = |paragraph: &mut Vec<Span>| {
            if !paragraph.is_empty() {
                self.blocks.push(Block::Paragraph(std::mem::take(paragraph)));
            }
        };
        for line in lines_of(&self.spans) {
            if words_of(&line).chars().all(is_blank) {
                finish(&mut paragraph);
                continue;
            }
            if !paragraph.is_empty() {
                paragraph.push(Span::plain("\n"));
            }
            paragraph.extend(line);
        }
        finish(&mut paragraph);
        self.spans.clear();
        self.end = None;
    }
}

/// What nobody sees in a line, so that it is an empty one.
fn is_blank(sign: char) -> bool {
    is_space(sign) || matches!(sign, '\u{ad}' | '\u{34f}' | '\u{200b}'..='\u{200f}' | '\u{2060}')
}

fn lines_of(spans: &[Span]) -> Vec<Vec<Span>> {
    let mut lines: Vec<Vec<Span>> = vec![Vec::new()];
    for span in spans {
        for (number, text) in span.text.split('\n').enumerate() {
            if number > 0 {
                lines.push(Vec::new());
            }
            if let (false, Some(line)) = (text.is_empty(), lines.last_mut()) {
                line.push(Span {
                    text: text.to_owned(),
                    look: span.look.clone(),
                });
            }
        }
    }
    // At the end of a line, a space is as good as none.
    for line in &mut lines {
        if let Some(last) = line.last_mut()
            && last.text.ends_with(' ')
        {
            last.text.pop();
            if last.text.is_empty() {
                line.pop();
            }
        }
    }
    lines
}
