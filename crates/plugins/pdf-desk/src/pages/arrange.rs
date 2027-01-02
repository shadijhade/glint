//! "Arrange pages…": all pages of the chosen files as tiles, to be moved, turned, taken out and saved as a new file.

use super::files::{Opened, name_for, name_of_all, open_all, plain_name, write_draft};
use super::ranges::ranges_of;
use super::says_only;
use crate::pdf::document::{all_of, document_of};
use crate::pdf::pages::Placed;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Button, Filled, Leaf, ListOf, Pick, View, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::threads::apart;
use glint_plugin::{does, js, say};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// How large the pages are in the tiles, and one by itself, in pixels.
const TILE: f64 = 300.0;
const LARGE: f64 = 1600.0;

/// The longest list of pages in the name of a file.
const MOST_IN_NAME: usize = 24;

/// What the tiles are called.
const TILES: &str = "tiles";

/// A page as it is arranged. Its number tells it from the others, also once it is turned.
#[derive(Clone)]
struct Tile {
    number: usize,
    placed: Placed,
}

/// The pages in their order, and the numbers of those that are ticked.
#[derive(Clone, Default)]
struct Order {
    pages: Vec<Tile>,
    ticked: Vec<usize>,
}

#[derive(Default)]
struct Held {
    now: Order,
    /// As it was before each change.
    before: Vec<Order>,
    /// The page that is shown by itself.
    large: Option<Tile>,
    /// What the new file is to be called.
    name: String,
}

struct Arrange {
    stay: Stay,
    opened: Opened,
    held: RefCell<Held>,
}

/// Opens the chosen PDFs, and shows their pages.
pub async fn arrange(stay: Stay) -> Done<Option<View>> {
    let opened = open_all(&stay).await?;
    let pages = opened.pdfs.iter().flat_map(all_of).enumerate();
    let now = Order {
        pages: pages.map(|(number, placed)| Tile { number, placed }).collect(),
        ticked: Vec::new(),
    };
    let this = Rc::new(Arrange {
        stay,
        opened,
        held: RefCell::new(Held { now, ..Held::default() }),
    });
    Ok(ui::view(move || this.page()))
}

impl Arrange {
    fn change(&self, to: impl FnOnce(&Order) -> Order) {
        let mut held = self.held.borrow_mut();
        let now = to(&held.now);
        let before = std::mem::replace(&mut held.now, now);
        held.before.push(before);
    }

    fn turn(&self, chosen: &[usize], degrees: i32) {
        if chosen.is_empty() {
            return;
        }
        self.change(|now| {
            let mut turned = now.clone();
            for tile in turned.pages.iter_mut().filter(|tile| chosen.contains(&tile.number)) {
                tile.placed.turn = (tile.placed.turn + degrees).rem_euclid(360);
            }
            turned
        });
    }

    fn take_out(&self, chosen: &[usize]) {
        if chosen.is_empty() {
            return;
        }
        let out: HashSet<usize> = chosen.iter().copied().collect();
        self.change(|now| Order {
            pages: now
                .pages
                .iter()
                .filter(|tile| !out.contains(&tile.number))
                .cloned()
                .collect(),
            ticked: now
                .ticked
                .iter()
                .filter(|number| !out.contains(number))
                .copied()
                .collect(),
        });
    }

    /// What the menu of a page is for: all that are ticked when it is one of them, or else that page alone.
    fn these_with(&self, tile: &Tile) -> Vec<usize> {
        let ticked = &self.held.borrow().now.ticked;
        if ticked.contains(&tile.number) {
            ticked.clone()
        } else {
            vec![tile.number]
        }
    }

    fn take_back(&self) {
        let mut held = self.held.borrow_mut();
        if let Some(before) = held.before.pop() {
            held.now = before;
        }
    }

    async fn save(&self, pages: Vec<Placed>) -> Done {
        let Some(first) = self.stay.items.first().filter(|_| !pages.is_empty()) else {
            return Ok(());
        };
        let name = name_for(&self.held.borrow().name, &self.suggested_name(&pages))?;
        let place = first.beside(&name)?;
        let sources: Vec<Item> = self.opened.pdfs.iter().map(|pdf| pdf.item.clone()).collect();
        let says = says_only(&self.stay, say!("Writing “{name}”", name = &place.name));
        let write = move |_: &_| write_draft(&document_of(&pages)?, &place, false, &sources);
        let saved = apart(&says, write).await?;
        self.stay.notify(&say!("“{name}” is written", name = &saved.name));
        Ok(())
    }

    /// A name that says what became of the pages.
    fn suggested_name(&self, pages: &[Placed]) -> String {
        let [pdf] = &*self.opened.pdfs else {
            let items: Vec<&Item> = self.opened.pdfs.iter().map(|pdf| &pdf.item).collect();
            return name_of_all(&items);
        };
        let numbers: Vec<usize> = pages.iter().map(|placed| placed.page.number).collect();
        let is_part = numbers.len() < pdf.pages().len() && numbers.is_sorted_by(|one, other| one < other);
        let list = ranges_of(numbers.iter().copied());
        let stem = pdf.item.stem();
        plain_name(&if !is_part || js::length(&list) > MOST_IN_NAME {
            say!("{name} (arranged)", name = stem)
        } else {
            say!("{name} (pages {list})", name = stem, list = list, n = numbers.len())
        })
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let held = self.held.borrow();
        if let Some(large) = &held.large {
            return self.page_of(large);
        }
        self.page_of_all(&held)
    }

    /// One page by itself.
    fn page_of(self: &Rc<Self>, tile: &Tile) -> Leaf {
        let (this, Placed { pdf, page, .. }) = (self, &tile.placed);
        let back = ui::button(
            say!("Back"),
            does!(
                [this] || {
                    this.held.borrow_mut().large = None;
                    Ok(())
                }
            ),
        );
        ui::page(
            say!(
                "Page {number} of “{name}”",
                number = page.number.to_string(),
                name = &pdf.item.name
            ),
            vec![
                ui::picture(picture_of(&tile.placed, LARGE), "").into(),
                back.main().icon("arrow-left").keys("Escape").into(),
            ],
        )
    }

    fn page_of_all(self: &Rc<Self>, held: &Held) -> Leaf {
        let (this, now) = (self, &held.now);
        let all: Vec<Placed> = now.pages.iter().map(|tile| tile.placed.clone()).collect();
        let name = ui::input(say!("Name of the new file"), held.name.as_str())
            .more("placeholder", self.suggested_name(&all))
            .on_text(does!([this] | typed: String | {
                this.held.borrow_mut().name = typed;
                Ok(())
            }));
        let mut blocks = vec![
            self.opened.notes(),
            name.into(),
            ui::text(say!(
                "Drag the pages into the order you want. Tick some to turn them, take them out, or save only these."
            )),
            self.tiles(now).into(),
        ];
        blocks.extend(self.buttons(held).map(Block::from));
        let is_empty = all.is_empty();
        let saves = ui::button(say!("Save"), does!([this, all] || { this.save(all).await }));
        blocks.push(saves.main().more("closes", true).icon("save").off(is_empty).into());
        ui::page(say!("Arrange pages"), blocks)
    }

    fn tiles(self: &Rc<Self>, now: &Order) -> ListOf<Tile> {
        let (this, is_one) = (self, self.opened.pdfs.len() == 1);
        let turns = |degrees: i32| {
            does!([this] | tile: Tile | {
                this.turn(&this.these_with(&tile), degrees);
                Ok(())
            })
        };
        ui::tiles(now.pages.clone())
            .id(TILES)
            .picture(|tile: &Tile| picture_of(&tile.placed, TILE))
            .title(|tile| say!("Page {number}", number = tile.placed.page.number.to_string()))
            .detail(|tile| {
                if is_one {
                    String::new()
                } else {
                    tile.placed.pdf.item.stem().to_owned()
                }
            })
            .pick(Pick::Many)
            .picked(|tile| now.ticked.contains(&tile.number))
            .on_change(does!([this] | ticked: Vec<Tile> | {
                this.held.borrow_mut().now.ticked = ticked.iter().map(|tile| tile.number).collect();
                Ok(())
            }))
            .on_order(does!([this] | pages: Vec<Tile> | {
                this.change(|now| Order { pages, ticked: now.ticked.clone() });
                Ok(())
            }))
            .on_open(does!([this] | tile: Tile | {
                this.held.borrow_mut().large = Some(tile);
                Ok(())
            }))
            .entry(say!("Turn left"), Some("rotate-ccw"), |_| true, turns(-90))
            .entry(say!("Turn right"), Some("rotate-cw"), |_| true, turns(90))
            .entry(
                say!("Take out"),
                Some("trash"),
                |_| true,
                does!([this] | tile: Tile | {
                    this.take_out(&this.these_with(&tile));
                    Ok(())
                }),
            )
    }

    /// What can be done with the ticked pages, and that the last change is taken back.
    fn buttons(self: &Rc<Self>, held: &Held) -> [Button; 5] {
        let (this, now) = (self, &held.now);
        // What these get is what Glint shows as ticked at that moment, which can be nothing.
        let numbers: Rc<Vec<usize>> = Rc::new(now.pages.iter().map(|tile| tile.number).collect());
        let picked = move |filled: &Filled| -> Vec<usize> {
            let rows = filled.rows(TILES).iter();
            rows.filter_map(|row| numbers.get(*row).copied()).collect()
        };
        let turns = |degrees: i32| {
            does!([this, picked] | filled: Filled | {
                this.turn(&picked(&filled), degrees);
                Ok(())
            })
        };
        let takes = does!([this, picked] | filled: Filled | {
            this.take_out(&picked(&filled));
            Ok(())
        });
        let saves = does!([this, picked] | filled: Filled | {
            let chosen = picked(&filled);
            // In the order in which they stand, and not in which they were ticked.
            let pages = this.held.borrow().now.pages.clone();
            let pages = pages.into_iter().filter(|tile| chosen.contains(&tile.number));
            this.save(pages.map(|tile| tile.placed).collect()).await
        });
        let back = does!(
            [this] || {
                this.take_back();
                Ok(())
            }
        );
        let is_off = now.ticked.is_empty();
        let of_ticked = |button: Button| button.off(is_off);
        [
            of_ticked(ui::button_with(say!("Turn left"), turns(-90)).icon("rotate-ccw")),
            of_ticked(ui::button_with(say!("Turn right"), turns(90)).icon("rotate-cw")),
            of_ticked(ui::button_with(say!("Take out"), takes).icon("trash")),
            ui::button(say!("Take back"), back)
                .icon("undo-2")
                .off(held.before.is_empty()),
            of_ticked(ui::button_with(say!("Save only the ticked pages"), saves)),
        ]
    }
}

fn picture_of(placed: &Placed, size: f64) -> Picture {
    let number = u32::try_from(placed.page.number).unwrap_or(u32::MAX);
    let picture = placed.pdf.item.picture().page(number).fit(size, size);
    if placed.turn == 0 {
        picture
    } else {
        picture.turn(placed.turn / 90)
    }
}
