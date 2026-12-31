//! The part of the tab "Stickers" with several stickers at once: small windows of the look with them on, to choose from.

use super::arranged::{Signs, WAYS, Way, arranged, cleared, seed_of, signs_by_chance};
use super::desk::Desk;
use super::uses::{Drawing, having, no_room, swept};
use crate::does;
use crate::making::chance::new_seed;
use crate::making::js::{self, larger};
use crate::making::theme::{Theme, drawings_of, is_same, most_stickers, style_of, with_style};
use crate::pages::studio::Studio;
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::words::say;
use crate::t;
use glint_model::num::nearest_f64;
use serde_json::{Map, Value as Json};
use std::cell::Cell;
use std::rc::Rc;

/// How large a small window is beside the one that somebody works in.
const SMALL: f64 = 0.6;

/// `theme` for a small window: with stickers that are as small, and without the drawings that none of them shows.
fn small(theme: &Theme) -> Theme {
    let stickers = style_of(theme).get("stickers").and_then(Json::as_array);
    let stickers = stickers.map(Vec::as_slice).unwrap_or_default();
    let is_shown = |name: &str| {
        let own = |sticker: &Json| {
            sticker
                .get("draw")
                .and_then(Json::as_str)?
                .strip_prefix("own:")
                .map(|own| own == name)
        };
        stickers.iter().any(|sticker| own(sticker) == Some(true))
    };
    let left = drawings_of(theme).iter().filter(|(name, _)| is_shown(name));
    let left: Map<String, Json> = left.map(|(name, svg)| (name.clone(), svg.clone())).collect();
    let smaller = stickers.iter().map(|sticker| {
        let mut sticker = sticker.clone();
        let number = |key: &str, usual: f64| sticker.get(key).and_then(Json::as_f64).unwrap_or(usual);
        let [x, y] = ["x", "y"].map(|key| js::round(number(key, 24.0) * SMALL));
        let size = larger(12.0, js::round(number("size", 120.0) * SMALL));
        if let Some(sticker) = sticker.as_object_mut() {
            for (key, number) in [("x", x), ("y", y), ("size", size)] {
                sticker.insert(key.into(), js::num(number));
            }
        }
        sticker
    });
    let smaller: Vec<Json> = smaller.collect();
    with_style(
        theme,
        [
            ("drawings", Some(Json::Object(left))),
            ("stickers", Some(Json::Array(smaller))),
        ],
    )
}

/// The drawing as what is stuck on.
fn signs_of(drawing: &Drawing) -> Signs {
    let own = format!("own:{}", drawing.name);
    Signs {
        large: vec![(own.clone(), 1.0)],
        small: vec![own],
        cells: nearest_f64(drawing.pad.size),
    }
}

/// The small windows, and what they are made of.
pub struct Several {
    studio: Studio,
    seed: Cell<f64>,
    is_own: Cell<bool>,
}

/// One of them.
#[derive(Clone)]
struct Put {
    /// Which way it is.
    number: usize,
    way: &'static Way,
    look: Theme,
}

impl Several {
    /// Those for the look of the studio.
    #[must_use]
    pub fn new(studio: &Studio) -> Rc<Self> {
        Rc::new(Self {
            studio: studio.clone(),
            seed: Cell::new(new_seed()),
            is_own: Cell::new(false),
        })
    }

    /// `theme` with several put on in this way.
    fn made(&self, theme: &Theme, number: usize, way: &Way, drawing: &Drawing) -> Theme {
        let seed = seed_of(self.seed.get(), number);
        if self.is_own.get() {
            swept(&arranged(&having(theme, drawing), way, &signs_of(drawing), seed))
        } else {
            swept(&arranged(theme, way, &signs_by_chance(seed), seed))
        }
    }

    /// Has the look have several in this way, and says so when not all of them have room.
    async fn fills(&self, desk: &Desk, number: usize, way: &Way) -> Done {
        let drawing = desk.board().drawing().clone();
        let make = |theme: &Theme| Ok(self.made(theme, number, way, &drawing));
        desk.dresses(t!("Stickers"), make).await?;
        // It is no error: that would come again with each press, for as long as the tile is ticked.
        let theme = self.studio.work().theme();
        let stickers = style_of(&theme).get("stickers").and_then(Json::as_array);
        if stickers.is_some_and(|stickers| stickers.len() == most_stickers()) {
            self.studio.given().notify(&no_room());
        }
        Ok(())
    }

    async fn takes_away(&self, desk: &Desk, way: &Way) -> Done {
        let make = |theme: &Theme| Ok(swept(&cleared(theme, way)));
        desk.dresses(t!("Stickers"), make).await
    }

    /// What stands on the page of the `desk`.
    #[must_use]
    pub fn blocks(self: &Rc<Self>, desk: &Rc<Desk>) -> Vec<Block> {
        let me = self;
        let (theme, is_dark) = (self.studio.work().theme(), self.studio.work().is_dark());
        let drawing = desk.board().drawing().clone();
        let all = WAYS.iter().enumerate().map(|(number, way)| Put {
            number,
            way,
            look: self.made(&theme, number, way, &drawing),
        });
        let all: Vec<Put> = all.collect();
        let on = all
            .iter()
            .find(|put| is_same(&put.look, &theme))
            .map(|put| (put.number, put.way));
        let labels = [t!("Pictures that go together"), t!("Your drawing")];
        vec![
            ui::text(format!("### {}", t!("Several at once"))),
            ui::tabs(
                usize::from(self.is_own.get()),
                labels.map(|label| (label, None)).to_vec(),
                does!([me] |open: usize| {
                    me.is_own.set(open == 1);
                    Ok(())
                }),
            ),
            ui::tiles(all)
                .id("ways")
                .size("medium")
                .pick(Pick::One)
                .picked(|put| on.is_some_and(|(number, _)| number == put.number))
                .title(|put| say(put.way.label))
                .picture(|put| looks::picture(&small(&put.look), is_dark, Shows::List))
                // A press on the one that is there takes it away. The second of two presses leaves it.
                .on_change(does!([me, desk] |ticked: Vec<Put>| {
                    match (ticked.first(), on) {
                        (Some(put), _) => me.fills(&desk, put.number, put.way).await,
                        (None, Some((_, way))) => me.takes_away(&desk, way).await,
                        (None, None) => Ok(()),
                    }
                }))
                .on_open(does!([me, desk] |put: Put| { me.fills(&desk, put.number, put.way).await }))
                .into(),
            ui::button(
                t!("Others"),
                does!(
                    [me] || {
                        me.seed.set(new_seed());
                        Ok(())
                    }
                ),
            )
            .icon("dices")
            .into(),
        ]
    }
}
