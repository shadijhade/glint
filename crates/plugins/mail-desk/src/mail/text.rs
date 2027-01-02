//! What a message says: its text with the pictures in it, and what its sender would have a mail program fetch.

use super::files::is_picture;
use super::message::{Attachment, Body, Message, comparable};
use crate::html::read::read_html;
use crate::html::tree::{Node, tree_of};
use crate::text::blocks::Block;
use crate::text::plain::read_plain;
use glint_plugin::letters::is_space;
use std::collections::HashMap;

/// What a message says.
pub struct Text {
    /// Its paragraphs and all else.
    pub blocks: Vec<Block>,
    /// How many of its pictures are on the web and not in the message.
    pub web_pictures: usize,
    /// The pictures in the message, by what the text can call them.
    pictures: Pictures,
}

/// Pictures by the sources that a text has for them.
struct Pictures(HashMap<String, Attachment>);

impl Pictures {
    fn of(attachments: &[Attachment]) -> Self {
        let pictures = attachments.iter().filter(|file| is_picture(file));
        let named = pictures.flat_map(|file| file.sources.iter().map(|source| (comparable(source), file.clone())));
        Self(named.collect())
    }

    fn get(&self, source: &str) -> Option<&Attachment> {
        self.0.get(&comparable(source))
    }
}

impl Text {
    /// That of a message.
    #[must_use]
    pub fn of(message: &Message) -> Self {
        Self::of_bodies(&message.bodies, &message.attachments)
    }

    /// That of some of its texts.
    #[must_use]
    pub fn of_bodies(bodies: &[Body], attachments: &[Attachment]) -> Self {
        let pictures = Pictures::of(attachments);
        let (mut blocks, mut web_pictures) = (Vec::new(), 0);
        for Body { html, plain } in bodies {
            let tree = html.as_deref().map(tree_of).unwrap_or_default();
            web_pictures += web_pictures_in(&tree);
            let said = read_html(&tree, &|source| pictures.get(source).is_some());
            let says_nothing = said.iter().all(|block| *block == Block::Line);
            blocks.extend(if says_nothing {
                read_plain(plain.as_deref().unwrap_or_default())
            } else {
                said
            });
        }
        Self {
            blocks,
            web_pictures,
            pictures,
        }
    }

    /// A text that comes from no message.
    #[must_use]
    pub fn alone(blocks: Vec<Block>) -> Self {
        Self {
            blocks,
            web_pictures: 0,
            pictures: Pictures(HashMap::new()),
        }
    }

    /// The picture in the message that the text means by this source.
    #[must_use]
    pub fn picture_at(&self, source: &str) -> Option<&Attachment> {
        self.pictures.get(source)
    }
}

/// They are counted wherever they are: those that only tell the sender who reads are hidden.
fn web_pictures_in(nodes: &[Node]) -> usize {
    let counts = nodes.iter().map(|node| {
        let Node::Element(element) = node else { return 0 };
        let source = element
            .attributes
            .get(if element.name == "img" { "src" } else { "background" });
        usize::from(source.is_some_and(is_on_the_web)) + web_pictures_in(&element.children)
    });
    counts.sum()
}

/// Whether an address leads to the web: `https://example.com/a.png`, also without what it begins with.
fn is_on_the_web(address: &str) -> bool {
    let address = address.trim_start_matches(is_space);
    ["https://", "http://", "//"].iter().any(|begin| {
        let own = address.get(..begin.len());
        own.is_some_and(|own| own.eq_ignore_ascii_case(begin))
    })
}
