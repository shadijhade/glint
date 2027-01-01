//! The options of a part of the window that the person has pointed at, and over them six ways to have that part.

use super::background::near_title::{address_near, title_corner, title_near};
use super::background::near_window::window_near;
use super::background::small::bare;
use super::background::views::{near, small};
use super::bars::{headers, toolbars};
use super::files::rows;
use super::studio::{Side, Studio};
use super::ways::{Kind, Says, Ways, ways};
use crate::english;
use crate::making::drawn::maker::Use;
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::Block;
use crate::sdk::talk::Going;
use serde_json::{Value as Json, json};
use std::rc::Rc;

/// One of Glint's own scenes, strong enough to be seen behind the files, with what `says` more.
fn in_scene(scene: &str, mut says: Json) -> Json {
    if let Some(says) = says.as_object_mut() {
        says.insert("scene".into(), json!(scene));
        says.insert("sceneStrength".into(), json!(90));
    }
    says
}

/// What is behind everything.
fn behinds() -> Kind {
    let cover = small(Shows::Cover, Says::new());
    Kind {
        id: "behind-ways",
        of: &[
            "scene",
            "sceneStrength",
            "pattern",
            "weather",
            "weatherStrength",
            "glowFrom",
            "glowShape",
            "glowStrength",
            "film",
        ],
        ways: vec![
            (
                english!("Snow in the mountains"),
                in_scene("peaks", json!({ "weather": "snow", "weatherStrength": 75 })),
            ),
            (
                english!("Among the planets"),
                in_scene("planets", json!({ "weather": "stars", "weatherStrength": 70 })),
            ),
            (
                english!("Rain in the city"),
                in_scene("city", json!({ "weather": "rain", "weatherStrength": 80 })),
            ),
            (
                english!("Falling blossom"),
                in_scene("blossom", json!({ "weather": "petals", "weatherStrength": 75 })),
            ),
            (
                english!("Coral reef"),
                in_scene("reef", json!({ "weather": "bubbles", "weatherStrength": 70 })),
            ),
            (
                english!("Meadow at night"),
                in_scene("meadow", json!({ "weather": "fireflies", "weatherStrength": 80 })),
            ),
            (
                english!("Autumn in the forest"),
                in_scene("forest", json!({ "weather": "leaves", "weatherStrength": 75 })),
            ),
            (
                english!("Sunset on a screen"),
                in_scene("sunset", json!({ "film": "scan" })),
            ),
            (
                english!("Stars over the sea"),
                in_scene("sea", json!({ "weather": "stars" })),
            ),
            (english!("Old poster"), in_scene("rays", json!({ "film": "grain" }))),
            (
                english!("Inside a computer"),
                in_scene("circuit", json!({ "weather": "code" })),
            ),
            (
                english!("Sparks over the dunes"),
                in_scene(
                    "dunes",
                    json!({ "glowShape": "horizon", "glowStrength": 80, "weather": "embers" }),
                ),
            ),
        ],
        picture: Rc::new(move |look, is_dark| cover(bare(&look, Use::Scene), is_dark)),
        detail: None,
    }
}

/// The title bar.
fn titles() -> Kind {
    Kind {
        id: "title-ways",
        of: &["address", "buttons"],
        ways: vec![
            (
                english!("Pill and dots"),
                json!({ "address": "pill", "buttons": "dots" }),
            ),
            (english!("Box and icons"), json!({ "address": "box" })),
            (
                english!("Line and dots"),
                json!({ "address": "line", "buttons": "dots" }),
            ),
            (english!("Only words"), json!({ "address": "plain" })),
            (english!("Box and dots"), json!({ "address": "box", "buttons": "dots" })),
            (english!("Pill and icons"), json!({ "address": "pill" })),
        ],
        picture: near(title_near, title_corner),
        detail: None,
    }
}

/// The address.
fn addresses() -> Kind {
    Kind {
        id: "address-ways",
        of: &["address", "cornerControls"],
        ways: vec![
            (english!("Pill"), json!({ "address": "pill" })),
            (
                english!("Sharp box"),
                json!({ "address": "box", "cornerControls": "square" }),
            ),
            (english!("Underlined"), json!({ "address": "line" })),
            (
                english!("Soft box"),
                json!({ "address": "box", "cornerControls": "soft" }),
            ),
            (english!("Only words"), json!({ "address": "plain" })),
            (
                english!("Slightly soft box"),
                json!({ "address": "box", "cornerControls": "slight" }),
            ),
        ],
        picture: near(address_near, title_corner),
        detail: None,
    }
}

/// The sidebar.
fn sidebars() -> Kind {
    Kind {
        id: "sidebar-ways",
        of: &["sidebar", "tabs", "marks", "cornerRows", "density", "strokes"],
        ways: vec![
            (
                english!("Full color"),
                json!({ "marks": "solid", "cornerRows": "round", "strokes": "thick" }),
            ),
            (
                english!("On the other side"),
                json!({ "sidebar": "end", "marks": "line" }),
            ),
            (
                english!("Compact"),
                json!({ "density": "compact", "cornerRows": "square", "strokes": "thin" }),
            ),
            (english!("Places only"), json!({ "tabs": "top", "marks": "fill" })),
            (
                english!("Round outlines"),
                json!({ "marks": "outline", "cornerRows": "full" }),
            ),
            (
                english!("Roomy"),
                json!({ "density": "roomy", "marks": "line", "cornerRows": "square" }),
            ),
        ],
        picture: small(Shows::List, Says::new().with("head", Some(json!("hidden")))),
        detail: None,
    }
}

/// The tabs.
fn tabs() -> Kind {
    Kind {
        id: "tab-ways",
        of: &["tabs", "cornerTabs", "tabMarks", "density"],
        ways: vec![
            (
                english!("Over the files"),
                json!({ "tabs": "top", "cornerTabs": "soft" }),
            ),
            (
                english!("Paper folders"),
                json!({ "tabs": "folder", "cornerTabs": "round" }),
            ),
            (
                english!("Tabs in the title bar"),
                json!({ "tabs": "title", "cornerTabs": "soft" }),
            ),
            (
                english!("Pills in color"),
                json!({ "tabMarks": "solid", "cornerTabs": "full" }),
            ),
            (
                english!("Sharp folders"),
                json!({ "tabs": "folder", "tabMarks": "line", "cornerTabs": "square" }),
            ),
            (
                english!("Outlined in the sidebar"),
                json!({ "tabMarks": "outline", "cornerTabs": "square", "density": "roomy" }),
            ),
        ],
        picture: near(window_near, title_corner),
        detail: None,
    }
}

/// The preview beside the files.
fn previews() -> Kind {
    Kind {
        id: "preview-ways",
        of: &["sheet", "cornerSheet", "lines", "depth"],
        ways: vec![
            (
                english!("Round card"),
                json!({ "sheet": "card", "cornerSheet": "round", "depth": "deep" }),
            ),
            (
                english!("Islands"),
                json!({ "sheet": "islands", "cornerSheet": "round", "lines": "none" }),
            ),
            (
                english!("Bold frame"),
                json!({ "sheet": "card", "cornerSheet": "slight", "lines": "bold", "depth": "hard" }),
            ),
            (
                english!("Borderless"),
                json!({ "sheet": "open", "lines": "none", "depth": "none" }),
            ),
            (
                english!("Fine lines"),
                json!({ "sheet": "joined", "cornerSheet": "square", "lines": "clear", "depth": "none" }),
            ),
            (
                english!("Square islands"),
                json!({ "sheet": "islands", "cornerSheet": "square", "lines": "clear" }),
            ),
        ],
        picture: near(window_near, title_corner),
        detail: None,
    }
}

/// An option, and what makes the ways for the part of the window that has it.
type Part = (&'static str, fn() -> Kind);

/// The ways for each part of the window, by an option that tells it from the parts that come after it here.
const KINDS: [Part; 9] = [
    ("scene-kind", behinds),
    ("window-buttons", titles),
    ("address", addresses),
    ("sidebar-side", sidebars),
    ("corners-tabs", tabs),
    ("head-size", headers),
    ("rows", rows),
    ("bar-shape", toolbars),
    ("depth", previews),
];

/// The page of a part.
struct Pointed {
    six: Option<Rc<Ways>>,
    options: Vec<String>,
}

/// The page of a part with these `options`.
#[must_use]
pub fn pointed(studio: &Studio, options: Vec<String>) -> Rc<dyn Side> {
    let kind = KINDS.iter().find(|(option, _)| options.iter().any(|one| one == option));
    Rc::new(Pointed {
        six: kind.map(|(_, kind)| ways(studio, kind())),
        options,
    })
}

impl Side for Pointed {
    fn opens(self: Rc<Self>) -> Going<Done> {
        match &self.six {
            Some(six) => Rc::clone(six).opens(),
            None => Box::pin(async { Ok(()) }),
        }
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let six = self.six.as_ref().map(|six| Rc::clone(six).blocks());
        vec![six.into(), looks::rows(&self.options)]
    }
}
