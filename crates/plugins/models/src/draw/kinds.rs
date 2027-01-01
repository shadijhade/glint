//! Sorts the triangles of a shape by what they let through, as each kind is looked at in its own way.

use super::Shape;
use super::coats::Coat;
use crate::memory::push;
use crate::model::{small, three};
use glint_plugin::fault::Done;

/// The numbers of the triangles of each kind.
#[derive(Debug, Default)]
pub struct Kinds {
    /// Those that let nothing through. Without this, it is all of them.
    pub solid: Option<Vec<u32>>,
    /// Those whose picture has holes, such as leaves.
    pub cut: Vec<u32>,
    /// Those that one can see something through, such as glass.
    pub clear: Vec<u32>,
}

/// Whether something can be seen through a packed `color`.
fn is_see_through(color: u32) -> bool {
    color != 0 && color >> 24 < 255
}

impl Kinds {
    /// Those of a `shape` that wears this `coat`.
    pub fn of(shape: &Shape, coat: &Coat) -> Done<Self> {
        let is_plain = coat
            .surfaces
            .iter()
            .all(|surface| !surface.is_clear && surface.cut == 0.0);
        let colors = coat
            .colors
            .as_deref()
            .filter(|colors| colors.iter().any(|color| is_see_through(*color)));
        let mut kinds = Self::default();
        if is_plain && colors.is_none() {
            return Ok(kinds);
        }
        let mut solid = Vec::new();
        for number in 0..shape.triangles.len() / 3 {
            let own = shape
                .numbers
                .as_ref()
                .map_or(number, |numbers| numbers[number] as usize);
            let surface = coat.surface_at(own);
            // One of its corners is enough.
            let has_clear = || colors.is_some_and(|colors| three(colors, own * 3).into_iter().any(is_see_through));
            let kind = if surface.is_clear || has_clear() {
                &mut kinds.clear
            } else if surface.cut > 0.0 {
                &mut kinds.cut
            } else {
                &mut solid
            };
            push(kind, small(number))?;
        }
        kinds.solid = Some(solid);
        Ok(kinds)
    }
}
