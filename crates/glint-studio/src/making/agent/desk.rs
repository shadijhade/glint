//! What an agent's tools have before them: the look that is being made, and what of Glint they need for it. The page
//! gives it to them, and a test can do so too.

use crate::making::history::History;
use crate::making::photo::Main;
use crate::making::theme::{Sides, Theme};
use crate::sdk::fault::Done;
use crate::sdk::picture::Pixels;
use crate::sdk::talk::Going;
use serde_json::Value as Json;
use std::rc::Rc;

/// What makes a look of the one that there is.
pub type Make = Box<dyn FnOnce(&Theme) -> Theme>;

/// The look that is being made: that much of the studio's own `Work` as the tools need.
pub trait Hands {
    /// The look that the window has.
    fn theme(&self) -> Rc<Theme>;
    /// Whether its dark side is seen.
    fn is_dark(&self) -> bool;
    /// All colors of it.
    fn sides(&self) -> Rc<Sides>;
    /// All looks that there were.
    fn history(&self) -> Rc<History>;
    /// Takes in what the person has changed with Glint's own options.
    fn catch_up(&self) -> Going<Done>;
    /// Has the window look as `make` makes it of the look that there is, and on its dark side or its light one if
    /// `is_dark` says which. `label` says in the history what was done.
    fn change(&self, label: &str, make: Make, is_dark: Option<bool>) -> Going<Done>;
    /// Has the theme say these `words` from now on: its "name", its "author", what it is "about", its "tags". One that
    /// is `None` it says no longer.
    fn call(&self, words: Vec<(&'static str, Option<Json>)>);
    /// Brings back the look of the moment with this `id`.
    fn go_to(&self, id: u64) -> Going<Done>;
}

/// A look that the person can have, and what it is called.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// What it is called.
    pub name: String,
    /// The look.
    pub theme: Theme,
    /// The side that it is meant for, if it is for one of them more than for the other.
    pub is_dark: Option<bool>,
}

/// What the person says to a few looks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reply {
    /// Which of them they took.
    pub look: Option<String>,
    /// What they wrote.
    pub words: Option<String>,
}

/// What Glint is asked for when it is to think up looks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wanted {
    /// How many.
    pub count: usize,
    /// What their chance begins with.
    pub seed: f64,
    /// Whether they are for the dark.
    pub is_dark: bool,
    /// What they are to be like.
    pub words: Option<String>,
    /// The colors that they are to have.
    pub colors: Option<Vec<String>>,
}

/// A picture that the person shows the agent.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    /// What it is called.
    pub name: String,
    /// The picture, as a JPEG.
    pub data: Vec<u8>,
    /// The colors that most of it has.
    pub colors: Vec<Main>,
}

/// All that the tools work with.
pub trait Desk {
    /// The look that is being made.
    fn work(&self) -> Rc<dyn Hands>;
    /// What the person shows the agent, from the first to the last.
    fn pictures(&self) -> Vec<Shown>;
    /// All colors of a theme, also those that Glint works out.
    fn sides_of(&self, theme: &Theme) -> Going<Done<Sides>>;
    /// What Glint reads in a theme's file. What it can't take isn't in it.
    fn read(&self, text: &str) -> Going<Done<Theme>>;
    /// Themes that Glint thinks up.
    fn ideas(&self, wanted: Wanted) -> Going<Done<Vec<Theme>>>;
    /// A drawing as a PNG.
    fn png(&self, svg: &str) -> Going<Done<Vec<u8>>>;
    /// A drawing as pixels.
    fn pixels(&self, svg: &str) -> Going<Done<Pixels>>;
    /// Shows the person a few looks. The one that they take is put on, as a step of theirs. This says what they did as
    /// soon as they did something, whenever that is.
    fn asks(&self, question: &str, looks: Vec<Look>) -> Going<Done<Reply>>;
    /// Hears that the look is as the agent wants to have it, and has its name.
    fn done(&self);
    /// What the person reads, in their language.
    fn say(&self, text: &str) -> String;
}
