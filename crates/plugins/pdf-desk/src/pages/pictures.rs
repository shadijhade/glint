//! "Pictures to PDF…": a PDF with one picture on each page.

use super::files::{name_for, name_of_all, write_draft};
use super::says_only;
use crate::pdf::draft::Draft;
use crate::pdf::value::{Dict, Value, list, name};
use crate::picture::embed::embed;
use crate::picture::paper::{POINTS_IN_MM, Paper, add_page};
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Filled, Leaf, Pick, Stands, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Says, apart, here};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

/// The widest margin, in millimeters.
const MOST_MARGIN: f64 = 50.0;

/// What the tiles are called.
const TILES: &str = "tiles";

impl fmt::Display for Paper {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Picture => "picture",
            Self::A4 => "a4",
            Self::Letter => "letter",
        })
    }
}

/// A picture, with the number that tells it from the others.
type Numbered = (usize, Item);

struct Held {
    ordered: Vec<Numbered>,
    ticked: Vec<usize>,
    name: String,
    paper: Paper,
    margin: f64,
}

struct Pictures {
    stay: Stay,
    held: RefCell<Held>,
}

/// Shows the chosen pictures, which can become a PDF.
pub async fn pictures(stay: Stay) -> Done<Option<View>> {
    let ordered = stay.items.iter().cloned().enumerate().collect();
    let this = Rc::new(Pictures {
        stay,
        held: RefCell::new(Held {
            ordered,
            ticked: Vec::new(),
            name: String::new(),
            paper: Paper::Picture,
            margin: 0.0,
        }),
    });
    Ok(ui::view(move || this.page()))
}

impl Pictures {
    fn take_out(&self, chosen: &[usize]) {
        let held = &mut *self.held.borrow_mut();
        held.ordered.retain(|(number, _)| !chosen.contains(number));
        held.ticked.retain(|number| !chosen.contains(number));
    }

    async fn make(&self) -> Done {
        let Some(first) = self.stay.items.first() else {
            return Ok(());
        };
        let (items, paper, margin, typed) = {
            let held = self.held.borrow();
            let items: Vec<Item> = held.ordered.iter().map(|(_, item)| item.clone()).collect();
            (items, held.paper, held.margin * POINTS_IN_MM, held.name.clone())
        };
        let suggested = name_of_all(&items.iter().collect::<Vec<&Item>>());
        let place = first.beside(&name_for(&typed, &suggested)?)?;
        let (stay, names) = (self.stay.clone(), Rc::new(items.clone()));
        let says: Says = Rc::new(move |done, of| {
            let (stay, names) = (stay.clone(), Rc::clone(&names));
            Box::pin(async move {
                let name = names.get(saturating_usize(done)).map(|item| item.name.as_str());
                stay.progress(Some((done, of)), name).await
            })
        });
        let own = items.clone();
        let draft = apart(&says, move |_| document_of_pictures(&own, paper, margin)).await?;
        let says = says_only(&self.stay, say!("Writing “{name}”", name = &place.name));
        let saved = apart(&says, move |_| write_draft(&draft, &place, false, &items)).await?;
        self.stay.notify(&say!("“{name}” is written", name = &saved.name));
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, held) = (self, self.held.borrow());
        let items: Vec<&Item> = held.ordered.iter().map(|(_, item)| item).collect();
        let name = ui::input(say!("Name of the new file"), held.name.as_str());
        let name = match &*items {
            [] => name,
            items => name.more("placeholder", name_of_all(items)),
        };
        let name = name.on_text(does!([this] | typed: String | {
            this.held.borrow_mut().name = typed;
            Ok(())
        }));
        let papers = [
            (Paper::Picture, say!("As the picture")),
            (Paper::A4, "A4".to_owned()),
            (Paper::Letter, "Letter".to_owned()),
        ];
        let paper =
            ui::choices(say!("Size of the pages"), &held.paper, papers).on_change(does!([this] | paper: Paper | {
                this.held.borrow_mut().paper = paper;
                Ok(())
            }));
        let margin = ui::number(say!("Margin"), Some(held.margin))
            .more("unit", say!("mm"))
            .min(0.0)
            .max(MOST_MARGIN)
            .on_amount(does!([this] | margin: Option<f64> | {
                this.held.borrow_mut().margin = margin.unwrap_or(0.0);
                Ok(())
            }));
        let tiles = ui::tiles(held.ordered.clone())
            .id(TILES)
            .picture(|(_, item): &Numbered| item.picture().fit(300.0, 300.0))
            .title(|(_, item)| item.name.clone())
            .stands(|(_, item)| Some(Stands::of(item)))
            .pick(Pick::Many)
            .picked(|(number, _)| held.ticked.contains(number))
            .on_change(does!([this] | ticked: Vec<Numbered> | {
                this.held.borrow_mut().ticked = ticked.iter().map(|(number, _)| *number).collect();
                Ok(())
            }))
            .on_order(does!([this] | moved: Vec<Numbered> | {
                this.held.borrow_mut().ordered = moved;
                Ok(())
            }))
            .entry(
                say!("Take out"),
                Some("trash"),
                |_| true,
                does!([this] | one: Numbered | {
                    let ticked = this.held.borrow().ticked.clone();
                    let chosen = if ticked.contains(&one.0) { ticked } else { vec![one.0] };
                    this.take_out(&chosen);
                    Ok(())
                }),
            );
        let numbers: Rc<Vec<usize>> = Rc::new(held.ordered.iter().map(|(number, _)| *number).collect());
        let takes = does!([this, numbers] | filled: Filled | {
            let rows = filled.rows(TILES).iter();
            let chosen: Vec<usize> = rows.filter_map(|row| numbers.get(*row).copied()).collect();
            this.take_out(&chosen);
            Ok(())
        });
        ui::page(
            say!("Pictures to PDF"),
            vec![
                name.into(),
                ui::columns(vec![vec![paper.into()], vec![margin.into()]]),
                ui::text(say!("Drag the pictures into the order you want.")),
                tiles.into(),
                ui::button_with(say!("Take out"), takes)
                    .icon("trash")
                    .off(held.ticked.is_empty())
                    .into(),
                ui::button(say!("Make the PDF"), does!([this] || { this.make().await }))
                    .main()
                    .more("closes", true)
                    .off(held.ordered.is_empty())
                    .into(),
            ],
        )
    }
}

fn document_of_pictures(items: &[Item], paper: Paper, margin: f64) -> Done<Draft> {
    let mut draft = Draft::new(Vec::new())?;
    let tree = draft.add(Value::Null);
    let (mut pages, count) = (Vec::new(), nearest_f64(items.len()));
    for (done, item) in items.iter().enumerate() {
        here()?.says(nearest_f64(done), count)?;
        let picture = embed(item, &draft)?;
        pages.push(Value::Ref(add_page(&draft, &picture, paper, margin, &tree)));
    }
    let count = Value::Number(nearest_f64(pages.len()));
    let all = Dict::with([("Type", name("Pages")), ("Kids", list(pages)), ("Count", count)]);
    draft.set(&tree, Value::Dict(all));
    let root = Dict::with([("Type", name("Catalog")), ("Pages", Value::Ref(tree))]);
    draft.trailer.set("Root", draft.added(Value::Dict(root)));
    Ok(draft)
}
