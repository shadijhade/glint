//! The files that lie beside a model which can't hold everything itself, and names for all of them that are free.

use super::pictures::Pictures;
use super::text::joined;
use crate::model::Material;
use glint_plugin::fault::Done;
use glint_plugin::files::{Item, Writes};
use glint_plugin::letters;
use glint_plugin::threads::Home;
use std::collections::HashSet;

/// The name `stem`, or that with a number behind it when there is a file already that has it and one of the `types`.
pub fn free_name(item: &Item, stem: &str, types: &[&str], home: &Home) -> Done<String> {
    let mut number = 1;
    loop {
        let name = if number == 1 {
            stem.to_owned()
        } else {
            format!("{stem} ({number})")
        };
        let mut is_taken = false;
        for kind in types {
            is_taken |= home.item_at(&item.beside(&format!("{name}.{kind}"))?.path)?.is_some();
        }
        if !is_taken {
            return Ok(name);
        }
        number += 1;
    }
}

/// How much is kept of the name that a picture has in a model. A file can't have more than 255 letters in its name.
const MOST_LETTERS: usize = 80;

/// The names of the files that pictures have beside a model, in their order.
#[derive(Debug, Clone, Default)]
pub struct Names {
    names: Vec<String>,
    pictures: Pictures,
}

impl Names {
    /// Those of the `pictures` of a model that is called `stem`. Those that are there already stay.
    pub fn of(pictures: &Pictures, item: &Item, stem: &str, home: &Home) -> Done<Self> {
        let mut names = Vec::new();
        // Windows takes "Wood.png" and "wood.png" for the same file.
        let mut taken = HashSet::new();
        for (number, picture) in pictures.0.iter().enumerate() {
            let plain = joined(without_type(&picture.texture.name), "-", |letter| {
                letters::is_space(letter) || "\\/:*?\"<>|".contains(letter) || letters::is_control(letter)
            });
            // Some programs give a picture the whole path that it has had, and the end of that says most.
            let count = plain.chars().count();
            let mut own: String = plain.chars().skip(count.saturating_sub(MOST_LETTERS)).collect();
            if own.is_empty() {
                own = (number + 1).to_string();
            }
            let name = if let Some(beside) = &picture.texture.beside {
                beside.clone()
            } else {
                let mut next = 1;
                loop {
                    let more = if next > 1 { format!("-{next}") } else { String::new() };
                    let free = format!("{stem}-{own}{more}.{}", picture.kind());
                    if !taken.contains(&free.to_lowercase()) && home.item_at(&item.beside(&free)?.path)?.is_none() {
                        break free;
                    }
                    next += 1;
                }
            };
            taken.insert(name.to_lowercase());
            names.push(name);
        }
        Ok(Self {
            names,
            pictures: pictures.clone(),
        })
    }

    /// The first name.
    #[must_use]
    pub fn first(&self) -> Option<&str> {
        self.names.first().map(String::as_str)
    }

    /// The name of the picture that a `material` has.
    #[must_use]
    pub fn of_material(&self, material: &Material) -> Option<&str> {
        self.names.get(self.pictures.place_of(material)?).map(String::as_str)
    }

    /// Writes the pictures beside `item` that aren't there yet.
    pub fn write(&self, pictures: &Pictures, item: &Item, home: &Home) -> Done {
        for (picture, name) in pictures.0.iter().zip(&self.names) {
            if picture.texture.beside.is_none() && !name.is_empty() {
                let mut file = home.write(&item.beside(name)?, Writes::default());
                file.add(&picture.bytes)?;
                file.finish()?;
            }
        }
        Ok(())
    }
}

/// A name without the type behind its last point.
fn without_type(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, kind)) if !kind.is_empty() && kind.chars().all(letters::is_word) => stem,
        _ => name,
    }
}
