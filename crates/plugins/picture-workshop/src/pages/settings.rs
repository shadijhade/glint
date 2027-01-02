//! The fields for the settings of "Resize and convert", and two that other pages have, too.

use crate::making::formats::{FORMATS, can_have_several, format_for};
use crate::making::recipe::{Flip, Keep, Measure, OTHER, Recipe, SAME, Way, ratio_of};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Field, ui};
use glint_plugin::talk::Going;
use glint_plugin::{does, say};
use std::future::Future;
use std::rc::Rc;

/// Takes what the person changed.
pub type Set = Rc<dyn Fn(Box<dyn FnOnce(&mut Recipe)>) -> Going<Done>>;

const SHAPES: [&str; 7] = ["1:1", "4:3", "3:4", "3:2", "2:3", "16:9", "9:16"];

/// The most choices that a field can have.
pub const MOST_CHOICES: usize = 1_000;

/// The field for which of the `items` is looked at, if there are several.
#[must_use]
pub fn picture_field<F>(items: &[Item], looked: &Item, change: impl Fn(Item) -> F + 'static) -> Block
where
    F: Future<Output = Done> + 'static,
{
    if items.len() < 2 {
        return Block::Nothing;
    }
    let choices = items.iter().take(MOST_CHOICES);
    let choices = choices.map(|item| (item.path.clone(), item.name.clone())).collect();
    let items = Rc::new(items.to_vec());
    let change = Rc::new(change);
    ui::choice(say!("Picture"), &looked.path, choices)
        .on_text(does!([items, change] | path: String | {
            match items.iter().find(|item| item.path == path) {
                Some(item) => change(item.clone()).await,
                None => Ok(()),
            }
        }))
        .into()
}

/// Says that only the first of the `n` pictures in a file is in the new one, if there are several.
#[must_use]
pub fn first_only(item: &Item, n: f64) -> Block {
    if n < 2.0 || !can_have_several(&item.kind()) {
        return Block::Nothing;
    }
    ui::note_in(
        say!("Only the first of its {n} pictures is in the new file", n = n),
        "warn",
    )
}

/// Calls `set` with what a field holds.
macro_rules! sets {
    ($set:ident, | $value:ident : $kind:ty | $recipe:ident . $part:ident = $new:expr) => {
        does!([$set] | $value: $kind | { $set(Box::new(move |$recipe: &mut Recipe| $recipe.$part = $new)).await })
    };
}

/// The fields for how large the pictures become.
#[must_use]
pub fn size_fields(recipe: &Recipe, set: &Set) -> Block {
    let sizes = [
        (Measure::Same, say!("As it is")),
        (Measure::Longest, say!("Longest side")),
        (Measure::Width, say!("Width")),
        (Measure::Height, say!("Height")),
        (Measure::Percent, say!("Percent")),
    ];
    let size = ui::choices(say!("Size"), &recipe.size, sizes).on_change(sets!(set, |size: Measure| recipe.size = size));
    let more = match recipe.size {
        Measure::Same => Vec::new(),
        Measure::Percent => vec![
            ui::slider(say!("Percent"), recipe.percent)
                .min(1.0)
                .max(400.0)
                .more("unit", "%")
                .on_number(sets!(set, |percent: f64| recipe.percent = percent))
                .into(),
        ],
        Measure::Longest | Measure::Width | Measure::Height => vec![
            ui::number(say!("Pixels"), Some(recipe.pixels))
                .min(1.0)
                .max(30_000.0)
                .more("unit", "px")
                .on_number(does!([set] | pixels: f64 | {
                    // No pixels are as good as an empty box.
                    if pixels > 0.0 {
                        set(Box::new(move |recipe: &mut Recipe| recipe.pixels = pixels)).await?;
                    }
                    Ok(())
                }))
                .into(),
            ui::switch(say!("Enlarge small pictures"), recipe.enlarges)
                .on_switch(sets!(set, |enlarges: bool| recipe.enlarges = enlarges))
                .into(),
        ],
    };
    Block::Many(vec![size.into(), Block::Many(more)])
}

/// The fields for the shape of the pictures.
#[must_use]
pub fn shape_fields(recipe: &Recipe, set: &Set) -> Block {
    let mut shapes = vec![(SAME.to_owned(), say!("As it is"))];
    shapes.extend(SHAPES.map(|shape| (shape.to_owned(), shape.to_owned())));
    shapes.push((OTHER.to_owned(), say!("Another one")));
    let shape =
        ui::choice(say!("Shape"), &recipe.shape, shapes).on_text(sets!(set, |shape: String| recipe.shape = shape));
    let other = (recipe.shape == OTHER).then(|| {
        let field = ui::input(say!("Width to height"), &recipe.other_shape);
        let field = if ratio_of(&recipe.other_shape).is_some() {
            field
        } else {
            field.more("hint", say!("Write it as 5:4"))
        };
        field.on_text(sets!(set, |shape: String| recipe.other_shape = shape))
    });
    let way = (recipe.shape != SAME).then(|| {
        let ways = [
            (Way::Cut, say!("Cut off the edges")),
            (Way::Ground, say!("Put it on a ground")),
        ];
        let by = ui::choices(say!("To get there"), &recipe.by, ways).on_change(sets!(set, |by: Way| recipe.by = by));
        let how: Field = match recipe.by {
            Way::Cut => {
                let parts = [
                    (Keep::Start, say!("Top or left")),
                    (Keep::Middle, say!("Middle")),
                    (Keep::End, say!("Bottom or right")),
                ];
                ui::choices(say!("What stays"), &recipe.keep, parts)
                    .on_change(sets!(set, |keep: Keep| recipe.keep = keep))
            }
            Way::Ground => ui::color(say!("Color of the ground"), &recipe.ground)
                .on_text(sets!(set, |ground: String| recipe.ground = ground)),
        };
        vec![by.into(), how.into()]
    });
    Block::Many(vec![shape.into(), other.into(), way.into()])
}

/// The fields for how the pictures look.
#[must_use]
pub fn look_fields(recipe: &Recipe, set: &Set) -> Block {
    let turns = [
        (0.0, say!("No")),
        (90.0, say!("To the right")),
        (180.0, say!("Halfway round")),
        (270.0, say!("To the left")),
    ];
    let flips = [
        (Flip::None, say!("No")),
        (Flip::Sideways, say!("Sideways")),
        (Flip::UpsideDown, say!("Upside down")),
    ];
    let slider = |label: String, value: f64| ui::slider(label, value).min(-100.0).max(100.0);
    let fields = [
        ui::choices(say!("Turn"), &recipe.turn, turns).on_change(sets!(set, |turn: f64| recipe.turn = turn)),
        ui::choices(say!("Flip"), &recipe.flip, flips).on_change(sets!(set, |flip: Flip| recipe.flip = flip)),
        slider(say!("Light"), recipe.brightness).on_number(sets!(set, |light: f64| recipe.brightness = light)),
        slider(say!("Contrast"), recipe.contrast).on_number(sets!(set, |contrast: f64| recipe.contrast = contrast)),
        slider(say!("Color"), recipe.saturation).on_number(sets!(set, |color: f64| recipe.saturation = color)),
        ui::slider(say!("Sharpness"), recipe.sharpness)
            .on_number(sets!(set, |sharpness: f64| recipe.sharpness = sharpness)),
    ];
    Block::Many(fields.map(Block::from).into())
}

/// The fields for the format of these pictures.
#[must_use]
pub fn format_fields(recipe: &Recipe, items: &[Item], set: &Set) -> Block {
    let mut formats = vec![(SAME.to_owned(), say!("As it is"))];
    formats.extend(FORMATS.map(|format| (format.kind.to_owned(), format.title.to_owned())));
    let has_quality = items
        .iter()
        .any(|item| format_for(&item.kind(), Some(&recipe.format)).has_quality);
    let format = ui::choice(say!("Format"), &recipe.format, formats)
        .on_text(sets!(set, |format: String| recipe.format = format));
    let quality = has_quality.then(|| {
        ui::slider(say!("Quality"), recipe.quality)
            .min(1.0)
            .more("unit", "%")
            .on_number(sets!(set, |quality: f64| recipe.quality = quality))
    });
    Block::Many(vec![format.into(), quality.into()])
}
