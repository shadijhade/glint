//! The preview of a file, also in Quick Look.

use super::one::One;
use crate::media::inspect::inspect;
use crate::media::types::Wanted;
use glint_plugin::fault::Done;
use glint_plugin::page::{View, ui};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use std::rc::Rc;

/// What a file is looked at for when somebody looks at it alone.
pub const ALL: Wanted = Wanted {
    is_quick: false,
    has_cover: true,
    has_sidecars: true,
};

/// Shows what a file says of itself.
pub async fn preview(stay: Stay) -> Done<Option<View>> {
    let item = stay.item()?;
    if item.size == 0.0 {
        let note = || ui::note_in(say!("This file is empty"), "warn");
        return Ok(ui::view(move || ui::page(say!("Media Info"), vec![note()])));
    }
    let report = Rc::new(inspect(&item, ALL).await?);
    let one = Rc::new(One::default());
    Ok(ui::view(move || glint_plugin::page::Leaf {
        title: None,
        blocks: one.blocks(&stay, &item, &report),
    }))
}
