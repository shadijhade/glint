//! The theme as a poster, wide or tall: a picture to show around, seen here before it is saved.

use super::put::put;
use super::said::Said;
use super::studio::{Side, Studio};
use crate::does;
use crate::making::letters::trimmed;
use crate::making::poster::{Credits, Shape, poster};
use crate::sdk::page::{Block, ui};
use crate::sdk::picture::Picture;
use crate::sdk::serve::Stay;
use crate::t;
use std::cell::Cell;
use std::rc::Rc;

/// How good a picture is written that can lose nothing.
const WHOLE: f64 = 85.0;

/// The page of it.
pub struct Placard {
    given: Stay,
    said: Rc<Said>,
    shape: Cell<Shape>,
}

/// The theme that `said` speaks of as a poster.
#[must_use]
pub fn placard(studio: &Studio, said: &Rc<Said>) -> Rc<Placard> {
    Rc::new(Placard {
        given: studio.given().clone(),
        said: Rc::clone(said),
        shape: Cell::new(Shape::Wide),
    })
}

impl Placard {
    fn drawn(&self) -> String {
        let author = self.said.words().author;
        let by = match trimmed(&author) {
            "" => String::new(),
            name => t!("by {name}", name = name),
        };
        let credits = Credits {
            by: &by,
            made: &t!("Made in Glint"),
        };
        poster(&self.said.theme(), &self.said.shown().seen, self.shape.get(), credits)
    }
}

impl Side for Placard {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, given, name) = (&self, &self.given, self.said.words().name);
        let svg: Rc<str> = self.drawn().into();
        let picture = Picture::of_bytes(svg.as_bytes());
        let shapes = [(Shape::Wide, t!("Landscape")), (Shape::Tall, t!("Portrait"))];
        let shapes = shapes.map(|(shape, label)| (shape.name().to_owned(), label));
        vec![
            ui::picture(picture.clone(), name.clone()).into(),
            ui::choice(t!("Orientation"), self.shape.get().name(), shapes.to_vec())
                .on_text(does!([me] |shape: String| {
                    me.shape.set(Shape::of(&shape).unwrap_or(Shape::Wide));
                    Ok(())
                }))
                .into(),
            ui::button(
                t!("Save the picture"),
                does!(
                    [given, name, picture] || {
                        put(&given, &name, ".png", async { picture.encode("png", WHOLE).await }).await
                    }
                ),
            )
            .main()
            .icon("image-down")
            .into(),
            ui::button(
                t!("Save it as a drawing"),
                does!(
                    [given, name, svg] || { put(&given, &name, ".svg", async { Ok(svg.as_bytes().to_vec()) }).await }
                ),
            )
            .icon("pen-tool")
            .into(),
            ui::text(t!("A drawing stays sharp at any size, but fewer programs can show it")),
        ]
    }
}
