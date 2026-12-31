//! The look as other people see it: those who see fewer colors or nothing sharply, and everybody in bright sun.

use super::studio::{Side, Studio};
use crate::does;
use crate::making::color::middle;
use crate::making::eyes::{EYES, Eye, alike, seen_through, through};
use crate::making::modes::of;
use crate::making::poster::{ALONE, drawn_window};
use crate::making::samples::{Words, alike_of};
use crate::making::theme::Theme;
use crate::sdk::looks::{self, Shows};
use crate::sdk::now;
use crate::sdk::page::{Block, ui};
use crate::sdk::picture::{Picture, Seen};
use crate::sdk::words::say;
use crate::t;
use glint_model::i18n;
use serde_json::Value as Json;
use std::cell::Cell;
use std::rc::Rc;

/// How many pairs of signs that look alike are shown.
const MOST: usize = 5;

/// What the color `key` is called.
fn name_of(key: &str) -> String {
    match key {
        "red" => t!("Red"),
        "orange" => t!("Orange"),
        "yellow" => t!("Yellow"),
        "green" => t!("Green"),
        "teal" => t!("Teal"),
        "blue" => t!("Blue"),
        "purple" => t!("Purple"),
        "pink" => t!("Pink"),
        "accent" => t!("Accent"),
        _ => t!("Folders"),
    }
}

/// The eye for which nothing is sharp. All others only see other colors.
const BLUR: &str = "blur";

/// How few pixels a window has in which nothing small is left.
const FEW: (f64, f64) = (64.0, 40.0);

/// The page.
struct Eyes {
    studio: Studio,
    chosen: Cell<&'static Eye>,
}

/// The page of the look through other eyes.
#[must_use]
pub fn eyes(studio: &Studio) -> Rc<dyn Side> {
    let [first, ..] = &EYES;
    Rc::new(Eyes {
        studio: studio.clone(),
        chosen: Cell::new(first),
    })
}

/// Two colors that look alike, as they are seen, and what they are of.
struct Alike {
    one: String,
    other: String,
    text: String,
}

impl Eyes {
    /// The look for everybody, and for those with other eyes.
    fn both_for(&self, eye: &Eye) -> [Seen; 2] {
        let work = self.studio.work();
        let theme = work.theme();
        if eye.id == BLUR {
            // What Glint draws can't be blurred, so that this window is drawn here.
            let window = Picture::of_bytes(drawn_window(&theme, &work.seen()).into_bytes());
            let blurred = window.resize(FEW.0, FEW.1).resize(ALONE.wide, ALONE.high);
            return [window.into(), blurred.into()];
        }
        let seen = |theme: &Theme| looks::picture(theme, work.is_dark(), Shows::default());
        let sides = work.sides();
        [
            seen(&theme),
            seen(&seen_through(&theme, eye.id, &sides.light, &sides.dark)),
        ]
    }

    /// Which signs can't be told apart then, each pair in the colors that they are seen in.
    fn mixed_up(&self, eye: &Eye) -> Vec<Block> {
        let work = self.studio.work();
        let (theme, seen) = (work.theme(), work.seen());
        let color = |key: &str| through(eye.id, &middle(of(&seen, key)));
        let pairs = alike(&seen, eye.id).into_iter().take(MOST);
        let rows: Vec<Alike> = pairs
            .map(|(one, other)| Alike {
                one: color(one),
                other: color(other),
                text: i18n::list(&[name_of(one), name_of(other)]),
            })
            .collect();
        if rows.is_empty() {
            return vec![ui::note_in(t!("The icons can still be told apart"), "good")];
        }
        let words = |text| Words {
            text,
            font: theme.get("font").and_then(Json::as_str),
            is_from_right: now::app().is_right_to_left,
        };
        let drawn: Vec<(&str, &str, Words<'_>)> = rows
            .iter()
            .map(|row| (&*row.one, &*row.other, words(&row.text)))
            .collect();
        let drawing = alike_of(&drawn, &theme, &seen);
        let texts: Vec<String> = rows.iter().map(|row| row.text.clone()).collect();
        vec![
            ui::text(t!("What looks alike this way")),
            ui::picture(Picture::of_bytes(drawing.into_bytes()), i18n::list(&texts)).into(),
        ]
    }
}

impl Side for Eyes {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, chosen) = (&self, self.chosen.get());
        let at = EYES.iter().position(|eye| eye.id == chosen.id).unwrap_or(0);
        let tabs = EYES
            .iter()
            .map(|eye| (say(eye.label), Some(eye.icon.to_owned())))
            .collect();
        let [everybody, others] = self.both_for(chosen);
        vec![
            ui::tabs(
                at,
                tabs,
                does!([me] |at: usize| {
                    if let Some(eye) = EYES.get(at) {
                        me.chosen.set(eye);
                    }
                    Ok(())
                }),
            ),
            ui::compare(everybody, others, say(chosen.label)),
            ui::text(say(chosen.detail)),
            (chosen.id != BLUR).then(|| self.mixed_up(chosen)).into(),
        ]
    }
}
