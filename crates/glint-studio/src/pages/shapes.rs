//! The tab "Shapes and text": corners, lines and shadows, the fonts, and the glass.

use super::added::with_added;
use super::background::near_title::title_corner;
use super::background::near_window::window_near;
use super::background::views::near;
use super::background::words::in_words;
use super::frames::{FRAMES, frames};
use super::glass::{behind_glass, glass};
use super::studio::{Side, Studio};
use super::ways::{Kind, Shelf, Within, shelved};
use crate::english;
use crate::making::theme::Theme;
use glint_model::i18n;
use serde_json::{Value as Json, json};
use std::rc::Rc;

/// The ways to have corners, lines and shadows.
#[must_use]
pub fn outlines() -> Kind {
    Kind {
        id: "shape-ways",
        of: &[
            "corners",
            "cornerRows",
            "cornerTabs",
            "cornerControls",
            "cornerPanels",
            "cornerSheet",
            "cornerBar",
            "lines",
            "depth",
            "sheet",
            "buttons",
            "cornerShape",
            "cornerShapeRows",
            "cornerShapeTabs",
            "cornerShapeControls",
            "cornerShapePanels",
            "cornerShapeSheet",
            "cornerShapeBar",
            "lineStyle",
            "lineWidth",
            "cardGap",
            "meterStyle",
        ],
        ways: with_added([first_outlines(), more_outlines()].concat(), carved_outlines),
        picture: near(window_near, title_corner),
        detail: None,
    }
}

fn first_outlines() -> Vec<(&'static str, Json)> {
    vec![
        (
            english!("Soft card"),
            json!({ "corners": "round", "sheet": "card", "depth": ["soft", "deep"] }),
        ),
        (
            english!("Islands"),
            json!({ "corners": ["soft", "round"], "lines": ["soft", "clear"], "sheet": "islands" }),
        ),
        (
            english!("Comic"),
            json!({ "corners": ["slight", "soft"], "lines": "bold", "depth": "hard", "sheet": "card" }),
        ),
        (
            english!("Technical drawing"),
            json!({ "corners": "square", "lines": "clear", "depth": "none" }),
        ),
        (
            english!("Pebbles"),
            json!({
                "corners": "full", "lines": "none", "sheet": "islands", "depth": ["none", "deep"], "buttons": "dots",
            }),
        ),
        (
            english!("Newspaper"),
            json!({ "corners": "square", "lines": "bold", "depth": "none", "sheet": "open" }),
        ),
        (
            english!("Paper on a desk"),
            json!({ "corners": ["square", "slight"], "lines": "none", "depth": "deep", "sheet": "card" }),
        ),
        (
            english!("Balloons"),
            json!({ "corners": "full", "lines": "bold", "depth": "none", "sheet": "islands", "buttons": "dots" }),
        ),
        (
            // For translators: a look whose files lie on the window itself, without a sheet or lines round them.
            english!("Borderless"),
            json!({ "corners": ["soft", "full"], "lines": "none", "depth": "none", "sheet": "open" }),
        ),
    ]
}

fn more_outlines() -> Vec<(&'static str, Json)> {
    vec![
        (
            english!("Glass plates"),
            json!({ "corners": "round", "lines": "clear", "depth": "deep", "sheet": "islands", "buttons": "dots" }),
        ),
        (
            english!("Tickets"),
            json!({
                "corners": "square", "cornerBar": "full", "cornerControls": "full", "lines": "clear", "sheet": "card",
            }),
        ),
        (
            english!("Old computer"),
            json!({ "corners": "square", "lines": "bold", "depth": "hard", "sheet": "islands" }),
        ),
        (
            english!("Toy blocks"),
            json!({ "corners": "round", "lines": "bold", "depth": "hard", "sheet": "islands", "buttons": "dots" }),
        ),
        (
            english!("Fine frame"),
            json!({ "corners": "slight", "lines": "clear", "depth": "none", "sheet": "card" }),
        ),
        (
            english!("Round buttons"),
            json!({
                "corners": "slight", "cornerBar": "full", "cornerControls": "full", "cornerRows": "full",
                "lines": "clear",
            }),
        ),
        (
            english!("All flat"),
            json!({ "corners": ["square", "slight"], "lines": "none", "depth": "none" }),
        ),
        (
            english!("Floating"),
            json!({ "corners": "full", "lines": "soft", "depth": "deep", "sheet": "islands" }),
        ),
        (
            english!("Cut stone"),
            json!({ "corners": "square", "lines": "clear", "depth": "deep", "sheet": "islands" }),
        ),
    ]
}

/// Those with corners that are cut and with lines that are more than a line.
fn carved_outlines() -> Vec<(&'static str, Json)> {
    vec![
        (
            // For translators: corners and lines of the window: corners cut off as those of a gem.
            english!("Cut gems"),
            json!({
                "corners": "round", "cornerShape": "chamfer", "lines": "clear", "depth": "none", "sheet": "islands",
            }),
        ),
        (
            // For translators: corners and lines of the window: all is as soft and full as a pillow.
            english!("Soft pillows"),
            json!({ "corners": "full", "cornerShape": "squircle", "lines": "none", "sheet": "islands" }),
        ),
        (
            // For translators: corners and lines of the window: as a brass sign with scooped corners at a door.
            english!("Brass plate"),
            json!({
                "corners": "round", "cornerShape": "notch", "lines": "clear", "lineStyle": "double",
                "lineWidth": "bold", "sheet": "card",
            }),
        ),
        (
            // For translators: corners and lines of the window: corners with steps, as in old computer games.
            english!("Pixel corners"),
            json!({
                "corners": "round", "cornerShape": "step", "lines": "bold", "depth": "hard", "sheet": "islands",
                "meterStyle": "segmented",
            }),
        ),
        (
            // For translators: corners and lines of the window: with a seam round each part, as a patch on a jacket.
            english!("Sewn on"),
            json!({
                "corners": "round", "lines": "clear", "lineStyle": "dashed", "lineWidth": "thick", "depth": "none",
                "sheet": "islands",
            }),
        ),
        (
            // For translators: corners and lines of the window: the lines round its parts glow.
            english!("Glowing edges"),
            json!({
                "corners": ["soft", "round"], "lines": "bold", "lineStyle": "glow", "lineWidth": "medium",
                "depth": "none", "sheet": "islands",
            }),
        ),
        (
            // For translators: corners and lines of the window: raised edges, as programs had them in 1995.
            english!("Old desktop"),
            json!({
                "corners": "square", "lineStyle": "bevelRaised", "lineWidth": "bold", "depth": "none", "sheet": "card",
                "meterStyle": "segmented",
            }),
        ),
        (
            // For translators: corners and lines of the window: its parts lie deeper than what is round them.
            english!("Pressed in"),
            json!({
                "corners": "slight", "lineStyle": "bevelSunken", "lineWidth": "thick", "depth": "none",
                "sheet": "islands",
            }),
        ),
        (
            english!("Picture frame"),
            json!({
                "corners": "square", "lines": "clear", "lineStyle": "ridge", "lineWidth": "bold", "depth": "deep",
                "sheet": "card",
            }),
        ),
        (
            // For translators: corners and lines of the window: lines of round dots.
            english!("String of pearls"),
            json!({
                "corners": "full", "lines": "clear", "lineStyle": "dotted", "lineWidth": "bold", "depth": "none",
                "sheet": "islands",
            }),
        ),
        (
            // For translators: corners and lines of the window: as the screens in a spaceship.
            english!("Spaceship"),
            json!({
                "corners": "round", "cornerShape": "chamfer", "lines": "clear", "lineStyle": "glow",
                "lineWidth": "medium", "depth": "none", "sheet": "islands", "cardGap": "wide", "buttons": "geometric",
                "meterStyle": "striped",
            }),
        ),
        (
            // For translators: corners and lines of the window: round parts that lie far apart, as stones in a pond.
            english!("Stepping stones"),
            json!({ "corners": "full", "lines": "none", "depth": "deep", "sheet": "islands", "cardGap": "airy" }),
        ),
    ]
}

/// Fonts that go together: for headings, for all else and for code. All of them have come with Windows since version
/// 1809 of Windows 10.
fn fonts(head: &str, text: &str, code: &str) -> Json {
    json!({ "headFont": head, "font": text, "codeFont": code })
}

/// The same with a weight that all text has.
fn weighty(head: &str, text: &str, code: &str, weight: &str) -> Json {
    json!({ "headFont": head, "font": text, "codeFont": code, "textWeight": weight })
}

/// The ways to have the text.
#[must_use]
pub fn texts() -> Kind {
    Kind {
        id: "text-ways",
        of: &["font", "headFont", "codeFont", "textWeight", "numberFont"],
        ways: with_added(first_texts(), counted_texts),
        picture: Rc::new(|look, is_dark| Box::pin(in_words(look, is_dark))),
        detail: Some(fonts_of),
    }
}

fn first_texts() -> Vec<(&'static str, Json)> {
    vec![
        (
            english!("Newspaper"),
            fonts("Times New Roman", "Georgia", "Courier New"),
        ),
        (english!("Road signs"), fonts("Bahnschrift", "Bahnschrift", "Consolas")),
        (
            english!("Typewriter"),
            weighty("Courier New", "Courier New", "Courier New", "bold"),
        ),
        (english!("Headlines"), weighty("Impact", "Calibri", "Consolas", "bold")),
        (english!("By hand"), fonts("Segoe Script", "Segoe Print", "Consolas")),
        (
            english!("Comic"),
            fonts("Comic Sans MS", "Comic Sans MS", "Lucida Console"),
        ),
        (english!("Invitation"), fonts("Gabriola", "Constantia", "Consolas")),
        (
            english!("Terminal"),
            fonts("Lucida Console", "Consolas", "Lucida Console"),
        ),
        (
            english!("Old book"),
            fonts("Palatino Linotype", "Palatino Linotype", "Courier New"),
        ),
        (
            english!("Felt pen"),
            weighty("Ink Free", "Segoe UI", "Consolas", "semibold"),
        ),
        (
            english!("Bold and plain"),
            weighty("Arial", "Arial", "Consolas", "bold"),
        ),
        (english!("Soft letters"), fonts("Candara", "Candara", "Consolas")),
        (english!("Letterhead"), fonts("Cambria", "Calibri", "Consolas")),
        (
            english!("Old web page"),
            fonts("Trebuchet MS", "Verdana", "Courier New"),
        ),
        (
            english!("Blackboard"),
            fonts("MV Boli", "Segoe Print", "Lucida Console"),
        ),
        (english!("Old windows"), fonts("Tahoma", "Tahoma", "Lucida Console")),
        (english!("Magazine"), fonts("Georgia", "Corbel", "Consolas")),
        (
            english!("Art gallery"),
            fonts("Franklin Gothic Medium", "Sylfaen", "Consolas"),
        ),
    ]
}

/// The same with a font of their own for sizes and dates.
fn counted(head: &str, text: &str, number: &str) -> Json {
    json!({ "headFont": head, "font": text, "codeFont": "Consolas", "numberFont": number })
}

/// Those whose numbers have a font of their own.
fn counted_texts() -> Vec<(&'static str, Json)> {
    vec![
        // For translators: fonts of the window: words as in a letter, and numbers as from a typewriter.
        (english!("Account book"), counted("Georgia", "Segoe UI", "Courier New")),
        // For translators: fonts of the window: large plain numbers, as on the board of a stadium.
        (
            english!("Scoreboard"),
            counted("Bahnschrift", "Segoe UI", "Bahnschrift"),
        ),
        // For translators: fonts of the window: numbers that go up and down on the line, as in old books.
        (english!("Old figures"), counted("Constantia", "Corbel", "Constantia")),
        // For translators: fonts of the window: numbers as on the screen of a pocket calculator.
        (
            english!("Pocket calculator"),
            counted("Trebuchet MS", "Trebuchet MS", "Lucida Console"),
        ),
        // For translators: fonts of the window: as the timetable in a railway station.
        (
            english!("Timetable"),
            counted("Franklin Gothic Medium", "Franklin Gothic Medium", "Consolas"),
        ),
        // For translators: fonts of the window: fine words with strong numbers.
        (english!("Price list"), counted("Gabriola", "Calibri", "Impact")),
    ]
}

/// The names of the fonts that `theme` has its headings and its text in.
fn fonts_of(theme: &Theme) -> String {
    let fonts = ["headFont", "font"].map(|key| theme.get(key).and_then(Json::as_str).unwrap_or_default());
    let mut fonts: Vec<&str> = fonts.into_iter().filter(|font| !font.is_empty()).collect();
    fonts.dedup();
    i18n::list(&fonts)
}

/// The tab "Shapes and text".
#[must_use]
pub fn shapes(studio: &Studio) -> Rc<dyn Side> {
    let shelves = vec![
        Shelf {
            kind: outlines(),
            label: english!("Shapes"),
            below: None,
            sections: &["corners", "surfaces"],
        },
        Shelf {
            kind: texts(),
            label: english!("Text"),
            below: None,
            sections: &["fonts"],
        },
        Shelf {
            kind: glass(),
            label: english!("Glass"),
            below: Some(behind_glass),
            sections: &["surfaces"],
        },
    ];
    let frames = || Within {
        id: FRAMES,
        // For translators: a tab: what is drawn round the parts of the window, as round a picture on a wall.
        label: english!("Frames"),
        side: frames(studio),
    };
    shelved(studio, shelves, with_added(Vec::new(), || vec![frames()]))
}
