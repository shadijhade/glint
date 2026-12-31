//! The pad with what belongs to it: the color that the person has mixed, the look that changes along, and where all of
//! it is kept until the next time.

use super::board::Board;
use super::inks::{ink_colors, inks_by_chance};
use super::uses::{Drawing, new_drawing, pad_in, with_drawing};
use crate::making::chance::new_seed;
use crate::making::pixels::drawing::svg_of;
use crate::making::pixels::pad::Ink;
use crate::making::pixels::{read, sign::chance_sign};
use crate::making::theme::Theme;
use crate::pages::work::{How, Work};
use crate::sdk::fault::Done;
use crate::sdk::run::{self, Later};
use crate::sdk::{now, store};
use crate::t;
use serde_json::{Value as Json, json};
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::Rc;

/// The key under which it is kept.
const KEPT: &str = "pad";

/// While a line goes on, the look rests for so many times as long as it took to change, before it has what is new of
/// the line: a look with much in it takes long, and the hand would feel each time.
const RESTS: f64 = 3.0;

/// A creature by chance, in colors of the look that can be told apart.
#[must_use]
pub fn creature(work: &Work) -> Drawing {
    let inks = inks_by_chance(ink_colors(work));
    new_drawing("creature", chance_sign(new_seed(), &inks))
}

/// The pad with what belongs to it.
pub struct Desk {
    work: Work,
    board: RefCell<Board>,
    /// The color that the person has mixed, and whether they draw in it.
    own: RefCell<Ink>,
    has_own: Cell<bool>,
    /// Whether the last thing that the person did was something on the pad: only then the keys for "Undo" are for it.
    is_last: Cell<bool>,
    /// Whether a line goes on now.
    is_drawing: Cell<bool>,
    wearing: RefCell<Option<Later<()>>>,
    rests_until: Cell<f64>,
}

impl Desk {
    /// The pad as the person left it, or with a creature the first time.
    pub async fn begin(work: &Work) -> Done<Rc<Self>> {
        let kept = store::get(KEPT).await?;
        let text = |key: &str| kept.get(key).and_then(Json::as_str);
        let pad = text("svg").and_then(read::pad_in);
        let name = text("name").filter(|name| !name.is_empty());
        let drawing = match (name, pad) {
            (Some(name), Some(pad)) => Drawing {
                name: name.to_owned(),
                pad,
            },
            _ => creature(work),
        };
        Ok(Rc::new(Self {
            work: work.clone(),
            board: RefCell::new(Board::new(drawing)),
            own: RefCell::new(text("own").unwrap_or("#ff8fb1").to_owned()),
            has_own: Cell::new(false),
            is_last: Cell::new(false),
            is_drawing: Cell::new(false),
            wearing: RefCell::default(),
            rests_until: Cell::new(0.0),
        }))
    }

    /// What is on the pad, and the hand that draws on it.
    pub fn board(&self) -> Ref<'_, Board> {
        self.board.borrow()
    }

    /// The same, to do something with it.
    pub fn board_mut(&self) -> RefMut<'_, Board> {
        self.board.borrow_mut()
    }

    /// The color that the person has mixed.
    #[must_use]
    pub fn own(&self) -> Ink {
        self.own.borrow().clone()
    }

    /// Whether they draw in it.
    #[must_use]
    pub const fn has_own(&self) -> bool {
        self.has_own.get()
    }

    /// Whether the last thing that the person did was something on the pad.
    #[must_use]
    pub const fn is_last(&self) -> bool {
        self.is_last.get()
    }

    /// Whether a line goes on now.
    #[must_use]
    pub const fn is_drawing(&self) -> bool {
        self.is_drawing.get()
    }

    /// The person draws in this `ink` from now on, which is their own or not.
    pub fn takes(&self, ink: Ink, is_own: bool) {
        self.board_mut().ink = ink;
        self.has_own.set(is_own);
    }

    /// The person mixes another color.
    pub async fn mixes(&self, color: String) -> Done {
        self.board_mut().ink.clone_from(&color);
        *self.own.borrow_mut() = color;
        self.keep().await
    }

    /// Takes in what the look has of the drawing: it is another one after "Undo", or when a saved look was put on.
    pub fn catch_up(&self) {
        let pad = pad_in(&self.work.theme(), &self.board().drawing().name);
        if let Some(pad) = pad {
            self.board_mut().puts(pad);
        }
        self.is_last.set(false);
    }

    /// A line goes on. The look follows as fast as it can, and nobody waits for it.
    pub fn goes_on(self: &Rc<Self>) {
        self.is_drawing.set(true);
        if self.wearing.borrow().is_some() || run::date() < self.rests_until.get() {
            return;
        }
        let (me, rests) = (Rc::clone(self), Later::new());
        *self.wearing.borrow_mut() = Some(rests.clone());
        now::goes_on(async move {
            // If the look can't have the drawing, the end of the line says so.
            let _ = me.wears().await;
            *me.wearing.borrow_mut() = None;
            rests.give(());
            Ok(())
        });
    }

    /// Something has been done on the pad.
    pub async fn changed(&self) -> Done {
        self.is_last.set(true);
        self.is_drawing.set(false);
        let wearing = self.wearing.borrow().clone();
        if let Some(wearing) = wearing {
            wearing.seen().await;
        }
        self.wears().await?;
        self.keep().await
    }

    /// Something else is done with the look, as `label` says.
    pub async fn dresses(&self, label: String, make: impl FnOnce(&Theme) -> Done<Theme>) -> Done {
        self.is_last.set(false);
        self.work.tries(label, make, How::default()).await
    }

    /// Keeps it for the next time.
    pub async fn keep(&self) -> Done {
        let kept = {
            let board = self.board();
            json!({ "name": board.drawing().name, "svg": svg_of(board.pad()), "own": self.own() })
        };
        store::set(KEPT, &kept).await
    }

    /// Begins another drawing. That in the look stays as it is.
    pub async fn begins(&self, drawing: Drawing) -> Done {
        self.board_mut().begins(drawing);
        self.changed().await
    }

    /// Has the look show what is on the pad, wherever it has the drawing.
    async fn wears(&self) -> Done {
        let drawing = self.board().drawing().clone();
        if with_drawing(&self.work.theme(), &drawing).is_none() {
            return Ok(());
        }
        let began = run::date();
        let how = How::joins(drawing.name.clone());
        let make = |theme: &Theme| with_drawing(theme, &drawing).unwrap_or_else(|| theme.clone());
        self.work.change(t!("Drawing"), make, how).await?;
        let ended = run::date();
        self.rests_until.set(ended + (ended - began) * RESTS);
        Ok(())
    }
}
