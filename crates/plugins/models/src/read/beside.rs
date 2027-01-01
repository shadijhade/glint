//! Finds what a model names that lies beside it: its materials, its pictures and its data.

use super::Source;
use crate::model::{Beyond, Texture};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Place};
use glint_plugin::say;
use std::collections::HashSet;
use std::sync::Arc;

/// The names of pictures that aren't there.
#[derive(Debug, Default)]
pub struct Missing {
    first: Option<String>,
    all: HashSet<String>,
}

impl Missing {
    /// Keeps the `name` in mind.
    pub fn add(&mut self, name: &str) {
        self.first.get_or_insert_with(|| name.to_owned());
        self.all.insert(name.to_owned());
    }

    /// What is said of them: one sentence, as a model can name hundreds.
    #[must_use]
    pub fn notes(&self) -> Vec<String> {
        let said = self.first.as_ref().map(|name| {
            say!(
                "{n} pictures aren't there, such as “{name}”",
                n = self.all.len(),
                name = name
            )
        });
        said.into_iter().collect()
    }
}

/// What is said of a model with pictures of other things than its colors.
#[must_use]
pub fn more_pictures() -> String {
    say!("Its pictures for bumps, gloss and glow stay behind")
}

impl Source<'_> {
    /// The file that the model calls `name`, if it is there. The name can be a path. One on another PC, or further away than
    /// in a folder beside the model, is looked for where the model is.
    pub fn beside(&self, name: &str) -> Done<Option<Item>> {
        if self.is_alone {
            return Ok(None);
        }
        let steps = name.split(['\\', '/']).filter(|step| !step.is_empty() && *step != ".");
        let steps: Vec<&str> = steps.collect();
        let Some(file) = steps.last() else { return Ok(None) };
        if file.contains([':', '*', '?', '"', '<', '>', '|']) {
            return Ok(None);
        }
        if let [folder, _] = *steps
            && !name.starts_with('/')
            && folder != ".."
            && !folder.contains(':')
            && let Some(near) = self.allowed_at(&self.item.beside(&steps.join("\\"))?)?
        {
            return Ok(Some(near));
        }
        self.allowed_at(&self.item.beside(file)?)
    }

    /// What there is at a `place`. One that the plugin may not look at is as good as empty.
    fn allowed_at(&self, place: &Place) -> Done<Option<Item>> {
        match self.home.item_at(&place.path) {
            Err(Fault::Refused(_)) => Ok(None),
            end => end,
        }
    }

    /// The picture that the model calls `name`. When it isn't there, its name goes into `missing`.
    pub fn picture(&self, name: &str, beyond: [Beyond; 2], missing: &mut Missing) -> Done<Option<Arc<Texture>>> {
        let Some(file) = self.beside(name)? else {
            missing.add(name);
            return Ok(None);
        };
        let bytes = self.home.bytes(&file, 0, None)?;
        Ok(Some(Arc::new(Texture {
            beside: Some(file.within(self.item.parent()).to_owned()),
            name: file.name,
            bytes: bytes.into(),
            beyond,
        })))
    }
}
