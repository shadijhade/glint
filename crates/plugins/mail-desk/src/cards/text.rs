//! What an event says, with the pages that belong to it.

use super::calendar::Event;
use crate::html::read::read_html;
use crate::html::tree::tree_of;
use crate::text::blocks::{Block, Look, Span};
use crate::text::links::link_to;
use crate::text::plain::read_plain;
use glint_plugin::letters::is_word;
use std::borrow::Cow;

/// The text of an event.
#[must_use]
pub fn text_of(event: &Event) -> Vec<Block> {
    let mut blocks = if is_html(&event.text) {
        read_html(&tree_of(&with_breaks(&event.text)), &|_| false)
    } else {
        read_plain(&event.text)
    };
    let mut pages: Vec<String> = Vec::new();
    for page in event.links.iter().filter_map(|link| link_to(link)) {
        if !pages.contains(&page) {
            pages.push(page);
        }
    }
    blocks.extend(pages.into_iter().map(|page| {
        Block::Paragraph(vec![Span {
            text: page.clone(),
            look: Look {
                link: Some(page),
                ..Look::default()
            },
        }])
    }));
    blocks
}

/// Whether one of the `tags` begins somewhere in a text, with what stands behind its name.
fn has_tag(text: &str, tags: &[&str], is_whole: impl Fn(&str) -> bool, can_end: bool) -> bool {
    text.match_indices('<').any(|(at, _)| {
        let rest = text.get(at + 1..).unwrap_or_default();
        let rest = if can_end {
            rest.strip_prefix('/').unwrap_or(rest)
        } else {
            rest
        };
        tags.iter().any(|tag| {
            let own = rest.get(..tag.len()).filter(|own| own.eq_ignore_ascii_case(tag));
            let behind = own.and_then(|own| rest.get(own.len()..));
            behind.is_some_and(|behind| !behind.starts_with(is_word) && is_whole(behind))
        })
    })
}

/// Google writes HTML into its calendars.
fn is_html(text: &str) -> bool {
    let tags = ["a", "b", "br", "div", "html-blob", "i", "li", "p", "span", "u", "ul"];
    let is_closed = |rest: &str| {
        rest.find(['<', '>'])
            .is_some_and(|end| rest.get(end..).is_some_and(|rest| rest.starts_with('>')))
    };
    has_tag(text, &tags, is_closed, true)
}

/// Where only words are marked, the lines end as in a plain text.
fn with_breaks(html: &str) -> Cow<'_, str> {
    if has_tag(html, &["br", "p", "div"], |_| true, false) {
        html.into()
    } else {
        html.replace('\n', "<br>").into()
    }
}
