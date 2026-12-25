//! What a person can do with one row of a table, with one tile or with a file among the facts, after a right click on it.
//!
//! A plugin has entries of its own for rows and for tiles. Where there is a file or a folder, Glint has some for it, and in
//! a table the text can be copied that they point at.

use super::super::value::Value;
use super::{Does, Page, Table, Tiles, What};
use serde::Deserialize;
use std::collections::BTreeSet;

/// The most entries that a plugin has for the rows of a table or for tiles.
pub(super) const MOST_ENTRIES: usize = 20;

/// Where a file or a folder is.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Place {
    /// Its path.
    pub path: String,
    /// Whether it is a folder.
    #[serde(default, rename = "isFolder")]
    pub is_folder: bool,
}

/// An entry that a plugin has in a menu.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Entry {
    /// What it says.
    pub label: String,
    /// The sign before that, by its name.
    #[serde(default)]
    pub icon: Option<String>,
    /// Whether something can be lost by it.
    #[serde(default, rename = "danger")]
    pub is_danger: bool,
    /// The function to call with the number of the row or of the tile.
    pub press: String,
}

/// An entry of all rows or tiles of a block, but for some.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Offer {
    /// What there is.
    #[serde(flatten)]
    pub entry: Entry,
    /// The numbers of those that don't have it.
    #[serde(default)]
    pub without: BTreeSet<usize>,
}

/// A row, a tile or a fact that a person points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pointed {
    /// The id of the block that it is in.
    pub block: String,
    /// Its number there.
    pub number: usize,
    /// The column of the table that they point at. There is none in other blocks, or with the keyboard.
    pub column: Option<usize>,
}

/// What can be done with what a person points at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Menu {
    /// What the plugin has for it.
    pub own: Vec<Entry>,
    /// The file or the folder that it is about.
    pub item: Option<Place>,
    /// A text that can be copied.
    pub text: Option<ToCopy>,
}

/// A text that can be copied, as it stands on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToCopy {
    /// What it says.
    pub text: String,
    /// Whether that is the name of a file or of a folder.
    pub is_name: bool,
}

impl ToCopy {
    fn of(value: &Value) -> Self {
        Self {
            text: value.words(),
            is_name: matches!(value, Value::File { .. }),
        }
    }
}

impl Menu {
    /// Whether nothing can be done.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.own.is_empty() && self.item.is_none() && self.text.is_none()
    }

    /// What can be done with a file or a folder among the facts. The others can only be copied, and have a button for that.
    #[must_use]
    pub fn of_fact(value: &Value) -> Self {
        let item = value.item();
        Self {
            own: Vec::new(),
            text: item.is_some().then(|| ToCopy::of(value)),
            item,
        }
    }
}

impl Page {
    /// What can be done with what is `pointed` at.
    #[must_use]
    pub fn menu_of(&self, pointed: &Pointed) -> Menu {
        let number = pointed.number;
        match self.what_is(&pointed.block) {
            Some(What::Table(table)) => table.menu(number, pointed.column),
            Some(What::Tiles(tiles)) => tiles.menu(number),
            Some(What::Facts(facts)) => {
                let fact = facts.get(number);
                fact.map(|(_, value)| Menu::of_fact(value)).unwrap_or_default()
            }
            _ => Menu::default(),
        }
    }

    /// What is `pointed` at, as it stands on the page that is shown `now`. `None` when it is gone, or when something else
    /// can be done with it.
    #[must_use]
    pub fn follow(&self, pointed: &Pointed, now: &Self) -> Option<Pointed> {
        let stood = match (self.what_is(&pointed.block)?, now.what_is(&pointed.block)?) {
            (What::Table(before), What::Table(now)) if before.has_columns_of(now) => before.stood(now),
            (What::Tiles(before), What::Tiles(now)) => before.stood(now),
            // They have names, and stay where they are.
            (What::Facts(_), What::Facts(now)) => (0..now.len()).map(Some).collect(),
            _ => return None,
        };
        let number = stood.iter().position(|stood| *stood == Some(pointed.number))?;
        let moved = Pointed {
            number,
            ..pointed.clone()
        };
        (now.menu_of(&moved) == self.menu_of(pointed)).then_some(moved)
    }

    /// What is in the block that is known by `id`.
    fn what_is(&self, id: &str) -> Option<&What> {
        self.each_block().find(|block| block.id == id).map(|block| &block.what)
    }
}

impl Does {
    /// The plugin's entries for the one of the number `number`.
    fn entries(&self, number: usize) -> Vec<Entry> {
        let offers = self.menu.iter().filter(|offer| !offer.without.contains(&number));
        offers.map(|offer| offer.entry.clone()).collect()
    }

    /// The file or the folder that the plugin says it stands for.
    fn item(&self, number: usize) -> Option<Place> {
        self.items.get(number).cloned().flatten()
    }
}

impl Tiles {
    /// What can be done with the tile of the number `number`.
    #[must_use]
    pub fn menu(&self, number: usize) -> Menu {
        Menu {
            own: self.does.entries(number),
            item: self.does.item(number),
            text: None,
        }
    }

    /// Whether something can be done with any of them.
    #[must_use]
    pub fn has_menus(&self) -> bool {
        !self.does.menu.is_empty() || self.does.items.iter().any(Option::is_some)
    }
}

impl Table {
    /// What can be done with the row of the number `row`, where the person points at this `column`.
    #[must_use]
    pub fn menu(&self, row: usize, column: Option<usize>) -> Menu {
        let item = self.item(row, column);
        // It would be there twice.
        let text = self.text(row, column);
        let text = text.filter(|text| item.as_ref().is_none_or(|item| item.path != text.text));
        let own = self.does.entries(row);
        Menu { own, item, text }
    }

    /// The file or the folder that a person means who points at `column` in the row of the number `row`: the one there, or
    /// that of the row, which can be the first one in it.
    fn item(&self, row: usize, column: Option<usize>) -> Option<Place> {
        let cells = self.rows.get(row)?;
        let there = column.and_then(|column| cells.get(column)?.item());
        there
            .or_else(|| self.does.item(row))
            .or_else(|| cells.iter().find_map(Value::item))
    }

    /// The text in the row of the number `row` that a person points at, or else the first one, as it stands there.
    fn text(&self, row: usize, column: Option<usize>) -> Option<ToCopy> {
        let value = self.rows.get(row)?.get(column.unwrap_or_default())?;
        Some(ToCopy::of(value)).filter(|text| !text.text.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};
    use std::sync::Arc;

    fn page(json: Json) -> Page {
        Page::read(json, Arc::from([])).expect("a page")
    }

    fn at(block: &str, number: usize, column: Option<usize>) -> Pointed {
        let block = block.to_owned();
        Pointed { block, number, column }
    }

    /// The labels of the plugin's own entries, the path of the item, and what can be copied.
    fn said(page: &Page, pointed: &Pointed) -> (Vec<String>, Option<String>, Option<ToCopy>) {
        let Menu { own, item, text } = page.menu_of(pointed);
        let own = own.into_iter().map(|entry| entry.label).collect();
        (own, item.map(|item| item.path), text)
    }

    fn both() -> Page {
        page(json!([{"id": "both", "table": {
            "columns": ["Left", "Right", "Size", ""],
            "rows": [
                [{"file": "a.txt", "path": "C:\\1\\a.txt"}, {"file": "a.txt", "path": "C:\\2\\a.txt"}, {"size": 2048}, "x"],
                [null, {"file": "Old", "isFolder": true, "path": "C:\\2\\Old"}, " ", "C:\\of the row"],
                ["c.txt", {"file": "c.txt"}, 5, ""]
            ],
            "items": [null, {"path": "C:\\of the row", "isFolder": true}],
            "menu": [
                {"label": "Compare", "press": "compare", "icon": "scale", "without": [1, 2]},
                {"label": "Delete", "press": "delete", "danger": true}
            ]
        }}]))
    }

    #[test]
    fn a_row_is_about_the_file_that_the_person_points_at() {
        let page = both();
        let item = |number, column| said(&page, &at("both", number, column)).1;
        let path = |path: &str| Some(path.to_owned());
        assert_eq!(item(0, Some(0)), path("C:\\1\\a.txt"));
        assert_eq!(item(0, Some(1)), path("C:\\2\\a.txt"));
        assert_eq!(item(0, Some(2)), path("C:\\1\\a.txt"), "the first in the row");
        assert_eq!(item(1, Some(1)), path("C:\\2\\Old"));
        assert_eq!(
            item(1, Some(0)),
            path("C:\\of the row"),
            "the plugin says what the row stands for"
        );
        assert_eq!(item(1, None), path("C:\\of the row"), "with the keyboard");
        assert_eq!(item(2, Some(1)), None, "a name alone says nothing of where it is");
        assert_eq!(item(7, Some(0)), None);
        let folder = page.menu_of(&at("both", 1, Some(1))).item.expect("a folder");
        assert!(folder.is_folder);
    }

    #[test]
    fn a_row_has_the_entries_that_are_for_it() {
        let page = both();
        let own = |number| page.menu_of(&at("both", number, None)).own;
        let delete = Entry {
            label: "Delete".into(),
            icon: None,
            is_danger: true,
            press: "delete".into(),
        };
        let compare = Entry {
            label: "Compare".into(),
            icon: Some("scale".into()),
            is_danger: false,
            press: "compare".into(),
        };
        assert_eq!(own(0), [compare, delete.clone()]);
        assert_eq!(own(1), [delete]);
    }

    #[test]
    fn a_text_in_a_table_can_be_copied_as_it_stands_there() {
        let page = both();
        let text = |number, column| said(&page, &at("both", number, column)).2;
        let is = |text: &str, is_name| {
            let text = text.to_owned();
            Some(ToCopy { text, is_name })
        };
        assert_eq!(text(0, Some(0)), is("a.txt", true));
        assert_eq!(text(0, Some(2)), is("2.0 KB", false));
        assert_eq!(text(2, None), is("c.txt", false));
        assert_eq!(text(1, Some(2)), None, "there is nothing to be seen");
        assert_eq!(text(1, Some(0)), None);
        assert_eq!(text(1, Some(3)), None, "that is the path of the row");
    }

    #[test]
    fn a_tile_is_about_what_the_plugin_says() {
        let page = page(json!([{"tiles": {
            "each": [{"title": "a"}, {"title": "b"}],
            "items": [{"path": "C:\\a.png"}],
            "menu": [{"label": "Turn", "press": "turn", "without": [0]}]
        }}]));
        let turn = vec!["Turn".to_owned()];
        assert_eq!(said(&page, &at("0", 0, None)), (vec![], Some("C:\\a.png".into()), None));
        assert_eq!(said(&page, &at("0", 1, None)), (turn, None, None));
        assert!(page.menu_of(&at("1", 0, None)).is_empty(), "no such block");
        let has_menus = |tiles: Json| match self::page(json!([{"tiles": tiles}])).what_is("0") {
            Some(What::Tiles(tiles)) => tiles.has_menus(),
            what => panic!("{what:?}"),
        };
        assert!(has_menus(
            json!({"each": [{"title": "a"}], "items": [{"path": "C:\\a.png"}]})
        ));
        assert!(has_menus(
            json!({"each": [{"title": "a"}], "menu": [{"label": "b", "press": "c"}]})
        ));
        assert!(!has_menus(json!({"each": [{"title": "a"}], "items": [null]})));
    }

    #[test]
    fn a_file_among_the_facts_has_a_menu_as_long_as_it_stands_there() {
        let facts = |name: &str| {
            let file = json!({"file": name, "path": format!("C:\\{name}")});
            page(json!([{"id": "f", "facts": [["Name", "a"], ["Beside it", file]]}]))
        };
        let before = facts("b.txt");
        let name = ToCopy {
            text: "b.txt".into(),
            is_name: true,
        };
        let is = (vec![], Some("C:\\b.txt".to_owned()), Some(name));
        assert_eq!(said(&before, &at("f", 1, None)), is);
        assert!(before.menu_of(&at("f", 0, None)).is_empty(), "it has a button");
        assert!(before.menu_of(&at("f", 2, None)).is_empty());
        let file = at("f", 1, None);
        assert_eq!(before.follow(&file, &before), Some(file.clone()));
        assert_eq!(before.follow(&file, &facts("c.txt")), None);
    }

    #[test]
    fn a_menu_goes_along_with_its_row() {
        let table = |rows: Json, menu: Json| page(json!([{"id": "t", "table": {"rows": rows, "menu": menu}}]));
        let own = json!([{"label": "Delete", "press": "delete"}]);
        let before = table(json!([["a"], ["b"], ["c"]]), own.clone());
        let goes = |now: &Page| before.follow(&at("t", 1, Some(0)), now);
        assert_eq!(goes(&before), Some(at("t", 1, Some(0))));
        let sorted = table(json!([["b"], ["new"], ["a"]]), own.clone());
        assert_eq!(goes(&sorted), Some(at("t", 0, Some(0))));
        assert_eq!(goes(&table(json!([["a"], ["c"]]), own.clone())), None, "it is gone");
        assert_eq!(
            goes(&table(json!([["a"], ["b"]]), json!([]))),
            None,
            "nothing can be done with it"
        );
        // Its function is another one now, or what the row is about.
        let other = json!([{"label": "Delete", "press": "delete 2"}]);
        assert_eq!(goes(&table(json!([["a"], ["b"]]), other)), None);
        let mut about = json!([{"id": "t", "table": {"rows": [["a"], ["b"]], "menu": own.clone()}}]);
        about[0]["table"]["items"] = json!([null, {"path": "C:\\b"}]);
        assert_eq!(goes(&page(about)), None);
        assert_eq!(goes(&table(json!([["b", 1]]), own)), None, "it is another table");
        assert_eq!(goes(&page(json!([{"id": "t", "text": "b"}]))), None);
    }

    #[test]
    fn a_menu_has_no_more_entries_than_somebody_looks_through() {
        let many = vec![json!({"label": "a", "press": "b"}); MOST_ENTRIES + 1];
        for block in [
            json!({"table": {"rows": [["a"]], "menu": many}}),
            json!({"tiles": {"each": [], "menu": many}}),
        ] {
            let kind = if block.get("table").is_some() { "table" } else { "tiles" };
            let wrong = Page::read(json!([block]), Arc::from([])).expect_err("too many");
            assert_eq!(
                wrong.to_string(),
                format!("blocks[0].{kind}.menu: 21 of them: there can be 20")
            );
        }
    }
}
