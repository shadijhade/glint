//! The columns in the list of files. A photo is read once for all of them.

use crate::pages::{says_nothing, size_text};
use crate::photo::place::coordinates;
use crate::photo::summary::{Summary, summary_of};
use crate::photo::when::date_of;
use glint_plugin::files::Item;
use glint_plugin::known;
use glint_plugin::page::Cell;
use glint_plugin::threads::apart;
use std::rc::Rc;

/// What is known of a photo. There is nothing of what is none, or can't be read.
type Seen = Option<Rc<Summary>>;

/// What is known of the photos of each list that Glint asks for now.
#[derive(Default)]
pub struct Known(known::Known<Seen>);

impl Known {
    /// What is known of a photo. One that is only online isn't downloaded for that.
    pub async fn of(&self, item: &Item) -> Seen {
        if item.is_online {
            return None;
        }
        self.0.of(item, look).await
    }
}

async fn look(item: Item) -> Seen {
    let found = apart(&says_nothing(), move |_| summary_of(&item, true)).await;
    found.ok().flatten().map(Rc::new)
}

/// What a column says of a photo.
pub type Column = fn(&Summary) -> Cell;

/// The columns, by what `plugin.json` calls them.
pub const COLUMNS: [(&str, Column); 6] = [
    ("taken", |photo| photo.taken.map(date_of).map(Cell::date).into()),
    ("camera", |photo| (&photo.camera).into()),
    ("lens", |photo| (&photo.lens).into()),
    ("exposure", |photo| (&photo.exposure).into()),
    ("pixels", |photo| photo.size.as_ref().map(size_text).into()),
    ("place", |photo| {
        photo.place.as_ref().map(|place| coordinates(place, 4)).into()
    }),
];
