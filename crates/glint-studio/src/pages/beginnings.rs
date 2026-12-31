//! The ways to begin with something of one's own, each on a page that takes the place of the tab.

use super::agent::agent;
use super::arms::arms;
use super::famous::of_famous;
use super::hour::hour;
use super::of_paste::of_paste;
use super::of_picture::{PICTURES, of_color, of_wallpaper, open_picture};
use super::of_theme::of_theme;
use super::studio::{Side, Studio};
use super::taste::taste;
use crate::making::famous::FAMOUS;
use crate::sdk::fault::Done;
use crate::sdk::files;
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::{english, t};
use std::rc::Rc;

/// What makes a page for a studio.
type Makes = fn(Studio) -> Going<Done<Rc<dyn Side>>>;

/// One of them.
pub struct Beginning {
    /// The sign on its button.
    pub icon: &'static str,
    label: &'static str,
    /// Its page, which is called as it is. The one for a picture asks for that first.
    side: Option<Makes>,
}

const fn page(icon: &'static str, label: &'static str, side: Makes) -> Beginning {
    Beginning {
        icon,
        label,
        side: Some(side),
    }
}

/// The page that shows known palettes, which is also found by the name of each.
const KNOWN: &str = english!("Known colors");

/// All of them.
pub static BEGINNINGS: [Beginning; 10] = [
    page("bot", english!("Your agent"), |studio| {
        Box::pin(async move { Ok(agent(&studio)) })
    }),
    Beginning {
        icon: "image",
        label: english!("A picture…"),
        side: None,
    },
    page("wallpaper", english!("The wallpaper"), |studio| {
        Box::pin(async move { of_wallpaper(&studio).await })
    }),
    page("pipette", english!("One color"), |studio| {
        Box::pin(async move { Ok(of_color(&studio)) })
    }),
    page("swatch-book", KNOWN, |studio| {
        Box::pin(async move { Ok(of_famous(&studio)) })
    }),
    page("sunset", english!("An hour of the day"), |studio| {
        Box::pin(async move { Ok(hour(&studio)) })
    }),
    page("scale", english!("This or that?"), |studio| {
        Box::pin(async move { taste(&studio).await })
    }),
    page("shield", english!("A coat of arms"), |studio| {
        Box::pin(async move { Ok(arms(&studio)) })
    }),
    page("library", english!("A theme"), |studio| {
        Box::pin(async move { Ok(of_theme(&studio)) })
    }),
    page("clipboard-paste", english!("Something copied"), |studio| {
        Box::pin(async move { Ok(of_paste(&studio, None)) })
    }),
];

impl Beginning {
    /// What it is called.
    #[must_use]
    pub fn label(&self) -> String {
        say(self.label)
    }

    /// What else it is found by.
    #[must_use]
    pub fn more(&self) -> String {
        if self.label != KNOWN {
            return String::new();
        }
        let names: Vec<&str> = FAMOUS.iter().map(|famous| famous.name).collect();
        names.join(" ")
    }

    /// Shows its page in the place of what is there.
    pub async fn opens(&self, studio: &Studio) -> Done {
        if let Some(side) = self.side {
            return studio.over(self.label(), side(studio.clone()).await?).await;
        }
        match files::pick(&t!("A picture"), &PICTURES).await? {
            Some(item) => open_picture(studio, item).await,
            None => Ok(()),
        }
    }
}
