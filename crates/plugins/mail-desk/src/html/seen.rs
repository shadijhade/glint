//! What of HTML a person sees, by the names of its tags and by the styles in them.

use super::tokens::Attributes;
use super::tree::{Element, Node};
use glint_plugin::letters::is_space;

/// A tag as it is looked at: one of the page, or one that was put around something that stands where only others may.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    /// Its name.
    pub name: &'a str,
    /// What is said about it.
    pub attributes: &'a Attributes,
    /// What is in it.
    pub children: &'a [Node],
}

impl<'a> From<&'a Element> for Seen<'a> {
    fn from(element: &'a Element) -> Self {
        Self {
            name: &element.name,
            attributes: &element.attributes,
            children: &element.children,
        }
    }
}

/// The styles of a tag in small letters and without spaces, each between two semicolons: ";display:none;".
#[must_use]
pub fn style_of(attributes: &Attributes) -> String {
    let style = attributes.get("style").unwrap_or_default().to_lowercase();
    let plain = style.chars().filter(|sign| !is_space(*sign));
    std::iter::once(';').chain(plain).chain([';']).collect()
}

/// They aren't for a person, or need a program to be seen.
const UNSEEN: [&str; 20] = [
    "applet", "audio", "canvas", "datalist", "embed", "head", "iframe", "link", "map", "math", "meta", "object",
    "script", "select", "style", "svg", "template", "textarea", "title", "video",
];

/// Many mails hide a text in them that is only for the list of messages, or have one more for small screens.
#[must_use]
pub fn is_unseen(element: &Element) -> bool {
    let Element { name, attributes, .. } = element;
    if UNSEEN.contains(&name.as_str()) || name == "xml" || attributes.get("hidden").is_some() {
        return true;
    }
    if attributes.get("style").is_none() {
        return false;
    }
    let style = style_of(attributes);
    let hidden = [
        ";display:none",
        ";visibility:hidden",
        ";max-height:0;",
        ";max-height:0px;",
        ";opacity:0;",
        ";opacity:0px;",
    ];
    hidden.iter().any(|hidden| style.contains(hidden))
}

/// The parts that a list or a table is made of, by their `names`. What else stands there becomes one with the first of the
/// names, so that nothing is lost.
pub fn parts_of<'a>(children: &'a [Node], names: &'a [&'a str]) -> impl Iterator<Item = Seen<'a>> {
    children.iter().filter_map(|child| {
        let is_seen = match child {
            Node::Text(text) => !text.chars().all(is_space),
            Node::Element(element) => !is_unseen(element),
        };
        let own = match child {
            Node::Element(element) if names.contains(&element.name.as_str()) => Seen::from(element),
            _ => Seen {
                name: names.first().copied().unwrap_or_default(),
                attributes: const { &Attributes::NONE },
                children: std::slice::from_ref(child),
            },
        };
        is_seen.then_some(own)
    })
}
