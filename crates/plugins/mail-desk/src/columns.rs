//! The columns in the list of files. A message is read once for all of them.

use crate::mail::glimpse::{Glimpse, glimpse_of};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::known;
use glint_plugin::page::Cell;
use std::rc::Rc;

/// What is known of the messages of each list that Glint asks for now. It is nothing for a file that is no message.
#[derive(Default)]
pub struct Known(known::Known<Done<Option<Rc<Glimpse>>>>);

/// One of the columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "each is called what it has")]
pub enum Column {
    Subject,
    From,
    To,
    Sent,
    Attachments,
}

/// The columns, by what `plugin.json` calls them.
pub const COLUMNS: [(&str, Column); 5] = [
    ("subject", Column::Subject),
    ("from", Column::From),
    ("to", Column::To),
    ("sent", Column::Sent),
    ("attachments", Column::Attachments),
];

impl Known {
    /// What a column has of a message. One that is only online isn't downloaded for that.
    pub async fn value(&self, item: &Item, column: Column) -> Done<Cell> {
        if item.is_online {
            return Ok(Cell::default());
        }
        let look = |item: Item| async move { Ok(glimpse_of(&item).await?.map(Rc::new)) };
        let Some(glimpse) = self.0.of(item, look).await? else {
            return Ok(Cell::default());
        };
        let summary = &glimpse.summary;
        Ok(match column {
            Column::Subject => Cell::from(&*summary.subject),
            Column::From => Cell::from(&*summary.from),
            Column::To => Cell::from(&*summary.to),
            Column::Sent => summary.sent.into(),
            Column::Attachments => glimpse.count().await?.files.into(),
        })
    }
}
