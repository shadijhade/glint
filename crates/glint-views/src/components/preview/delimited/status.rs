//! The line under the rows: how much of the table is shown, what its fields are split at, and the encoding it was read
//! in.

use super::DelimitedPreview;
use crate::components::menus::{Node, Opens};
use crate::components::preview::encodings::{encoding_button, encoding_rows};
use crate::components::preview::foot::{choice, foot, menu_button};
use crate::components::preview::more;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::data_lens::{ReadAs, Split};
use glint_model::delimited::Delimiter;

/// The line's menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Menu {
    /// How the fields are split, and what the first row is.
    Split,
    Encoding,
}

/// What a row of them does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// Splits the fields at this.
    SplitAt(Delimiter),
    /// Takes the first row for the columns' names, or for one like the others.
    Header(bool),
    /// Reads the file in the encoding with this label.
    ReadAs(&'static str),
}

/// What a delimiter is called.
fn name_of(delimiter: Delimiter) -> SharedString {
    match delimiter {
        Delimiter::Comma => t!("Comma"),
        Delimiter::Semicolon => t!("Semicolon"),
        Delimiter::Bar => t!("Vertical bar"),
        Delimiter::Tab => t!("Tab character"),
    }
}

/// The rows to choose from for fields that are split now as `split` says.
fn split_rows(split: Split) -> Vec<Node> {
    // The likeliest first.
    let delimiters = Delimiter::ALL.into_iter().rev();
    let mut rows: Vec<Node> = delimiters
        .map(|delimiter| {
            choice(
                name_of(delimiter),
                Row::SplitAt(delimiter),
                delimiter == split.delimiter,
            )
        })
        .collect();
    let header = choice(
        t!("First row names the columns"),
        Row::Header(!split.header),
        split.header,
    );
    rows.extend([Node::Separator, header]);
    rows
}

impl DelimitedPreview {
    /// What the file was read as.
    fn read_as<'a>(&self, cx: &'a App) -> Option<&'a ReadAs> {
        self.table.read(cx).shown(cx)?.read_as.as_ref()
    }

    /// Opens one of the line's menus over the button that was pressed.
    fn open_menu(&mut self, menu: Menu, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(read) = self.read_as(cx) else {
            return;
        };
        let (rows, name) = match menu {
            Menu::Split => (read.split.map_or_else(Vec::new, split_rows), t!("Delimiter")),
            Menu::Encoding => (
                encoding_rows(read.encoding.as_deref(), Row::ReadAs),
                t!("Text encoding"),
            ),
        };
        let heard = |this: &mut Self, row: Option<Row>, window: &mut Window, cx: &mut Context<Self>| {
            this.menu = None;
            if let Some(row) = row {
                this.choose(row, window, cx);
            }
            cx.notify();
        };
        let open = more::open(rows, name, more::above(event), Opens::Up, window, cx, heard);
        self.menu = open.map(|open| (menu, open));
        cx.notify();
    }

    /// Reads the file the way `row` says.
    fn choose(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        match row {
            Row::SplitAt(delimiter) => self.chosen.delimiter = Some(delimiter),
            Row::Header(header) => self.chosen.header = Some(header),
            Row::ReadAs(label) => self.chosen.encoding = Some(label.to_owned()),
        }
        self.read(window, cx);
    }

    /// The line.
    pub(super) fn status(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let opens =
            |menu| cx.listener(move |this, event: &ClickEvent, window, cx| this.open_menu(menu, event, window, cx));
        let is_open = |menu| self.menu.as_ref().is_some_and(|(open, _)| *open == menu);
        let t = theme::tokens(cx);
        let read = self.read_as(cx);
        let split = read.and_then(|read| read.split).map(|split| {
            let hint = t!("What separates the columns");
            menu_button(
                "table-delimiter",
                name_of(split.delimiter),
                hint,
                is_open(Menu::Split),
                t,
            )
            .on_click(opens(Menu::Split))
        });
        let encoding = read.map(|read| {
            let open = is_open(Menu::Encoding);
            encoding_button("table-encoding", read.encoding.as_deref(), read.guessed, open, t)
                .on_click(opens(Menu::Encoding))
        });
        let start = row_start().children(self.table.read(cx).how_much(cx));
        let end = row_start()
            .flex_wrap()
            .items_center()
            .children(split)
            .children(encoding);
        foot("table-status", t).child(start).child(end)
    }
}
