//! The look of Glint's window: what the studio knows of it, how it changes that, and what of it stands on a page.

use super::fault::Done;
use super::now::{ask, page};
use super::page::{Block, WheelHandle, Wheeled};
use super::picture::Seen;
use serde_json::{Map, Value as Json, json};

/// What Glint says to `what`, which is for the page that somebody looks at.
async fn said(what: &str, params: Json) -> Done<Json> {
    let mut all = Map::new();
    all.insert("page".into(), json!(page()?));
    if let Json::Object(params) = params {
        all.extend(params.into_iter().filter(|(_, value)| !value.is_null()));
    }
    Ok(ask(&format!("look.{what}"), Json::Object(all)).await?.answer)
}

/// The look that the window has: `{ theme, isDark }`.
///
/// # Errors
///
/// When Glint doesn't say: the plugin may not see the look.
pub async fn now() -> Done<Json> {
    said("now", json!({})).await
}

/// Has the window look like `theme`, on its dark side or its light one if `is_dark` says which.
///
/// # Errors
///
/// When Glint can't read the theme.
pub async fn wear(theme: &Json, is_dark: Option<bool>) -> Done {
    said("wear", json!({ "theme": theme, "dark": is_dark }))
        .await
        .map(|_| ())
}

/// All colors of one side of `theme`, as they are seen: also those that Glint works out.
///
/// # Errors
///
/// When Glint can't read the theme.
pub async fn colors(theme: &Json, is_dark: bool) -> Done<Json> {
    said("colors", json!({ "theme": theme, "dark": is_dark })).await
}

/// All that can be chosen about a look, as Glint's own settings have it.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn options() -> Done<Json> {
    said("options", json!({})).await
}

/// The themes that the person has saved.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn saved() -> Done<Json> {
    said("saved", json!({})).await
}

/// Saves `theme`, over the one that is called `over` if that is said. The answer is what it is called now.
///
/// # Errors
///
/// When Glint can't save it.
pub async fn save(theme: &Json, over: Option<&str>) -> Done<Json> {
    said("save", json!({ "theme": theme, "over": over })).await
}

/// Forgets the saved theme that is called `name`.
///
/// # Errors
///
/// When Glint can't.
pub async fn forget(name: &str) -> Done {
    said("forget", json!({ "name": name })).await.map(|_| ())
}

/// The themes that people share.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn shared() -> Done<Json> {
    said("shared", json!({})).await
}

/// Themes that Glint thinks up for what is `wanted`: `{ count, seed, words, colors, dark }`.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn ideas(wanted: Json) -> Done<Json> {
    said("ideas", wanted).await
}

/// The theme that `text` is as a theme's file, which is called `name` where it doesn't say.
///
/// # Errors
///
/// For the reason that the person reads, when it is none.
pub async fn read(text: &str, name: &str) -> Done<Json> {
    said("read", json!({ "text": text, "name": name })).await
}

/// The text of the file of `theme`.
///
/// # Errors
///
/// When Glint can't read the theme.
pub async fn write(theme: &Json) -> Done<Json> {
    said("write", json!({ "theme": theme })).await
}

/// Writes the file of `theme` where the person says.
///
/// # Errors
///
/// When Glint can't.
pub async fn export(theme: &Json) -> Done {
    said("export", json!({ "theme": theme })).await.map(|_| ())
}

/// Copies `theme`, and opens the page where it is offered to everyone.
///
/// # Errors
///
/// When Glint can't.
pub async fn share(theme: &Json) -> Done {
    said("share", json!({ "theme": theme })).await.map(|_| ())
}

/// The strongest colors of the picture behind the desktop.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn wallpaper() -> Done<Json> {
    said("wallpaper", json!({})).await
}

/// Has the person press a part of the window, and says which it was: `{ label, options }`, or null.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn point() -> Done<Json> {
    said("point", json!({})).await
}

/// A small window that looks like `theme`, which only Glint can draw. `shows` says what is in it, if not the usual.
#[must_use]
pub fn picture(theme: &Json, is_dark: Option<bool>, shows: Option<&str>) -> Seen {
    let mut drawn = Map::new();
    drawn.insert("look".into(), theme.clone());
    if let Some(is_dark) = is_dark {
        drawn.insert("dark".into(), json!(is_dark));
    }
    if let Some(shows) = shows {
        drawn.insert("shows".into(), json!(shows));
    }
    Seen::Drawn(Json::Object(drawn))
}

/// One of Glint's signs, in a `color` and as a `theme` draws it if those are said.
#[must_use]
pub fn sign(sign: &str, color: Option<&str>, theme: Option<&Json>) -> Seen {
    let mut drawn = Map::new();
    drawn.insert("sign".into(), json!(sign));
    if let Some(color) = color {
        drawn.insert("color".into(), json!(color));
    }
    if let Some(theme) = theme {
        drawn.insert("look".into(), theme.clone());
    }
    Seen::Drawn(Json::Object(drawn))
}

/// Glint's own controls for these options of the look, by their names.
#[must_use]
pub fn rows(options: &[&str]) -> Block {
    Block::Other(json!({ "rows": options }))
}

/// A whole section of Glint's own settings for the look.
#[must_use]
pub fn section(section: &str) -> Block {
    Block::Other(json!({ "section": section }))
}

/// The wheel that the colors of a look are chosen on: all colors of one lightness, stronger outwards, with these
/// `handles` on it and a slider for how light the handle is that was moved last.
#[must_use]
pub fn wheel(handles: Vec<WheelHandle>) -> Wheeled {
    Wheeled::new(handles)
}

/// One color of the look by its name in a theme, such as "window", and the others that it goes over to: along a line,
/// out of a point, round one, or between the points of a grid. The person changes the look with it.
#[must_use]
pub fn fill(of: &str) -> Block {
    Block::Other(json!({ "surface": { "kind": "fill", "of": of } }))
}

/// How well everything that is read in the look is read on each part of the window, and the eyes that the look can be
/// seen with: what is on the wheel and on a color of the same page is seen with that eye too.
#[must_use]
pub fn readings() -> Block {
    surface("contrast")
}

/// The picture behind the window, made of blocks: clouds, stripes and rings that are moved, turned, bent and painted,
/// each with a small picture of what it does. The person changes the look with it.
#[must_use]
pub fn blocks() -> Block {
    surface("blocks")
}

/// What falls, rises or drifts over the window: what it is, how much of it there is, in which colors, and the wind that
/// it goes with.
#[must_use]
pub fn specks() -> Block {
    surface("specks")
}

/// The day of the look, from midnight to midnight: the times at which it has other colors, and the time that the window
/// is seen at while this is on the page.
#[must_use]
pub fn day() -> Block {
    surface("day")
}

/// The kinds of places that the look is another in, such as among music or pictures. The window is seen as it is in the
/// one that is chosen, while this is on the page.
#[must_use]
pub fn places() -> Block {
    surface("places")
}

/// What is taken hold of in the window itself while this is on the page: the stickers, the place that the light comes from
/// and how strong it is, and the wind that things drift with. The page says which of them is chosen, and has the same in
/// rows for the keyboard.
#[must_use]
pub fn handles() -> Block {
    surface("handles")
}

/// A pad to draw on by hand, for the drawing that the look has by this name, such as "scene", "folder" or "frame-card".
/// What is drawn is in the window at once.
#[must_use]
pub fn pad(of: &str) -> Block {
    Block::Other(json!({ "surface": { "kind": "pad", "of": of } }))
}

/// Something of this `kind` that the look is made with by hand, which has nothing more to say.
fn surface(kind: &str) -> Block {
    Block::Other(json!({ "surface": { "kind": kind } }))
}
