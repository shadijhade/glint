//! What comes to the tab "Stickers" from files: a picture is on the pad in cells, and a drawing is a sticker as it is.

use super::desk::Desk;
use super::uses::{new_drawing, new_name, stuck_on};
use crate::does;
use crate::making::pixels::brought::pad_from;
use crate::pages::of_picture::PICTURES;
use crate::pages::svg::{DRAWINGS, bring, shapes_of};
use crate::pages::work::Work;
use crate::sdk::fault::{Done, Fault};
use crate::sdk::files::{self, Item};
use crate::sdk::page::{Block, ui};
use crate::sdk::run;
use crate::t;
use serde_json::Value as Json;
use std::pin::Pin;
use std::rc::Rc;

/// How many pixels a picture has to a side when it is put into cells.
const LARGE: f64 = 256.0;

/// How many cells it has at least.
const CELLS: usize = 24;

/// What the names of pictures end in that aren't drawings.
fn photos() -> Vec<&'static str> {
    let others = PICTURES.iter().filter(|kind| !DRAWINGS.contains(kind));
    others.copied().collect()
}

async fn to_pad(desk: &Desk, item: &Item) -> Done {
    let seen = item.picture().fit(LARGE, LARGE).pixels().await?;
    let size = desk.board().pad().size.max(CELLS);
    match pad_from(&seen, size) {
        Some(pad) => desk.begins(new_drawing("picture", pad)).await,
        None => Err(Fault::Said(t!("There is nothing to see in it"))),
    }
}

/// The drawing in a file, once it is read.
type Read<'item> = Pin<Box<dyn Future<Output = Done<String>> + 'item>>;

async fn to_window(work: &Work, items: &[Item]) -> Done {
    let read = items.iter().map(|item| -> Read<'_> { Box::pin(shapes_of(item)) });
    let all: Done<Vec<String>> = run::all(read.collect()).await.into_iter().collect();
    let all = all?;
    let sticks = |theme: &_| {
        let mut theme = Clone::clone(theme);
        for shapes in &all {
            theme = stuck_on(&theme, &new_name("file"), shapes)?;
        }
        Ok(theme)
    };
    bring(work, t!("Sticker"), sticks).await
}

/// Has the page take files: a picture for the pad, and drawings to stick on.
#[must_use]
pub fn takes_drawings(work: &Work, desk: &Rc<Desk>) -> Vec<Block> {
    let sticks = does!([work] |items: Vec<Json>| {
        let items: Vec<Item> = items.iter().map(Item::read).collect();
        to_window(&work, &items).await
    });
    let draws = does!([desk] |items: Vec<Json>| {
        match items.first() {
            Some(item) => to_pad(&desk, &Item::read(item)).await,
            None => Ok(()),
        }
    });
    vec![
        ui::dropped(t!("Stick it on"), sticks).types(&DRAWINGS).into(),
        ui::dropped(t!("Draw it in cells"), draws).types(&photos()).into(),
    ]
}

/// Asks for a picture to have on the pad, or for a drawing to stick on.
pub async fn pick_drawing(work: &Work, desk: &Desk) -> Done {
    let Some(item) = files::pick(&t!("A picture"), &PICTURES).await? else {
        return Ok(());
    };
    if DRAWINGS.contains(&item.kind().as_str()) {
        to_window(work, &[item]).await
    } else {
        to_pad(desk, &item).await
    }
}
