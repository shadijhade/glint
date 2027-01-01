//! The tab "Files": the rows and the tiles that they are in, their icons, and the person's own drawings for those.

use super::added::with_added;
use super::background::near_files::{files_corner, files_near, icons_near};
use super::background::views::near;
use super::own_icons::{OWN_ICONS, own_icons};
use super::studio::{Side, Studio};
use super::ways::{Kind, Shelf, Within, shelved};
use crate::english;
use serde_json::{Value as Json, json};
use std::rc::Rc;

/// The ways to have the rows and the tiles.
#[must_use]
pub fn rows() -> Kind {
    Kind {
        id: "file-ways",
        of: &["marks", "rows", "stripes", "tiles", "names"],
        ways: with_added(
            vec![
                (english!("Lined paper"), json!({ "rows": "ruled", "marks": "line" })),
                (
                    english!("Photo album"),
                    json!({ "tiles": "polaroid", "marks": "outline" }),
                ),
                (
                    english!("Every file a card"),
                    json!({ "rows": "cards", "tiles": "card" }),
                ),
                (english!("Shelves"), json!({ "stripes": true, "tiles": "shelf" })),
                (
                    english!("Colorful names"),
                    json!({ "names": "kinds", "marks": ["fill", "outline"] }),
                ),
                (
                    english!("Strong marks"),
                    json!({ "marks": "solid", "names": ["plain", "folders"] }),
                ),
                (
                    english!("Index cards"),
                    json!({ "rows": "cards", "tiles": "card", "names": "kinds", "marks": "solid" }),
                ),
                (
                    english!("Ledger"),
                    json!({ "rows": "ruled", "stripes": true, "marks": "outline", "names": "folders" }),
                ),
                (
                    english!("Prints on cards"),
                    json!({ "rows": "cards", "tiles": "polaroid", "marks": "line" }),
                ),
                (
                    english!("Bookcase"),
                    json!({ "rows": "ruled", "tiles": "shelf", "names": "kinds", "marks": "outline" }),
                ),
                (
                    english!("Striped"),
                    json!({ "stripes": true, "tiles": "card", "marks": "solid" }),
                ),
                (english!("A thin line"), json!({ "marks": "line" })),
            ],
            marked_rows,
        ),
        picture: near(files_near, files_corner),
        detail: None,
    }
}

/// Those whose marks are ticks or a light.
fn marked_rows() -> Vec<(&'static str, Json)> {
    vec![
        // For translators: how files are marked that are selected: with ticks at the corners, as a camera shows them.
        (english!("In the viewfinder"), json!({ "marks": "brackets" })),
        // For translators: how files are marked that are selected: with a light behind them.
        (english!("Lit from behind"), json!({ "marks": "glow" })),
        // For translators: how files look: each on a card, with ticks at the corners of the one that is selected.
        (
            english!("Museum cards"),
            json!({ "rows": "cards", "tiles": "card", "marks": "brackets" }),
        ),
        // For translators: how files look: on shelves, with a light behind the one that is selected.
        (
            english!("Shop window"),
            json!({ "tiles": "shelf", "marks": "glow", "names": "folders" }),
        ),
        // For translators: how files look: with fine lines, colored names and ticks at what is selected.
        (
            english!("Lab notes"),
            json!({ "rows": "ruled", "marks": "brackets", "names": "kinds" }),
        ),
        // For translators: how files look: photos as prints, with a light behind the one that is selected.
        (
            english!("Prints on a light box"),
            json!({ "tiles": "polaroid", "marks": "glow", "stripes": true }),
        ),
    ]
}

/// The ways to have their icons.
#[must_use]
pub fn icons() -> Kind {
    Kind {
        id: "icon-ways",
        of: &["icons", "tones", "strokes"],
        ways: vec![
            (english!("Glass"), json!({ "icons": "glass", "strokes": "thin" })),
            (english!("Pastel shapes"), json!({ "icons": "flat", "tones": "pastel" })),
            (english!("Neon tubes"), json!({ "icons": "neon", "strokes": "thin" })),
            (english!("Pencil"), json!({ "icons": "sketch", "tones": "muted" })),
            (
                english!("Large pixels"),
                json!({ "icons": "pixel", "strokes": "sharp" }),
            ),
            (
                english!("Ink outlines"),
                json!({ "icons": "line", "tones": "ink", "strokes": ["thin", "regular"] }),
            ),
            (english!("Stamped"), json!({ "icons": "block", "strokes": "thick" })),
            (english!("Two colors"), json!({ "icons": "flat", "tones": "two" })),
            (
                english!("Colored outlines"),
                json!({ "icons": "line", "tones": "kinds" }),
            ),
            (
                english!("Old game"),
                json!({ "icons": "pixel", "tones": "two", "strokes": "sharp" }),
            ),
            (
                english!("Sugared"),
                json!({ "icons": "glint", "tones": "pastel", "strokes": "thick" }),
            ),
            (
                english!("Silhouettes"),
                json!({ "icons": "flat", "tones": "ink", "strokes": "sharp" }),
            ),
            (
                english!("Colored pencils"),
                json!({ "icons": "sketch", "tones": "kinds", "strokes": "thick" }),
            ),
            (english!("One color"), json!({ "icons": "glint", "tones": "one" })),
            (
                english!("One tube of light"),
                json!({ "icons": "neon", "tones": "one", "strokes": "thin" }),
            ),
            (
                english!("Faded prints"),
                json!({ "icons": "block", "tones": "muted", "strokes": "sharp" }),
            ),
            (
                english!("Tinted glass"),
                json!({ "icons": "glass", "tones": "one", "strokes": "thin" }),
            ),
            (
                english!("Quiet"),
                json!({ "icons": "glint", "tones": "muted", "strokes": "thin" }),
            ),
        ],
        picture: near(icons_near, files_corner),
        detail: None,
    }
}

/// The tab "Files".
#[must_use]
pub fn files(studio: &Studio) -> Rc<dyn Side> {
    let shelves = vec![
        Shelf {
            kind: rows(),
            label: english!("Rows and tiles"),
            below: None,
            sections: &["file-look"],
        },
        Shelf {
            kind: icons(),
            label: english!("Icons"),
            below: None,
            sections: &["icons"],
        },
    ];
    let own = Within {
        id: OWN_ICONS,
        label: english!("Your icons"),
        side: own_icons(studio),
    };
    shelved(studio, shelves, vec![own])
}
