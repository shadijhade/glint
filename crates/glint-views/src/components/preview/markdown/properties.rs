//! What a document has before its text: its properties, such as its title, its date and its tags, drawn as a list of
//! them.

use crate::kit::prelude::*;
use crate::kit::{MarkdownExtensions, MarkdownNode, label_and_value, markdown_ast};
use crate::theme;
use glint_model::cut::Cut;
use glint_model::front_matter::{Property, Value, front_matter};
use std::ops::Range;
use std::sync::Arc;

/// The most names, texts and items of lists drawn as properties. They are drawn together in every frame, so a document
/// with more of them shows what is written there.
const MOST: usize = 300;

/// What the document's view calls them.
const BLOCK: &str = "properties";

/// What a document has before its text.
#[derive(Clone)]
pub(super) enum Front {
    Nothing,
    Properties(Arc<Properties>),
    /// What is written there, shown as it is: more properties than are drawn, or TOML, which isn't read.
    Written,
}

impl Front {
    /// What the document `source` begins with, and where its text does.
    pub(super) fn of(source: &str) -> (Self, usize) {
        let Some(front) = front_matter(source) else {
            return (Self::Nothing, 0);
        };
        let this = match Properties::of(&front.properties) {
            Some(properties) => Self::Properties(Arc::new(properties)),
            None if front.properties.is_empty() && source.starts_with('-') => Self::Nothing,
            None => Self::Written,
        };
        (this, source.len() - front.text.len())
    }

    /// Has it drawn before the document's text, with those of `marks` that are in it.
    pub(super) fn drawn(
        &self,
        extensions: MarkdownExtensions,
        marks: impl Iterator<Item = Mark>,
    ) -> MarkdownExtensions {
        match self {
            Self::Nothing => extensions,
            Self::Properties(properties) => properties.drawn(extensions.frontmatter(), properties.marked(marks)),
            Self::Written => extensions.frontmatter(),
        }
    }
}

/// A document's properties as it shows them.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Properties {
    /// All of them, a line each. It is the beginning of the text the document shows, to be found and copied with it.
    text: SharedString,
    rows: Vec<Row>,
}

/// One property, as places in the text.
#[derive(Debug, PartialEq, Eq)]
struct Row {
    name: Range<usize>,
    value: Range<usize>,
    /// The items, of a list.
    items: Option<Vec<Range<usize>>>,
}

/// Part of the text on a color of its own.
pub(super) type Mark = (Range<usize>, Hsla);

impl Properties {
    /// `None` when there are none to show, or too many.
    fn of(properties: &[Property]) -> Option<Self> {
        let pieces = properties.iter().map(|property| match &property.value {
            Value::Text(_) => 2,
            Value::List(items) => 1 + items.len(),
        });
        if !(1..=MOST).contains(&pieces.sum()) {
            return None;
        }
        let mut text = String::new();
        let rows = properties.iter().map(|property| {
            if !text.is_empty() {
                text.push('\n');
            }
            let name = add(&mut text, &property.name);
            text.push_str(": ");
            let start = text.len();
            let items = match &property.value {
                Value::Text(value) => {
                    text.push_str(value);
                    None
                }
                Value::List(items) => Some(added(&mut text, items)),
            };
            let value = start..text.len();
            Row { name, value, items }
        });
        let rows = rows.collect();
        Some(Self {
            text: text.into(),
            rows,
        })
    }

    /// Those of `marks` that are in the properties.
    fn marked(&self, marks: impl Iterator<Item = Mark>) -> Vec<Mark> {
        marks.take_while(|(place, _)| place.start < self.text.len()).collect()
    }

    /// Has them drawn where the document is written with them, with `marks` in their text.
    fn drawn(self: &Arc<Self>, extensions: MarkdownExtensions, marks: Vec<Mark>) -> MarkdownExtensions {
        let (parsed, drawn) = (self.clone(), self.clone());
        extensions
            .block_parser(move |node, cx| {
                let markdown_ast::Node::Yaml(_) = node else {
                    return None;
                };
                let written = cx.node_source(node).unwrap_or_default().to_owned();
                Some(MarkdownNode::new(BLOCK, ()).text(parsed.text.clone()).markdown(written))
            })
            .block_renderer(BLOCK, move |_, _, cx| drawn.draw(&marks, cx))
    }

    fn draw(&self, marks: &[Mark], cx: &App) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        let words = |place: &Range<usize>| marked(self.text.cut(place.clone()), place.start, marks);
        let chip = |place: &Range<usize>| {
            div()
                .max_w_full()
                .px(space(1.5))
                .rounded(theme::size::RADIUS_SM)
                .bg(t.muted)
                .child(words(place))
        };
        let rows = self.rows.iter().enumerate().map(|(i, row)| {
            let value = match &row.items {
                Some(items) => row_start().flex_wrap().gap(space(1.)).children(items.iter().map(chip)),
                None => div().child(words(&row.value)),
            };
            let (name, whole) = (self.text.cut(row.name.clone()), self.text.cut(row.value.clone()));
            row_start()
                .id(("property", i))
                .role(Role::Group)
                .aria_label(label_and_value(name, whole))
                .test_support()
                .items_start()
                .gap(space(3.))
                .child(
                    div()
                        .w(space(24.))
                        .flex_none()
                        .text_color(t.muted_foreground)
                        .child(words(&row.name)),
                )
                .child(value.flex_1().min_w_0())
        });
        col()
            .gap(space(1.))
            .pb(space(3.))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::SM)
            .children(rows.collect::<Vec<_>>())
    }
}

/// Adds `piece` to `text`, and gives its place there.
fn add(text: &mut String, piece: &str) -> Range<usize> {
    let start = text.len();
    text.push_str(piece);
    start..text.len()
}

/// Adds `items` to `text` with a comma between two, and gives their places there.
fn added(text: &mut String, items: &[String]) -> Vec<Range<usize>> {
    let places = items.iter().enumerate().map(|(i, item)| {
        if i > 0 {
            text.push_str(", ");
        }
        add(text, item)
    });
    places.collect()
}

/// `piece`, which starts at `start` in the text that `marks` are places of, with those of them that are in it.
fn marked(piece: &str, start: usize, marks: &[Mark]) -> StyledText {
    let here = marks.iter().filter_map(|(place, tone)| {
        let from = place.start.max(start) - start;
        let to = place.end.min(start + piece.len()).saturating_sub(start);
        let style = HighlightStyle {
            background_color: Some(*tone),
            ..HighlightStyle::default()
        };
        (from < to).then_some((from..to, style))
    });
    StyledText::new(piece.to_owned()).with_highlights(here.collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(name: &str, value: &str) -> Property {
        Property {
            name: name.into(),
            value: Value::Text(value.into()),
        }
    }

    fn list(name: &str, items: &[&str]) -> Property {
        Property {
            name: name.into(),
            value: Value::List(items.iter().copied().map(str::to_owned).collect()),
        }
    }

    #[test]
    fn the_properties_are_a_text_with_the_place_of_each_piece() {
        let properties = Properties::of(&[text("title", "تقرير"), list("tags", &["a", "bc"]), text("draft", "")]);
        let properties = properties.expect("there are some");
        assert_eq!(&*properties.text, "title: تقرير\ntags: a, bc\ndraft: ");
        let piece = |place: &Range<usize>| properties.text.cut(place.clone());
        let [title, tags, draft] = &*properties.rows else {
            panic!("{:?}", properties.rows);
        };
        assert_eq!((piece(&title.name), piece(&title.value)), ("title", "تقرير"));
        assert_eq!(title.items, None);
        assert_eq!((piece(&tags.name), piece(&tags.value)), ("tags", "a, bc"));
        let items: Vec<_> = tags.items.iter().flatten().map(piece).collect();
        assert_eq!(items, ["a", "bc"]);
        assert_eq!((piece(&draft.name), piece(&draft.value)), ("draft", ""));
    }

    #[test]
    fn none_and_too_many_are_not_drawn() {
        assert_eq!(Properties::of(&[]), None);
        let items = vec!["x"; MOST - 1];
        assert!(Properties::of(&[list("most", &items)]).is_some());
        assert_eq!(Properties::of(&[list("most", &items), text("one", "more")]), None);
        let names = vec![text("a", "b"); MOST / 2];
        assert!(Properties::of(&names).is_some());
        assert_eq!(Properties::of(&[names, vec![list("c", &[])]].concat()), None);
    }
}
