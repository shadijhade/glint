//! Glint: where the elements of HTML set the text that is in them (`align`, `<center>`), and which of
//! them are open between two blocks of a Markdown file.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::TextAlign;
use html5ever::tendril::TendrilSink as _;
use html5ever::{Attribute, LocalName, ParseOpts, local_name, parse_document};
use markdown::mdast;
use markup5ever_rcdom::{Node, NodeData, RcDom};

use super::html::{BLOCK_ELEMENTS, attr_value};

/// How many open elements are followed. A file that somebody wrote has a few.
const MOST_OPEN: usize = 16;

/// Where an element sets the text that is in it, if it says so.
pub(super) fn own_align(
    name: &LocalName,
    attrs: &RefCell<Vec<Attribute>>,
) -> Option<TextAlign> {
    match *name {
        local_name!("center") => Some(TextAlign::Center),
        local_name!("div")
        | local_name!("p")
        | local_name!("h1")
        | local_name!("h2")
        | local_name!("h3")
        | local_name!("h4")
        | local_name!("h5")
        | local_name!("h6")
        | local_name!("td")
        | local_name!("th") => {
            let align = attr_value(attrs, local_name!("align"))?;
            match align.trim().to_ascii_lowercase().as_str() {
                "left" => Some(TextAlign::Left),
                "center" | "middle" => Some(TextAlign::Center),
                "right" => Some(TextAlign::Right),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Where the text of a heading or a cell is set: the innermost element says it that all of it is in, as
/// in `<h1><p align="center">Title</p></h1>`.
pub(super) fn align_of_all(node: &Node) -> Option<TextAlign> {
    let children = node.children.borrow();
    let mut shown = children.iter().filter(|child| match &child.data {
        NodeData::Text { contents } => !contents.borrow().trim().is_empty(),
        NodeData::Comment { .. } => false,
        _ => true,
    });
    let inside = match (shown.next(), shown.next()) {
        (Some(only), None) => align_of_all(only),
        _ => None,
    };
    inside.or_else(|| match &node.data {
        NodeData::Element { name, attrs, .. } => own_align(&name.local, attrs),
        _ => None,
    })
}

/// Where a heading or a cell of Markdown is set that begins with the elements which it is in, as
/// `# <center>Title</center>` does.
pub(super) fn align_around(inline: &[mdast::Node]) -> Option<TextAlign> {
    let mut open = OpenElements::default();
    for node in inline {
        let around = open.0.len();
        let mdast::Node::Html(tag) = node else {
            break;
        };
        open.read(&tag.value);
        if open.0.len() <= around {
            break;
        }
    }
    open.align()
}

/// The elements that are open between two blocks of a Markdown file, the outermost first, and where
/// each sets its text.
///
/// A `<div>` that isn't closed before an empty line is around the Markdown after that, up to its end tag.
/// Only those are followed that draw nothing themselves, as their start tags are read again with each
/// piece of HTML that is in them.
#[derive(Clone, Default)]
pub(crate) struct OpenElements(Vec<(LocalName, Option<TextAlign>)>);

impl OpenElements {
    /// Goes past `block` and says where the elements around it set it.
    ///
    /// A piece of HTML gets their start tags instead: what is in it can come after their end tags.
    pub(super) fn pass(&mut self, block: &mut mdast::Node) -> Option<TextAlign> {
        let is_paragraph = |name: &LocalName| *name == local_name!("p");
        match block {
            mdast::Node::Html(html) => {
                let tags = self.align().map(|_| self.start_tags());
                self.read(&html.value);
                html.value.insert_str(0, &tags.unwrap_or_default());
                return None;
            }
            // They aren't drawn where they are written.
            mdast::Node::Definition(_) | mdast::Node::FootnoteDefinition(_) => return None,
            // A block ends a paragraph that is open, and a heading ends another too.
            mdast::Node::Heading(_) => {
                self.0.pop_if(|(name, _)| is_paragraph(name));
                self.0.pop_if(|(name, _)| is_heading(name));
            }
            _ => {
                self.0.pop_if(|(name, _)| is_paragraph(name));
            }
        }
        self.align()
    }

    /// Where the innermost of them that says so sets its text.
    fn align(&self) -> Option<TextAlign> {
        self.0.iter().rev().find_map(|(_, align)| *align)
    }

    fn start_tags(&self) -> String {
        self.0
            .iter()
            .map(|(name, align)| match align {
                Some(TextAlign::Left) => format!("<{name} align=left>"),
                Some(TextAlign::Center) => format!("<{name} align=center>"),
                Some(TextAlign::Right) => format!("<{name} align=right>"),
                None => format!("<{name}>"),
            })
            .collect()
    }

    /// Goes past a piece of HTML.
    fn read(&mut self, html: &str) {
        // The comment lands in the element that is open at the end: the last child of each around it.
        let html = format!("{}{html}<!---->", self.start_tags());
        let read = parse_document(RcDom::default(), ParseOpts::default()).one(html);
        let last_child = |node: &Rc<Node>| node.children.borrow().last().cloned();
        self.0.clear();
        let mut inside = last_child(&read.document);
        while let Some(node) = inside {
            if let NodeData::Element { name, attrs, .. } = &node.data
                && is_container(&name.local)
                && self.0.len() < MOST_OPEN
            {
                self.0.push((name.local.clone(), own_align(&name.local, attrs)));
            }
            inside = last_child(&node);
        }
    }
}

fn is_heading(name: &LocalName) -> bool {
    matches!(&**name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// Whether an element can be around blocks of Markdown and draws nothing itself.
fn is_container(name: &LocalName) -> bool {
    let is_drawn = matches!(
        &**name,
        "html" | "head" | "body" | "blockquote" | "ol" | "ul" | "table" | "pre" | "style" | "script"
    );
    !is_drawn && BLOCK_ELEMENTS.contains(&&**name)
}
