//! The tab "Header and bars": the head over the files, the toolbar, and where the parts of the window are.

use super::added::with_added;
use super::background::near_title::title_corner;
use super::background::near_toolbar::{toolbar_corner, toolbar_near};
use super::background::near_window::window_near;
use super::background::views::{near, small};
use super::own_buttons::{OWN_BUTTONS, own_buttons};
use super::studio::{Side, Studio};
use super::ways::{Kind, Says, Shelf, Within, shelved};
use crate::english;
use crate::sdk::looks::Shows;
use serde_json::json;
use std::rc::Rc;

/// The ways to have the head over the files.
#[must_use]
pub fn headers() -> Kind {
    Kind {
        id: "header-ways",
        of: &[
            "head",
            "headAlign",
            "headCase",
            "headWeight",
            "headCover",
            "headPicture",
            "headChips",
            "headBand",
        ],
        ways: vec![
            (
                english!("Poster"),
                json!({
                    "head": "poster", "headWeight": "heavy", "headCase": "upper", "headChips": false,
                    "headBand": false,
                }),
            ),
            (
                english!("Color block"),
                json!({ "head": "large", "headCover": "block", "headWeight": "heavy" }),
            ),
            (
                english!("One line"),
                json!({ "head": "small", "headChips": false, "headBand": false }),
            ),
            (
                english!("Thin capitals"),
                json!({
                    "head": "huge", "headAlign": "center", "headWeight": "thin", "headCase": "upper",
                    "headChips": false, "headBand": false, "headPicture": false,
                }),
            ),
            (
                english!("Card"),
                json!({ "head": "large", "headCover": "card", "headAlign": ["start", "center"] }),
            ),
            (
                english!("Fading color"),
                json!({ "head": "large", "headCover": "wash" }),
            ),
            (
                english!("Title page"),
                json!({
                    "head": "huge", "headAlign": "center", "headWeight": "regular", "headChips": false,
                    "headBand": false,
                }),
            ),
            (
                english!("Name on a block"),
                json!({
                    "head": "huge", "headCover": "block", "headCase": "upper", "headPicture": false,
                    "headChips": false, "headBand": false,
                }),
            ),
            (english!("No header"), json!({ "head": "hidden" })),
            (
                english!("Small letters"),
                json!({ "head": "huge", "headWeight": "heavy", "headCase": "lower", "headPicture": false }),
            ),
            (
                english!("In the middle"),
                json!({ "headAlign": "center", "headCover": "wash", "headChips": false }),
            ),
            (
                english!("Quiet poster"),
                json!({
                    "head": "poster", "headWeight": "thin", "headCase": "lower", "headChips": false,
                    "headBand": false,
                }),
            ),
        ],
        // With the toolbar over it there is little room for what it is about.
        picture: small(Shows::List, Says::new().with("bar", Some(json!("bottom")))),
        detail: None,
    }
}

/// The ways to have the toolbar.
#[must_use]
pub fn toolbars() -> Kind {
    Kind {
        id: "toolbar-ways",
        of: &["bar", "barAlign", "barShape", "barFill", "barWords"],
        ways: vec![
            (
                english!("Strip at the top"),
                json!({ "bar": "top", "barShape": "strip", "barAlign": "start" }),
            ),
            (
                english!("Reversed island"),
                json!({ "barFill": "ink", "barWords": "icons" }),
            ),
            (
                english!("Colored strip"),
                json!({ "barShape": "strip", "barFill": "accent" }),
            ),
            (
                english!("Part of the window"),
                json!({ "bar": "top", "barShape": "flat", "barAlign": "start" }),
            ),
            (
                english!("Colored island"),
                json!({ "barFill": "accent", "barWords": "icons", "barAlign": ["start", "end"] }),
            ),
            (
                english!("Island at the top"),
                json!({ "bar": "top", "barWords": ["auto", "icons"] }),
            ),
            (
                english!("Reversed strip"),
                json!({ "barShape": "strip", "barFill": "ink", "barAlign": "start" }),
            ),
            (
                english!("Icons at the end"),
                json!({ "bar": "top", "barShape": "flat", "barAlign": "end", "barWords": "icons" }),
            ),
            (
                english!("Island in the corner"),
                json!({ "barAlign": "end", "barWords": "icons" }),
            ),
            (
                english!("Colored strip at the top"),
                json!({ "bar": "top", "barShape": "strip", "barFill": "accent", "barWords": "icons" }),
            ),
            (
                english!("Strip at the bottom"),
                json!({ "barShape": "strip", "barWords": "icons" }),
            ),
            (
                english!("Reversed at the top"),
                json!({ "bar": "top", "barFill": "ink", "barWords": "icons", "barAlign": ["center", "end"] }),
            ),
        ],
        picture: near(toolbar_near, toolbar_corner),
        detail: None,
    }
}

/// The ways to have the parts of the window.
#[must_use]
pub fn layouts() -> Kind {
    Kind {
        id: "layout-ways",
        of: &["tabs", "sidebar", "address", "density"],
        ways: vec![
            (english!("Tabs over the files"), json!({ "tabs": "top" })),
            (english!("Paper folders"), json!({ "tabs": "folder" })),
            (
                english!("Tabs in the title bar"),
                json!({ "tabs": "title", "address": "box" }),
            ),
            (english!("Sidebar on the other side"), json!({ "sidebar": "end" })),
            (english!("Compact"), json!({ "density": "compact", "address": "line" })),
            (english!("Roomy"), json!({ "density": "roomy", "address": "pill" })),
            (
                english!("Bare"),
                json!({ "tabs": "top", "address": "plain", "density": "roomy" }),
            ),
            (
                english!("Folders and the other side"),
                json!({ "tabs": "folder", "sidebar": "end", "address": "pill" }),
            ),
            (
                english!("Compact and mirrored"),
                json!({ "sidebar": "end", "density": "compact", "address": "plain" }),
            ),
            (
                english!("Many files"),
                json!({ "tabs": "top", "density": "compact", "address": "box" }),
            ),
            (
                english!("Desk"),
                json!({ "tabs": "folder", "density": "roomy", "address": "line" }),
            ),
            (
                english!("Compact folders"),
                json!({ "tabs": "folder", "density": "compact", "address": "plain" }),
            ),
        ],
        picture: near(window_near, title_corner),
        detail: None,
    }
}

/// The tab "Header and bars".
#[must_use]
pub fn bars(studio: &Studio) -> Rc<dyn Side> {
    let shelves = vec![
        Shelf {
            kind: headers(),
            label: english!("Header"),
            below: None,
            sections: &["folder-header"],
        },
        Shelf {
            kind: toolbars(),
            label: english!("Toolbar"),
            below: None,
            sections: &["toolbar"],
        },
        Shelf {
            kind: layouts(),
            label: english!("Layout"),
            below: None,
            sections: &["layout"],
        },
    ];
    let buttons = || Within {
        id: OWN_BUTTONS,
        // For translators: a tab: the three buttons that make the window small or large and close it.
        label: english!("Window buttons"),
        side: own_buttons(studio),
    };
    shelved(studio, shelves, with_added(Vec::new(), || vec![buttons()]))
}
