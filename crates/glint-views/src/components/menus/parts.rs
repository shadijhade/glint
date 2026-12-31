//! A menu while it is made: its rows, each with the name that Settings → Right-click menu keeps it by, and what becomes of
//! them there ([`glint_model::menu_rows`]).
//!
//! While nothing was moved, a menu is as it was made, without the rows that are hidden. Once something was, its rows are
//! put in the order that was kept, with the lines and headings of that order.

use super::data::MenuData;
use super::event::MenuEvent;
use super::spec::{Entry, Node, visible_items};
use crate::kit::prelude::*;
use crate::t;
use glint_model::menu_rows::{MenuHeading, MenuLayout, MenuRow, Placed, RowMenu, plugin_code};
use std::borrow::Cow;

/// One thing in a part of a menu.
#[derive(Clone)]
enum Part {
    /// Stands before all rows, wherever those go. One with a name can be hidden.
    First(Option<MenuRow>, Node),
    /// A row, or one of several that share a name.
    Row(Cow<'static, str>, Node),
    Line,
    Heading(MenuHeading, SharedString),
    /// Where More stands.
    More,
    /// A note at the end, which stays there.
    Note(Node),
}

/// The rows of a menu, or of what is under its More, from the top down.
#[derive(Clone, Default)]
pub(super) struct Parts(Vec<Part>);

impl Parts {
    /// Adds what comes before all rows. One with a name, `row`, can be hidden.
    pub(super) fn first(&mut self, row: impl Into<Option<MenuRow>>, node: Node) {
        self.0.push(Part::First(row.into(), node));
    }

    /// Adds the row that is kept as `row`, if there is one now.
    pub(super) fn row(&mut self, row: MenuRow, node: impl Into<Option<Node>>) {
        let node = node.into();
        self.0
            .extend(node.map(|node| Part::Row(Cow::Borrowed(row.code()), node)));
    }

    /// Adds the row of the plugin `id`.
    pub(super) fn plugin(&mut self, id: &str, node: Node) {
        self.0.push(Part::Row(Cow::Owned(plugin_code(id)), node));
    }

    pub(super) fn line(&mut self) {
        self.0.push(Part::Line);
    }

    /// Starts the rows of one kind of file, under `words`.
    pub(super) fn heading(&mut self, heading: MenuHeading, words: SharedString) {
        self.0.push(Part::Heading(heading, words));
    }

    /// Puts More here.
    pub(super) fn more(&mut self) {
        self.0.push(Part::More);
    }

    /// Adds a note, which ends the menu.
    pub(super) fn note(&mut self, node: Node) {
        self.0.push(Part::Note(node));
    }

    /// Whether nothing is in it.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Adds all of `others` at the end.
    pub(super) fn append(&mut self, mut others: Parts) {
        self.0.append(&mut others.0);
    }
}

/// A menu's own rows and those under its More.
#[derive(Clone)]
pub(super) struct Made {
    pub(super) menu: RowMenu,
    pub(super) main: Parts,
    pub(super) more: Parts,
}

/// What is seen of `nodes`, but for the lines.
#[cfg(test)]
fn without_lines(nodes: Vec<Node>) -> Vec<Node> {
    let mut nodes = visible_items(nodes);
    for node in &mut nodes {
        if let Node::Menu { items, .. } = node {
            *items = without_lines(std::mem::take(items));
        }
    }
    nodes.retain(|node| !matches!(node, Node::Separator));
    nodes
}

/// The plugins whose rows a menu can have.
fn plugin_ids(data: &MenuData) -> Vec<&str> {
    data.plugins.iter().map(|plugin| plugin.id.as_str()).collect()
}

impl Made {
    /// The menu as Settings want it.
    pub(super) fn finish(self, data: &MenuData) -> Vec<Node> {
        let layout = data.rows.of(self.menu);
        #[cfg(test)]
        self.stands_as_usual(data);
        let nodes = if layout.order.is_empty() {
            self.into_made(layout)
        } else {
            self.into_ordered(layout, data)
        };
        let nodes = visible_items(nodes);
        // A right-click always opens something.
        if nodes.is_empty() && !layout.is_usual() {
            return vec![choose_row()];
        }
        nodes
    }

    /// Every menu that a test makes: what the list in Settings starts from is the order that it is made in. Lines aside: some
    /// are only in a menu while there is something on both sides of them.
    ///
    /// # Panics
    ///
    /// When [`RowMenu::usual`] has a row elsewhere, or none for it.
    #[cfg(test)]
    fn stands_as_usual(&self, data: &MenuData) {
        let order = MenuLayout::default().whole(self.menu, &plugin_ids(data));
        let usual = MenuLayout {
            order,
            ..MenuLayout::default()
        };
        let made = without_lines(self.clone().into_made(&MenuLayout::default()));
        let ordered = without_lines(self.clone().into_ordered(&usual, data));
        assert_eq!(made, ordered, "{:?}", self.menu);
    }

    /// The menu in the order it was made in, without the rows that are hidden.
    fn into_made(self, layout: &MenuLayout) -> Vec<Node> {
        let is_shown = |part: &Part| match part {
            Part::Row(code, _) => !layout.is_hidden(code),
            Part::First(Some(row), _) => !layout.is_hidden(row.code()),
            Part::More => !layout.is_hidden(MenuRow::More.code()),
            Part::First(None, _) | Part::Line | Part::Heading(..) | Part::Note(_) => true,
        };
        let more = self.more.0.into_iter().filter(&is_shown).map(|part| match part {
            Part::Row(_, node) | Part::First(_, node) | Part::Note(node) => Some(node),
            Part::Line => Some(Node::Separator),
            Part::Heading(_, words) => Some(Node::Heading(words)),
            Part::More => None,
        });
        let mut more = Some(more.collect::<Vec<_>>());
        let main = self.main.0.into_iter().filter(is_shown);
        main.filter_map(|part| match part {
            Part::Row(_, node) | Part::First(_, node) | Part::Note(node) => Some(node),
            Part::Line => Some(Node::Separator),
            Part::Heading(_, words) => Some(Node::Heading(words)),
            Part::More => more.take().and_then(Node::more),
        })
        .collect()
    }

    /// The menu in the order that was kept, without the rows that are hidden.
    fn into_ordered(self, layout: &MenuLayout, data: &MenuData) -> Vec<Node> {
        let (mut nodes, mut at_the_end) = (Vec::new(), Vec::new());
        let (mut rows, mut headings) = (Vec::new(), Vec::new());
        let mut after_line = false;
        for part in self.main.0.into_iter().chain(self.more.0) {
            let is_line = matches!(part, Part::Line);
            match part {
                Part::First(row, node) => {
                    if row.is_none_or(|row| !layout.is_hidden(row.code())) {
                        nodes.push(node);
                    }
                }
                Part::Row(code, node) => {
                    if !layout.is_hidden(&code) {
                        rows.push((code.into_owned(), node));
                    }
                }
                Part::Heading(heading, words) => headings.push((heading, words)),
                Part::Note(node) => {
                    // The line before the notes, where the menu was made with one.
                    at_the_end.extend(after_line.then_some(Node::Separator));
                    at_the_end.push(node);
                }
                Part::Line | Part::More => {}
            }
            after_line = is_line;
        }
        let node = |placed: Placed<Node>| match placed {
            Placed::Row(node) => node,
            Placed::Line => Node::Separator,
            Placed::Heading(heading) => {
                let words = headings.iter().find(|(is, _)| *is == heading);
                words.map_or(Node::Separator, |(_, words)| Node::Heading(words.clone()))
            }
        };
        let arranged = layout.arrange(self.menu, &plugin_ids(data), rows);
        let mut main = arranged.main.into_iter().map(node);
        nodes.extend(main.by_ref().take(arranged.more_at));
        if !layout.is_hidden(MenuRow::More.code()) {
            nodes.extend(Node::more(arranged.more.into_iter().map(node).map(Some).collect()));
        }
        nodes.extend(main);
        nodes.extend(at_the_end);
        nodes
    }

    /// The rows that the menu would have here if Settings didn't hide them, those under a More that is hidden too.
    pub(super) fn hidden(self, data: &MenuData) -> Vec<Node> {
        let layout = data.rows.of(self.menu);
        let order = layout.whole(self.menu, &plugin_ids(data));
        let is_out = |code: &str| layout.is_out(self.menu, &order, code);
        let parts = self.main.0.into_iter().chain(self.more.0);
        parts
            .filter_map(|part| match part {
                Part::Row(code, node) if is_out(&code) => Some(node),
                Part::First(Some(row), node) if is_out(row.code()) => Some(node),
                _ => None,
            })
            .collect()
    }
}

/// The only row of a menu whose rows are all hidden.
fn choose_row() -> Node {
    // For translators: the only row of a right-click menu when a person has hidden all others: it opens the settings
    // where those are chosen.
    let label = t!("Choose what this menu has…");
    Entry::ask(label, IconName::Settings, MenuEvent::EditMenuRows).node()
}
