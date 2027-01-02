//! Two pictures that look alike, one over the other, to see which of them is better.

use super::removing::Chosen;
use crate::finding::files::File;
use crate::finding::photos::Photo;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, Leaf, ui};
use glint_plugin::picture::Picture;
use glint_plugin::{does, js, say};
use std::future::Future;

/// The most pixels that a picture has on a side here.
const LARGE: f64 = 1_600.0;

/// Shows a `photo` beside the best one of its `group`, and that one beside the next.
#[must_use]
pub fn close_up<F>(photo: &Photo, group: &[Photo], choices: &Chosen, back: impl Fn() -> F + 'static) -> Leaf
where
    F: Future<Output = Done> + 'static,
{
    let best = group.first().unwrap_or(photo);
    let (one, other) = if photo.file == best.file {
        (best, group.get(1).unwrap_or(photo))
    } else {
        (best, photo)
    };
    let files: Vec<File> = group.iter().map(|photo| photo.file.clone()).collect();
    let about = |photo: &Photo| {
        let (file, known) = (&photo.file, &photo.known);
        let goes = ui::switch(say!("Recycle it"), choices.borrow().is_ticked(file, &files)).id(&file.path);
        let pixels = format!("{} × {}", js::text(known.width), js::text(known.height));
        let facts = vec![
            (say!("Name"), Cell::from(&**file)),
            (say!("Folder"), Cell::from(file.parent())),
            (say!("Pixels"), Cell::from(pixels)),
            (say!("Size"), Cell::size(file.size)),
            (say!("Changed"), Cell::date(file.modified)),
        ];
        let goes: Block = goes
            .on_switch(does!([choices, file] | goes: bool | {
                choices.borrow_mut().tick(&file, goes);
                Ok(())
            }))
            .into();
        vec![ui::facts(facts), goes]
    };
    let large = |photo: &Photo| -> Picture { photo.file.picture().fit(LARGE, LARGE) };
    let (one_name, other_name) = (&one.file.name, &other.file.name);
    ui::page(
        say!("“{one}” and “{other}”", one = one_name, other = other_name),
        vec![
            ui::compare(
                large(one),
                large(other),
                say!(
                    "“{one}” and “{other}”, one over the other",
                    one = one_name,
                    other = other_name
                ),
            ),
            ui::columns(vec![about(one), about(other)]),
            ui::button(say!("Back"), back)
                .main()
                .icon("arrow-left")
                .keys("Escape")
                .into(),
        ],
    )
}
