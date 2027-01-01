//! What a model has in the lists of files: its thumbnail, and the columns "Dimensions" and "Triangles".

use super::frame::{Ups, frame_of};
use super::numbers::{sides_of, sides_text};
use super::opened::Opened;
use super::stage::{CORNER, Scene, picture_of, wish_of};
use crate::read::glance::{Glance, counted, glance_at, is_small, look_at};
use crate::read::{Source, sliced, threemf};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::Cell;
use glint_plugin::picture::{Picture, Pixels};
use glint_plugin::run::Turns;
use glint_plugin::threads::{Home, Says, apart};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

/// The most bytes of a file that is drawn: two are at a time, beside what is on a page. A 3MF is packed.
const MOST: f64 = 134_217_728.0;
const MOST_OF_3MF: f64 = 25_165_824.0;

/// Nobody is told how far a thumbnail is, or a column.
fn quiet() -> Says {
    Rc::new(|_, _| Box::pin(async { Ok(()) }))
}

/// What comes of an item, or nothing when that is broken, too large or has nothing to see in it.
fn or_nothing<T>(made: Done<Option<T>>) -> Done<Option<T>> {
    match made {
        Err(fault) if fault.is_for_person() => Ok(None),
        made => made,
    }
}

/// What can be shown of an item.
enum Found {
    Pixels(Pixels),
    File(Vec<u8>),
}

/// A model as one sees it first in the preview, without a ground behind it. A 3MF that is too large, or has no model in it,
/// shows what the program drew that wrote it.
pub async fn thumbnail(item: Item, size: u32) -> Done<Option<Picture>> {
    let is_package = item.kind() == "3mf";
    let is_drawn = item.size <= if is_package { MOST_OF_3MF } else { MOST };
    let (ups, says) = (Ups::kept().await?, quiet());
    let found = apart(&says, move |home| {
        let drawn = if is_drawn {
            or_nothing(draw(&item, size as usize, &ups, home).map(Some))?
        } else {
            None
        };
        if let Some(pixels) = drawn {
            return Ok(Some(Found::Pixels(pixels)));
        }
        if !is_package {
            return Ok(None);
        }
        let picture = or_nothing(threemf::picture_in(&source_of(&item, home)))?;
        Ok(picture.map(Found::File))
    });
    Ok(found.await?.map(|found| match found {
        Found::Pixels(pixels) => picture_of(&pixels),
        Found::File(bytes) => Picture::of_bytes(bytes),
    }))
}

fn source_of<'a>(item: &'a Item, home: &'a Home) -> Source<'a> {
    Source {
        item,
        home,
        pause: &|_, _| Ok(()),
        is_alone: false,
    }
}

fn draw(item: &Item, size: usize, ups: &Ups, home: &Home) -> Done<Pixels> {
    let shown = Opened::of(item, home, &|done, of| home.says(done, of))?;
    let up = frame_of(&shown.model.about, &item.kind(), ups, 1.0).up;
    let scene = Scene {
        size: (size, size),
        is_fitted: true,
        ..Scene::of(&shown.drawing, up, (shown.own, false))
    };
    shown.drawing.draw(&wish_of(&scene, CORNER))
}

/// The picture of a print that a slicer has put into its G-code.
pub async fn sliced(item: Item, size: u32) -> Done<Option<Picture>> {
    let says = quiet();
    let found = apart(&says, move |home| {
        or_nothing(sliced::picture_in(&source_of(&item, home), size))
    });
    Ok(found.await?.map(Picture::of_bytes))
}

/// What tells a file from others: its path, its size and when it was changed.
type Key = (String, u64, u64);

/// What is known of the files that were asked for last. Both columns are filled for all files in a folder.
#[derive(Default)]
pub struct Known {
    glances: RefCell<VecDeque<(Key, Option<Glance>)>>,
    /// Models are read one after another. Several at once would take too much memory.
    turns: Turns,
}

/// So many files are kept in mind. The columns of a file are asked for one right after the other.
const MOST_KNOWN: usize = 100;

impl Known {
    async fn glance(&self, item: &Item) -> Done<Option<Glance>> {
        // It would be downloaded for this.
        if item.is_online {
            return Ok(None);
        }
        let key = (item.path.clone(), item.size.to_bits(), item.modified.to_bits());
        if let Some((_, known)) = self.glances.borrow().iter().find(|(own, _)| *own == key) {
            return Ok(known.clone());
        }
        let glance = self.look(item).await?;
        let mut glances = self.glances.borrow_mut();
        if glances.len() >= MOST_KNOWN {
            glances.pop_front();
        }
        glances.push_back((key, glance.clone()));
        Ok(glance)
    }

    async fn look(&self, item: &Item) -> Done<Option<Glance>> {
        let (own, other, says) = (item.clone(), item.clone(), quiet());
        let first = apart(&says, move |home| {
            let pause = |done, of| home.says(done, of);
            let source = Source {
                pause: &pause,
                ..source_of(&own, home)
            };
            let is_empty = own.size <= 0.0;
            let glance = if is_empty {
                None
            } else {
                or_nothing(glance_at(&source).map(Some))?
            };
            // Nothing is known of one that is broken, and a model of it would say no more.
            Ok(match glance {
                Some(None) if is_small(&source) => Err(()),
                glance => Ok(glance.flatten()),
            })
        });
        if let Ok(known) = first.await? {
            return Ok(known);
        }
        let _turn = self.turns.turn().await;
        let look = apart(&says, move |home| {
            let pause = |done, of| home.says(done, of);
            or_nothing(
                look_at(&Source {
                    pause: &pause,
                    ..source_of(&other, home)
                })
                .map(Some),
            )
        });
        look.await
    }

    /// How large it is: "120 × 80 × 35 mm".
    pub async fn dimensions(&self, item: Item) -> Done<Cell> {
        let Some(glance) = self.glance(&item).await? else {
            return Ok(Cell::default());
        };
        let Some(bounds) = glance.bounds.filter(|bounds| !bounds.is_empty()) else {
            return Ok(Cell::default());
        };
        let frame = frame_of(&glance.about, &item.kind(), &Ups::kept().await?, 1.0);
        Ok(sides_text(sides_of(&bounds, frame)).into())
    }

    /// How many triangles there are. A cloud of points has none.
    pub async fn triangles(&self, item: Item) -> Done<Cell> {
        let count = self.glance(&item).await?.map(|glance| glance.triangles);
        Ok(count.filter(|count| *count > 0).map(counted).into())
    }
}
