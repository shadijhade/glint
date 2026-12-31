//! One part of a look alone: what a right click on a small window offers, so that the look that is on keeps all the
//! rest.

use super::parts::name_of_part;
use super::work::{How, Work, sides_of};
use crate::making::mix::{Mix, Which, blended};
use crate::making::theme::{PARTS, Part, Theme, is_alike_in};
use crate::sdk::fault::Done;
use crate::sdk::page::TilesOf;
use crate::t;

/// What stands before the entry for a part.
const fn sign_of(part: Part) -> &'static str {
    match part {
        Part::Colors => "palette",
        Part::Background => "mountain-snow",
        Part::Shapes => "shapes",
        Part::Files => "folder-open",
        Part::Bars => "panel-top",
        Part::Text => "type",
        Part::Stickers => "sticker",
    }
}

fn label_of(part: Part) -> String {
    match part {
        Part::Colors => t!("Only its colors"),
        Part::Background => t!("Only its background"),
        Part::Shapes => t!("Only its shapes"),
        Part::Files => t!("Only its folders and files"),
        Part::Bars => t!("Only its header and bars"),
        Part::Text => t!("Only its letters"),
        Part::Stickers => t!("Only its stickers"),
    }
}

/// Has the look that is on take these `parts` of `theme`.
pub async fn takes(work: &Work, theme: &Theme, parts: &[Part], label: String) -> Done {
    let sides = sides_of(theme).await?;
    let mix = Mix {
        colors: if parts.contains(&Part::Colors) { 100.0 } else { 0.0 },
        parts: parts.iter().map(|part| (*part, Which::Other)).collect(),
    };
    let make = |now: &Theme| {
        let own = work.sides();
        let seen = |one: &Theme, is_dark: bool| {
            let sides = if std::ptr::eq(one, theme) { &sides } else { &*own };
            sides.of(is_dark).clone()
        };
        blended(now, theme, &mix, &seen)
    };
    work.change(label, make, How::default()).await
}

/// `tiles` with the entries for a list of looks: each part that the one that is on has otherwise. `after` is called
/// once it has it.
pub fn alone<Of: Clone + 'static>(
    tiles: TilesOf<Of>,
    work: &Work,
    look_of: impl Fn(&Of) -> &Theme + Clone + 'static,
    after: impl Fn() + Clone + 'static,
) -> TilesOf<Of> {
    PARTS.into_iter().fold(tiles, |tiles, part| {
        let (theirs, now) = (look_of.clone(), work.theme());
        let press = {
            let (work, look_of, after) = (work.clone(), look_of.clone(), after.clone());
            move |one: Of| {
                let (work, look_of, after) = (work.clone(), look_of.clone(), after.clone());
                async move {
                    takes(&work, look_of(&one), &[part], name_of_part(part)).await?;
                    after();
                    Ok(())
                }
            }
        };
        let when = move |one: &Of| !is_alike_in(part, &now, theirs(one));
        tiles.entry(label_of(part), Some(sign_of(part)), when, press)
    })
}
