//! What the person says of their printer, and what follows from it for a model: whether it fits, and how much plastic it
//! takes.

use crate::check::printer::{Fit, PLASTICS, Room, fit_of, length_of, plastic_in, weight_of};
use crate::model::Vector;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, ui};
use glint_plugin::{does, format, js, say, store};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::rc::Rc;

/// A printer, and how it is used.
#[derive(Debug, Clone, PartialEq)]
pub struct Printer {
    /// How large a thing can be that it makes.
    pub room: Room,
    /// The name of the plastic that it has.
    pub plastic: String,
    /// How much of the inside of a model is plastic, in percent.
    pub filling: f64,
}

/// How large a model is, in millimeters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measures {
    /// How wide, deep and high it is.
    pub sides: Vector,
    /// How large its surface is.
    pub surface: f64,
    /// How much is in it.
    pub volume: f64,
}

const KEY: &str = "printer";

impl Printer {
    /// The one that the person has said last. The first time it has a size that many printers have, and what most people
    /// print with.
    pub async fn kept() -> Done<Self> {
        let kept = store::get(KEY).await?;
        let number = |key: &str, first: f64| kept.get(key).and_then(Json::as_f64).unwrap_or(first);
        let plastic = kept.get("plastic").and_then(Json::as_str).unwrap_or("PLA");
        Ok(Self {
            room: Room {
                width: number("width", 256.0),
                depth: number("depth", 256.0),
                height: number("height", 256.0),
            },
            plastic: plastic.to_owned(),
            filling: number("filling", 15.0),
        })
    }

    async fn keep(&self) -> Done {
        let Room { width, depth, height } = self.room;
        let printer = json!({
            "width": js::num(width),
            "depth": js::num(depth),
            "height": js::num(height),
            "plastic": self.plastic,
            "filling": js::num(self.filling),
        });
        store::set(KEY, &printer).await
    }

    /// Whether a model with these `sides` fits into it.
    #[must_use]
    pub fn fit_text(&self, sides: Vector) -> Cell {
        match fit_of(sides, &self.room) {
            Fit::Standing => say!("Yes").into(),
            Fit::Lying => say!("On another side").into(),
            // Rounded down, as it wouldn't fit otherwise.
            Fit::Part(part) => Cell::chip(say!("Only at {n}%", n = (part * 100.0).floor().max(1.0))).tone("warn"),
        }
    }

    /// How many grams of plastic all of these models take together, and how many meters of filament.
    #[must_use]
    pub fn plastic_text(&self, models: &[Measures]) -> String {
        let each = models
            .iter()
            .map(|one| plastic_in(one.surface, one.volume, self.filling / 100.0));
        let volume = each.fold(0.0, |sum, volume| sum + volume);
        let plastic = PLASTICS.iter().find(|(name, _)| *name == self.plastic);
        let (_, density) = plastic.unwrap_or(&PLASTICS[0]);
        say!(
            "About {grams} g, {meters} m",
            grams = roughly(weight_of(volume, *density)),
            meters = roughly(length_of(volume))
        )
    }
}

/// A number that isn't sure: only small ones have a decimal.
fn roughly(number: f64) -> String {
    format::number(number, usize::from(number < 10.0))
}

/// Changes what a printer has in one place.
type Change<T> = fn(&mut Printer, T);

/// The fields for a `printer`. What the person changes is there the next time.
#[must_use]
pub fn fields(printer: &Rc<RefCell<Printer>>) -> Block {
    async fn set<T>(printer: &RefCell<Printer>, change: Change<T>, value: T) -> Done {
        let printer = {
            let mut printer = printer.borrow_mut();
            change(&mut printer, value);
            printer.clone()
        };
        printer.keep().await
    }
    let now = printer.borrow();
    let side = |label: String, length: f64, change: Change<f64>| {
        ui::number(label, Some(length))
            .min(1.0)
            .more("unit", say!("mm"))
            .on_number(does!([printer] | length: f64 | { set(&printer, change, length).await }))
    };
    let plastics = PLASTICS.iter().map(|(name, _)| {
        let label = if *name == "PA" {
            say!("Nylon")
        } else {
            (*name).to_owned()
        };
        ((*name).to_owned(), label)
    });
    let Room { width, depth, height } = now.room;
    vec![
        side(say!("Printer width"), width, |printer, width| {
            printer.room.width = width;
        })
        .into(),
        side(say!("Printer depth"), depth, |printer, depth| {
            printer.room.depth = depth;
        })
        .into(),
        side(say!("Printer height"), height, |printer, height| {
            printer.room.height = height;
        })
        .into(),
        ui::choice(say!("Plastic"), &now.plastic, plastics.collect())
            .on_text(does!([printer] | plastic: String | {
                set(&printer, |printer, plastic| printer.plastic = plastic, plastic).await
            }))
            .into(),
        ui::slider(say!("Infill"), now.filling)
            .step(5.0)
            .more("unit", "%")
            .on_number(does!([printer] | filling: f64 | {
                set(&printer, |printer, filling| printer.filling = filling, filling).await
            }))
            .into(),
    ]
    .into()
}
