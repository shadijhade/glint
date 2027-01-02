//! Puts the tags of HTML into one another. Mail is full of tags that nobody closed, or that were closed in a wrong order.

use super::tokens::{Attributes, Token, Tokens};
use glint_plugin::letters::is_space;

/// A tag with what is in it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Element {
    /// In small letters: "table".
    pub name: String,
    /// What is said about it.
    pub attributes: Attributes,
    /// What is in it.
    pub children: Vec<Node>,
}

/// A part of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// A tag.
    Element(Element),
    /// What stands between tags.
    Text(String),
}

/// They have nothing in them, and nobody closes them.
pub const EMPTY: [&str; 12] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "wbr",
];

/// The tags that end what is open of `ends`, as few people close those.
struct Ending {
    names: &'static [&'static str],
    ends: &'static [&'static str],
    /// What is outside of these stays open.
    within: &'static [&'static str],
}

const ENDING: [Ending; 5] = [
    Ending {
        names: &["li"],
        ends: &["li"],
        within: &["ul", "ol", "td", "th"],
    },
    Ending {
        names: &["dt", "dd"],
        ends: &["dt", "dd"],
        within: &["dl", "td", "th"],
    },
    Ending {
        names: &["td", "th"],
        ends: &["td", "th"],
        within: &["table"],
    },
    Ending {
        names: &["tr"],
        ends: &["tr", "td", "th"],
        within: &["table"],
    },
    Ending {
        names: &["thead", "tbody", "tfoot"],
        ends: &["tr", "td", "th", "thead", "tbody", "tfoot"],
        within: &["table"],
    },
];

/// A paragraph ends where one of these begins.
const ENDS_PARAGRAPH: [&str; 30] = [
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "div",
    "dl",
    "fieldset",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "td",
    "th",
    "tr",
    "ul",
];

/// How deep the tags can be in one another, so that who goes through them never runs out of room.
const DEEPEST: usize = 100;

/// The most tags of a message. A page couldn't show nearly as many.
const MOST: usize = 300_000;

/// What is open while a page is read: the page itself, and in it one tag in another.
struct Open {
    root: Vec<Node>,
    elements: Vec<Element>,
}

impl Open {
    fn add(&mut self, node: Node) {
        match self.elements.last_mut() {
            Some(element) => element.children.push(node),
            None => self.root.push(node),
        }
    }

    /// Closes all but the first `count` of them.
    fn close_to(&mut self, count: usize) {
        while self.elements.len() > count {
            let Some(element) = self.elements.pop() else { break };
            self.add(Node::Element(element));
        }
    }

    fn close_last(&mut self) {
        self.close_to(self.elements.len().saturating_sub(1));
    }

    fn is_last(&self, name: &str) -> bool {
        self.elements.last().is_some_and(|last| last.name == name)
    }

    /// What is above a page isn't shown. Where nobody closed that, it ends with the first thing that there is to see.
    fn end_head(&mut self) {
        if self.is_last("head") {
            self.close_last();
        }
    }

    /// Closes what ends where a tag with this `name` begins.
    fn end_others(&mut self, name: &str) {
        const OF_HEAD: [&str; 9] = [
            "base", "link", "meta", "noscript", "object", "script", "style", "title", "xml",
        ];
        if !OF_HEAD.contains(&name) {
            self.end_head();
        }
        if self.is_last("p") && ENDS_PARAGRAPH.contains(&name) {
            self.close_last();
        }
        let Some(ending) = ENDING.iter().find(|ending| ending.names.contains(&name)) else {
            return;
        };
        let inside = self
            .elements
            .iter()
            .rev()
            .take_while(|element| !ending.within.contains(&element.name.as_str()));
        let ended = inside
            .enumerate()
            .filter(|(_, element)| ending.ends.contains(&element.name.as_str()))
            .last();
        if let Some((from_end, _)) = ended {
            self.close_to(self.elements.len() - from_end - 1);
        }
    }

    /// Closes the tag with this `name`. What stands in a cell doesn't close what is outside of it.
    fn close(&mut self, name: &str) {
        let is_of_table = matches!(name, "table" | "tr" | "td" | "th" | "thead" | "tbody" | "tfoot");
        for (at, element) in self.elements.iter().enumerate().rev() {
            if element.name == name {
                self.close_to(at);
                return;
            }
            let keeps = element.name == "table" || (!is_of_table && matches!(element.name.as_str(), "td" | "th"));
            if keeps {
                return;
            }
        }
    }
}

/// What is in a text that is HTML.
#[must_use]
pub fn tree_of(html: &str) -> Vec<Node> {
    let mut open = Open {
        root: Vec::new(),
        elements: Vec::new(),
    };
    let mut count = 0;
    for token in Tokens::of(html) {
        match token {
            Token::Close(name) => open.close(&name),
            Token::Text(text) => {
                if !text.chars().all(is_space) {
                    open.end_head();
                }
                open.add(Node::Text(text.into_owned()));
            }
            Token::Open {
                name,
                attributes,
                is_closed,
            } => {
                count += 1;
                if count > MOST {
                    break;
                }
                open.end_others(&name);
                let has_more = !is_closed && !EMPTY.contains(&name.as_str()) && open.elements.len() + 1 < DEEPEST;
                let element = Element {
                    name,
                    attributes,
                    children: Vec::new(),
                };
                if has_more {
                    open.elements.push(element);
                } else {
                    open.add(Node::Element(element));
                }
            }
        }
    }
    open.close_to(0);
    open.root
}
