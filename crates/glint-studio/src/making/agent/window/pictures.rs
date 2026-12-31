//! The small pictures in a window: folders, files, places and signs, in the colors of the part that they are on. They
//! are the theme's own drawings, or else Glint's in the look that the theme has chosen.

use super::frame::{Frame, look_in};
use super::hues::{files_on, kind_on, place_on};
use super::looks::{Paints, SMALL, page_of, place_of, scale_of};
use super::signs::strokes_of;
use super::stickers::{Kind, Spot, motif_at, motif_of};
use super::tones::{Tone, WHITE};
use crate::making::poster::drawings::{Use, drawing_for, placed};
use crate::making::poster::folders::folder;
use crate::making::poster::look::{Look, Room, clipped, cornered, filled, lined, moved, n, path, rect};
use glint_model::cut::Cut as _;
use glint_model::file_types::{Kind as Sort, kind_of_name};
use glint_model::style::Drawings;

/// How thick lines are, how they end and how they meet. Windows' own signs are Glint's here, as fine as those are.
fn lines_of(look: &Look) -> (f64, &'static str, &'static str) {
    match look.chosen("strokes") {
        "thin" => (1.25, "round", "round"),
        "thick" => (2.75, "round", "round"),
        "sharp" => (2.0, "square", "miter"),
        "windows" => (1.5, "round", "round"),
        _ => (2.0, "round", "round"),
    }
}

/// The sign `name` with its middle at (x, y), in the lines that the theme has, as large as most are.
#[must_use]
pub fn sign_at(frame: &Frame, name: &str, x: f64, y: f64, color: &str) -> String {
    sized_sign_at(frame, name, [x, y], color, 16.0, 1.0)
}

/// The same in another size, of which only so `much` is seen.
#[must_use]
pub fn sized_sign_at(frame: &Frame, name: &str, [x, y]: [f64; 2], color: &str, size: f64, much: f64) -> String {
    let (thick, ends, meets) = lines_of(&frame.look);
    let at = format!(
        "translate({} {}) scale({})",
        n(x - size / 2.0),
        n(y - size / 2.0),
        scale_of(size)
    );
    let line = lined(color, thick, much);
    let how = format!(r#"transform="{at}" {line} stroke-linecap="{ends}" stroke-linejoin="{meets}""#);
    path(strokes_of(name).unwrap_or_default(), &how)
}

/// The drawing that a theme has for something called `name`, or else for all that is called `usual`.
fn own_for<'look>(look: &'look Look, name: &str, usual: &str) -> Option<&'look str> {
    let own = drawing_for(look, name).or_else(|| drawing_for(look, usual));
    own.filter(|own| !own.is_empty())
}

/// A folder, which a theme can have drawn by this `name`. What it names for its sign is on it where it is large enough
/// to be seen.
#[must_use]
pub fn folder_at(frame: &Frame, tone: &Tone, x: f64, y: f64, size: f64, name: &str) -> String {
    let look = look_in(frame, tone);
    let said = motif_of(look.chosen("folderSign")).filter(|_| size >= SMALL);
    let sign = said.as_ref().filter(|said| said.kind == Kind::Sign);
    let strokes = sign.and_then(|sign| strokes_of(&sign.name));
    let unknown = sign.filter(|_| strokes.is_none());
    if let Some(sign) = unknown {
        frame.hint(format!(r#"the sign "{}" on the folders (it is left out)"#, sign.name));
    }
    if let Some(own) = own_for(&look, name, "folder") {
        let used = Use {
            name: &format!("{}-{name}", tone.id),
            color: &tone.folder,
            sign: strokes.unwrap_or_default(),
            fit: "",
        };
        return placed(&look, own, Room::even(x, y, size), used);
    }
    let drawn = folder(&look, x, y, size);
    match said.as_ref().filter(|_| unknown.is_none()) {
        Some(said) => {
            let spot = Spot {
                x: x + size / 2.0,
                y: y + size * 0.6,
                high: size / 3.0,
                color: ink_on(&look, tone),
            };
            [drawn, motif_at(frame, tone, said, &spot)].concat()
        }
        None => drawn,
    }
}

/// Where the picture stands that is in an open folder: how far from its start and its top, and how wide it is, of 48.
const PRINT: [f64; 3] = [7.5, 5.2, 33.0];

/// A folder as large tiles have one with pictures in it, called `name`: both halves that the theme has of an open one,
/// and a picture between them. `None` where it hasn't both.
#[must_use]
pub fn open_folder_at(frame: &Frame, tone: &Tone, x: f64, y: f64, size: f64, name: &str) -> Option<String> {
    let look = look_in(frame, tone);
    let half = |end: &str| {
        let named = [name, "-", end].concat();
        let own = own_for(&look, &named, &["folder-", end].concat())?;
        let used = Use {
            name: &format!("{}-{named}", tone.id),
            color: &tone.folder,
            ..Use::default()
        };
        Some(placed(&look, own, Room::even(x, y, size), used))
    };
    let (back, front) = (half("back")?, half("front")?);
    let unit = size / 48.0;
    let [left, top, wide] = PRINT.map(|part| part * unit);
    let paper = Room {
        x: x + left,
        y: y + top,
        wide,
        high: wide * 0.75,
    };
    let edge = unit;
    let print = [
        rect(paper.x, paper.y, wide, paper.high, unit * 1.8, &filled(WHITE, 1.0)),
        photo(paper.x + edge, paper.y + edge, wide - edge * 2.0),
    ];
    let print = clipped(&look, "print", &cornered(paper, [unit * 1.8; 4]), &print.concat());
    Some([back, print, front].concat())
}

/// A photo, as nobody's own are in the picture: a bay in the morning.
#[must_use]
pub fn photo(x: f64, y: f64, wide: f64) -> String {
    let at = format!(
        r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="0 0 120 90">"#,
        n(x),
        n(y),
        n(wide),
        n(wide * 0.75)
    );
    let drawn = concat!(
        r##"<path d="M0 0H120V90H0z" fill="#f3c08b"/><path d="M0 0H120V26H0z" fill="#f7d9a8"/><circle cx="82" "##,
        r##"cy="40" r="11" fill="#fff4d6"/><path d="M0 46L22 32L44 46L64 36L92 48L120 38V60H0z" fill="#b5708a"/>"##,
        r##"<path d="M0 54H120V90H0z" fill="#4d6d9a"/><path d="M62 60H102M70 67H96M58 74H106" stroke="#fbe3b4" "##,
        r#"stroke-width="2" stroke-opacity=".7"/></svg>"#,
    );
    [at.as_str(), drawn].concat()
}

/// The color of a sign on a folder: white where the folder is filled, and the folder's own where that is of lines.
fn ink_on<'tone>(look: &Look, tone: &'tone Tone) -> &'tone str {
    match look.chosen("icons") {
        "line" | "neon" => &tone.folder,
        "block" | "sketch" => &tone.text,
        _ => WHITE,
    }
}

/// The sign of a kind of file, and what a theme's own drawing of it is called.
fn kind_of(kind: &str) -> (&'static str, &str) {
    match kind {
        "image" => ("image", "image"),
        "video" => ("play", "video"),
        "audio" => ("music", "audio"),
        "document" | "pdf" => ("text-align-start", "text"),
        "sheet" => ("sheet", "sheet"),
        "slides" => ("presentation", "slides"),
        "archive" => ("package", "archive"),
        "code" => ("code-xml", "code"),
        // Text too.
        other => ("text-align-start", other),
    }
}

/// A file of a kind.
#[must_use]
pub fn page_at(frame: &Frame, tone: &Tone, x: f64, y: f64, size: f64, kind: &str) -> String {
    let look = look_in(frame, tone);
    let (sign, drawn) = kind_of(kind);
    let color = &kind_on(frame, tone, kind);
    let strokes = strokes_of(sign).unwrap_or_default();
    if let Some(own) = own_for(&look, &format!("file-{drawn}"), "file") {
        let used = Use {
            name: &format!("{}-file-{kind}", tone.id),
            color,
            sign: strokes,
            fit: "",
        };
        return placed(&look, own, Room::even(x, y, size), used);
    }
    let paints = paints_on(tone, color, size, strokes);
    moved(x, y, size / 48.0, &page_of(&look, &paints), 0.0)
}

/// The kind that is called so in these windows of what Glint knows as this one: "code".
fn sort_of(kind: &Sort) -> &'static str {
    let name = Drawings::of_kind(kind.icon).and_then(|name| name.strip_prefix("file-"));
    name.unwrap_or("text")
}

/// The theme's own drawing for the files whose names end in `ending`, such as "rs". `None` where it has none.
#[must_use]
pub fn ending_at(frame: &Frame, tone: &Tone, x: f64, y: f64, size: f64, ending: &str) -> Option<String> {
    let look = look_in(frame, tone);
    let name = Drawings::of_ending(ending)?;
    let own = drawing_for(&look, &name).filter(|own| !own.is_empty())?;
    let kind = kind_of_name(&["x.", ending].concat());
    let (sign, _) = kind_of(sort_of(kind));
    let used = Use {
        name: &format!("{}-{name}", tone.id),
        color: &files_on(frame, tone, kind),
        sign: strokes_of(sign).unwrap_or_default(),
        fit: "",
    };
    Some(placed(&look, own, Room::even(x, y, size), used))
}

/// A file of a kind by its `name`: what the theme has drawn for its ending, or else for its kind.
#[must_use]
pub fn file_at(frame: &Frame, tone: &Tone, x: f64, y: f64, size: f64, kind: &str, name: &str) -> String {
    let ending = name.rfind('.').map(|at| name.cut(at + 1..));
    let own = ending.and_then(|ending| ending_at(frame, tone, x, y, size, ending));
    own.unwrap_or_else(|| page_at(frame, tone, x, y, size, kind))
}

/// The theme's own drawing for a button of the window: "min", "max" or "close". `None` where it has none.
#[must_use]
pub fn button_at(frame: &Frame, tone: &Tone, which: &str, x: f64, y: f64, size: f64) -> Option<String> {
    let look = look_in(frame, tone);
    let name = ["btn-", which].concat();
    let own = drawing_for(&look, &name).filter(|own| !own.is_empty())?;
    let used = Use {
        name: &format!("{}-{name}", tone.id),
        color: &tone.text,
        ..Use::default()
    };
    Some(placed(&look, own, Room::even(x, y, size), used))
}

/// What a picture is drawn with that is on `tone`.
fn paints_on<'paints>(tone: &'paints Tone, color: &'paints str, size: f64, strokes: &'static str) -> Paints<'paints> {
    Paints {
        color,
        ink: &tone.text,
        ground: &tone.ground,
        is_small: size < SMALL,
        strokes,
    }
}

/// The sign of each place, for the looks that have one frame for all of them.
fn sign_of(place: &str) -> &'static str {
    match place {
        "recent" => "clock",
        "gallery" => "images",
        "home" => "house",
        "desktop" => "monitor",
        "downloads" => "download",
        "pictures" => "image",
        "music" => "music",
        "videos" => "film",
        "drive" => "hard-drive",
        "bin" => "trash",
        "settings" => "settings",
        _ => "file-text",
    }
}

/// A place in the sidebar or on a tab, in a color that isn't its own where something is to be said with it.
#[must_use]
pub fn place_at(frame: &Frame, tone: &Tone, x: f64, y: f64, size: f64, place: &str, color: Option<&str>) -> String {
    let look = look_in(frame, tone);
    let color = &color.map_or_else(|| place_on(frame, tone, place), str::to_owned);
    let strokes = strokes_of(sign_of(place)).unwrap_or_default();
    if let Some(own) = own_for(&look, &format!("place-{place}"), "place") {
        let used = Use {
            name: &format!("{}-place-{place}", tone.id),
            color,
            sign: strokes,
            fit: "",
        };
        return placed(&look, own, Room::even(x, y, size), used);
    }
    let paints = paints_on(tone, color, size, strokes);
    moved(x, y, size / 24.0, &place_of(&look, place, &paints, tone.is_dark), 0.0)
}
