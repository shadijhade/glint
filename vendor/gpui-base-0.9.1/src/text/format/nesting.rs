//! Keeps a document from nesting so deeply that reading or drawing it runs
//! out of stack, which would end the app.
//!
//! A text of a few hundred bytes can nest that deeply: `>` after `>`, or
//! `<ul><li>` after `<ul><li>`. What is deeper than a document that somebody
//! wrote ever is, stays as it is written. None of the functions here calls
//! itself.

use std::cell::RefCell;
use std::collections::HashMap;

use html5ever::{local_name, tendril::StrTendril};
use markdown::mdast::{Code, Node, Root, Text};
use markdown::unist::Position;
use markup5ever_rcdom::{Handle, Node as Element, NodeData};

use super::markdown::{inline_html_mark, inline_html_tag};

/// How many quotes, lists, links, emphases and formatting tags may be inside
/// each other in Markdown.
const MOST_NESTED: usize = 20;

/// How many elements may be inside each other in HTML. A list takes two.
const MOST_ELEMENTS: usize = 40;

/// How many quotes and lists a line of Markdown may open.
const MOST_OPENED: usize = 50;

/// Whether a line of `source` opens more quotes and lists than there can be
/// in a document.
///
/// The parser's time grows with the square of their number, up to minutes for
/// a long line of nothing else, so such a text isn't given to it.
pub(super) fn opens_too_many(source: &str) -> bool {
    source
        .split(['\n', '\r'])
        .any(|line| opened_by(line) > MOST_OPENED)
}

/// How many quotes, lists and footnotes `line` opens.
fn opened_by(line: &str) -> usize {
    // Dashes or stars alone are a line across the page, not lists.
    let line = line.trim_end();
    let line = match line.chars().next_back() {
        Some(mark @ ('-' | '*')) => line.trim_end_matches([mark, ' ', '\t']),
        _ => line,
    };
    let mut rest = line;
    let mut opened = 0;
    while let Some(inside) = after_mark(rest.trim_start_matches([' ', '\t'])) {
        rest = inside;
        opened += 1;
    }
    opened
}

/// What comes after the mark of a quote, of a list's item or of a footnote at
/// the start of `line`.
fn after_mark(line: &str) -> Option<&str> {
    if let Some(footnote) = line.strip_prefix("[^") {
        return Some(footnote.split_once("]:")?.1);
    }
    let number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    line.strip_prefix('>').or_else(|| {
        let item = number.strip_prefix(['-', '+', '*', '.', ')'])?;
        (item.is_empty() || item.starts_with([' ', '\t'])).then_some(item)
    })
}

/// A document that is `source` as it is written.
pub(super) fn as_written(source: &str) -> Node {
    let position = Position::new(1, 1, 0, 1, 1, source.len());
    Node::Root(Root {
        children: vec![Node::Code(Code {
            value: source.to_owned(),
            position: Some(position.clone()),
            lang: None,
            meta: None,
        })],
        position: Some(position),
    })
}

/// Puts the text that `source` has for it in the place of everything in
/// `root` that is nested too deeply: a block as a code block, and what is in a
/// line as a part of that line.
pub(super) fn limit_markdown(root: &mut Node, source: &str) {
    let mut open = vec![(root, 0)];
    while let Some((node, depth)) = open.pop() {
        let Some(children) = node.children_mut() else {
            continue;
        };
        let mut tags = Tags::default();
        for child in children {
            let around = depth + tags.open();
            let nests = nests(child);
            if around >= MOST_NESTED && (nests || Tags::opened_by(child).is_some()) {
                let written = written(child, source);
                take_apart(std::mem::replace(child, written));
            } else {
                tags.read(child);
                open.push((child, around + usize::from(nests)));
            }
        }
    }
}

/// Whether what is in `node` is a level deeper than what is around it. The
/// items of a list are as deep as the list.
fn nests(node: &Node) -> bool {
    matches!(
        node,
        Node::Blockquote(_)
            | Node::List(_)
            | Node::FootnoteDefinition(_)
            | Node::Emphasis(_)
            | Node::Strong(_)
            | Node::Delete(_)
            | Node::Link(_)
            | Node::LinkReference(_)
            | Node::MdxJsxFlowElement(_)
            | Node::MdxJsxTextElement(_)
    )
}

/// The formatting tags that are open at some point of a line. They are nodes
/// next to what they mark, and what is between a pair is read a level deeper.
#[derive(Default)]
struct Tags(HashMap<String, usize>);

impl Tags {
    /// How many pairs can be around what comes next.
    fn open(&self) -> usize {
        self.0.values().sum()
    }

    /// The name of the formatting tag that `node` opens.
    fn opened_by(node: &Node) -> Option<String> {
        let (closing, name, attrs) = inline_html_tag(node)?;
        (!closing && inline_html_mark(&name, attrs).is_some()).then_some(name)
    }

    /// Goes on over `node`. A tag is closed by the next closing one of its
    /// name that no later tag of that name took.
    fn read(&mut self, node: &Node) {
        if let Some(name) = Self::opened_by(node) {
            *self.0.entry(name).or_default() += 1;
        } else if let Some((true, name, _)) = inline_html_tag(node)
            && let Some(open) = self.0.get_mut(&name)
        {
            *open = open.saturating_sub(1);
        }
    }
}

/// `node` as `source` has it.
fn written(node: &Node, source: &str) -> Node {
    let position = node.position().cloned();
    let value = position
        .as_ref()
        .and_then(|position| source.get(position.start.offset..position.end.offset))
        .unwrap_or_default()
        .to_owned();
    match node {
        Node::Blockquote(_)
        | Node::List(_)
        | Node::FootnoteDefinition(_)
        | Node::MdxJsxFlowElement(_) => Node::Code(Code {
            value,
            position,
            lang: None,
            meta: None,
        }),
        _ => Node::Text(Text { value, position }),
    }
}

/// Drops `node` level by level. By itself it would drop what is in it from
/// within, and run out of stack.
fn take_apart(node: Node) {
    let mut rest = vec![node];
    while let Some(mut node) = rest.pop() {
        if let Some(children) = node.children_mut() {
            rest.append(children);
        }
    }
}

/// Leaves only the words of what is nested too deeply in an HTML `document`.
pub(super) fn limit_html(document: &Handle) {
    let mut open = vec![(document.clone(), 0)];
    while let Some((element, depth)) = open.pop() {
        if depth < MOST_ELEMENTS {
            let children = element.children.borrow();
            open.extend(children.iter().map(|child| (child.clone(), depth + 1)));
        } else if !element.children.borrow().is_empty() {
            let contents = RefCell::new(words(&element));
            let words = Element::new(NodeData::Text { contents });
            element.children.replace(vec![words]);
        }
    }
}

/// The text in `element`, in its order.
fn words(element: &Handle) -> StrTendril {
    let mut words = StrTendril::new();
    let mut rest = vec![element.clone()];
    while let Some(element) = rest.pop() {
        match &element.data {
            NodeData::Text { contents } => words.push_tendril(&contents.borrow()),
            NodeData::Element { name, .. }
                if matches!(name.local, local_name!("style") | local_name!("script")) => {}
            _ => rest.extend(element.children.borrow().iter().rev().cloned()),
        }
    }
    words
}
