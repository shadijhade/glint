//! The settings of "Resize and convert" that are kept: the last ones, and those with a name.

use crate::making::recipe::{Flip, Keep, Measure, Recipe, SAME, Way};
use glint_plugin::fault::Done;
use glint_plugin::{say, store};
use serde_json::{Map, json};

const KEY: &str = "recipes";

/// The settings as they are the first time: photos for the web.
fn first() -> Recipe {
    Recipe {
        size: Measure::Longest,
        pixels: 1920.0,
        percent: 50.0,
        enlarges: false,
        shape: SAME.into(),
        other_shape: "5:4".into(),
        by: Way::Cut,
        keep: Keep::Middle,
        ground: "#ffffff".into(),
        turn: 0.0,
        flip: Flip::None,
        brightness: 0.0,
        contrast: 0.0,
        saturation: 0.0,
        sharpness: 0.0,
        format: SAME.into(),
        quality: 85.0,
        names: say!("{name} small"),
    }
}

/// All settings that are kept.
#[derive(Debug, Clone)]
pub struct Recipes {
    /// Those with which pictures were made last.
    pub last: Recipe,
    /// Those that the person gave a name, as they stand in the field.
    named: Vec<(String, Recipe)>,
}

/// Where a name stands that is a number: before all others, and by how large it is. A script had them so.
fn number_in(name: &str) -> Option<u32> {
    let number: u32 = name.parse().ok()?;
    (number < u32::MAX && number.to_string() == name).then_some(number)
}

impl Recipes {
    /// What is kept. What an earlier version of the plugin didn't keep is as it is the first time.
    pub async fn read() -> Done<Self> {
        let (kept, first) = (store::get(KEY).await?, first());
        let mut own = Self {
            last: Recipe::read(&kept["last"], &first),
            named: Vec::new(),
        };
        for (name, recipe) in kept["named"].as_object().into_iter().flatten() {
            own.set(name, Recipe::read(recipe, &first));
        }
        Ok(own)
    }

    /// Keeps them.
    pub async fn keep(&self) -> Done {
        let named = self.named.iter().map(|(name, recipe)| (name.clone(), recipe.written()));
        let named: Map<String, _> = named.collect();
        store::set(KEY, &json!({ "last": self.last.written(), "named": named })).await
    }

    /// The names.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.named.iter().map(|(name, _)| name.as_str())
    }

    /// The settings with this name.
    #[must_use]
    pub fn of(&self, name: &str) -> Option<&Recipe> {
        let own = self.named.iter().find(|(own, _)| own == name);
        own.map(|(_, recipe)| recipe)
    }

    /// Has these settings by this name from now on.
    pub fn set(&mut self, name: &str, recipe: Recipe) {
        if let Some((_, had)) = self.named.iter_mut().find(|(own, _)| own == name) {
            *had = recipe;
            return;
        }
        let at = number_in(name).map_or(self.named.len(), |number| {
            let is_before = |(own, _): &(String, Recipe)| number_in(own).is_some_and(|own| own < number);
            self.named.iter().take_while(|own| is_before(own)).count()
        });
        self.named.insert(at, (name.to_owned(), recipe));
    }

    /// Forgets those with this name.
    pub fn forget(&mut self, name: &str) {
        self.named.retain(|(own, _)| own != name);
    }
}
