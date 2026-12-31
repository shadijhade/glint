//! The look of Glint's window: what the studio knows of it, how it changes that, and what of it stands on a page.

use super::fault::{Done, Fault};
use super::now::{ask, page};
use super::page::{Block, WheelHandle, Wheeled};
use super::picture::Seen;
use crate::making::js;
use serde_json::{Map, Value as Json, json};

/// A theme, or a part of one, as its file has it.
type Said = Map<String, Json>;

/// What Glint says to `what`, which is for the page that somebody looks at.
async fn said(what: &str, params: Json) -> Done<Json> {
    let mut all = Map::new();
    all.insert("page".into(), json!(page()?));
    if let Json::Object(params) = params {
        all.extend(params.into_iter().filter(|(_, value)| !value.is_null()));
    }
    Ok(ask(&format!("look.{what}"), Json::Object(all)).await?.answer)
}

/// What Glint says to `what`, which is a list of things of one kind. Whatever isn't of that kind is left out.
async fn listed<Of>(what: &str, params: Json, of: impl FnMut(Json) -> Option<Of>) -> Done<Vec<Of>> {
    let said = said(what, params).await?;
    let Json::Array(all) = said else {
        return Err(Fault::broken(format!("Glint has no list for `look.{what}`")));
    };
    Ok(all.into_iter().filter_map(of).collect())
}

/// `value`, if it is a theme.
fn theme_in(value: Json) -> Option<Said> {
    match value {
        Json::Object(theme) => Some(theme),
        _ => None,
    }
}

/// `value`, if it is a text.
fn text_in(value: Json) -> Option<String> {
    match value {
        Json::String(text) => Some(text),
        _ => None,
    }
}

/// What `said` has as `key`, which it hasn't any more then.
fn taken(said: &mut Json, key: &str) -> Json {
    said.get_mut(key).map_or(Json::Null, Json::take)
}

/// The texts in the list `value`.
fn texts_in(value: &Json) -> Vec<String> {
    let texts = value.as_array().into_iter().flatten().filter_map(Json::as_str);
    texts.map(str::to_owned).collect()
}

/// The look that the window has.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Now {
    /// All of it, as the file of a theme has it.
    pub theme: Said,
    /// Whether its dark side is seen.
    pub is_dark: bool,
}

/// The look that the window has.
///
/// # Errors
///
/// When Glint doesn't say: the plugin may not see the look.
pub async fn now() -> Done<Now> {
    let mut said = said("now", json!({})).await?;
    Ok(Now {
        is_dark: said["isDark"].as_bool().unwrap_or(false),
        theme: theme_in(taken(&mut said, "theme")).unwrap_or_default(),
    })
}

/// Has the window look like `theme`, on its dark side or its light one if `is_dark` says which.
///
/// # Errors
///
/// When Glint can't read the theme.
pub async fn wear(theme: &Said, is_dark: Option<bool>) -> Done {
    said("wear", json!({ "theme": theme, "dark": is_dark }))
        .await
        .map(|_| ())
}

/// All colors of one side of `theme`, as they are seen: also those that Glint works out.
///
/// # Errors
///
/// When Glint can't read the theme.
pub async fn colors(theme: &Said, is_dark: bool) -> Done<Said> {
    let said = said("colors", json!({ "theme": theme, "dark": is_dark })).await?;
    Ok(theme_in(said).unwrap_or_default())
}

/// One thing that can be chosen about the look, as Glint's settings have it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Choice {
    /// Its name among the [`rows`].
    pub id: String,
    /// What it is called, in the person's language.
    pub label: String,
    /// What there is to say of it.
    pub hint: String,
    /// The section that it is in, which [`section`] draws.
    pub section: String,
    /// What that is called.
    pub section_label: String,
    /// What can be chosen, for one of a few.
    pub of: Vec<String>,
}

/// All that can be chosen about a look, as Glint's own settings have it.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn options() -> Done<Vec<Choice>> {
    listed("options", json!({}), |mut said| {
        let of = taken(&mut said, "of");
        let mut text = |key: &str| text_in(taken(&mut said, key)).unwrap_or_default();
        let id = text("id");
        (!id.is_empty()).then(|| Choice {
            id,
            label: text("label"),
            hint: text("hint"),
            section: text("section"),
            section_label: text("sectionLabel"),
            of: texts_in(&of),
        })
    })
    .await
}

/// The themes that the person has saved.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn saved() -> Done<Vec<Said>> {
    listed("saved", json!({}), theme_in).await
}

/// Saves `theme`, and says what it is called now. Another one with its name stays, unless this is to go `over` it.
///
/// # Errors
///
/// When Glint can't save it.
pub async fn save(theme: &Said, over: bool) -> Done<String> {
    let said = said("save", json!({ "theme": theme, "over": over })).await?;
    text_in(said).ok_or_else(|| Fault::broken("Glint didn't say what the theme is called now"))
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
pub async fn shared() -> Done<Vec<Said>> {
    listed("shared", json!({}), theme_in).await
}

/// What themes are to be like that Glint thinks up.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ideas {
    /// How many there are to be, up to 24.
    pub count: usize,
    /// What chance begins with. The same gives the same.
    pub seed: f64,
    /// What they are to be like, as somebody types it.
    pub words: Option<String>,
    /// The colors that they are made from.
    pub colors: Option<Vec<String>>,
    /// The side that they are for, if not for any.
    pub is_dark: Option<bool>,
}

/// Themes that Glint thinks up for what is `wanted`.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn ideas(wanted: Ideas) -> Done<Vec<Said>> {
    let Ideas {
        count,
        seed,
        words,
        colors,
        is_dark,
    } = wanted;
    let params = json!({
        "count": count, "seed": js::num(seed), "words": words, "colors": colors, "dark": is_dark,
    });
    listed("ideas", params, theme_in).await
}

/// The theme that `text` is as a theme's file, which is called `name` where it doesn't say.
///
/// # Errors
///
/// For the reason that the person reads, when it is none.
pub async fn read(text: &str, name: Option<&str>) -> Done<Said> {
    let said = said("read", json!({ "text": text, "name": name })).await?;
    theme_in(said).ok_or_else(|| Fault::broken("Glint didn't say which theme that is"))
}

/// The text of the file of `theme`.
///
/// # Errors
///
/// When Glint can't read the theme.
pub async fn write(theme: &Said) -> Done<String> {
    let said = said("write", json!({ "theme": theme })).await?;
    text_in(said).ok_or_else(|| Fault::broken("Glint didn't say what is in the theme's file"))
}

/// Writes the file of `theme` where the person says.
///
/// # Errors
///
/// When Glint can't.
pub async fn export(theme: &Said) -> Done {
    said("export", json!({ "theme": theme })).await.map(|_| ())
}

/// Copies `theme`, and opens the page where it is offered to everyone.
///
/// # Errors
///
/// When Glint can't.
pub async fn share(theme: &Said) -> Done {
    said("share", json!({ "theme": theme })).await.map(|_| ())
}

/// The strongest colors of the picture that the person has behind the window, or else of the one behind their desktop.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn wallpaper() -> Done<Vec<String>> {
    listed("wallpaper", json!({}), text_in).await
}

/// A part of the window that the person has pointed at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pointed {
    /// What it is called.
    pub label: String,
    /// The ids of what can be chosen about it.
    pub options: Vec<String>,
}

/// Has the person press a part of the window, and says which it was. `None` when they press none.
///
/// # Errors
///
/// When Glint doesn't say.
pub async fn point() -> Done<Option<Pointed>> {
    let said = said("point", json!({})).await?;
    let label = said.get("label").and_then(Json::as_str);
    Ok(label.map(|label| Pointed {
        label: label.to_owned(),
        options: texts_in(&said["options"]),
    }))
}

/// What there is in a small window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shows {
    /// Files, one to a line.
    #[default]
    List,
    /// Files as tiles.
    Tiles,
    /// Only what there is over the files: the name in large letters.
    Cover,
}

impl Shows {
    const fn name(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Tiles => "tiles",
            Self::Cover => "cover",
        }
    }
}

/// A small window that looks like `theme`, which only Glint can draw. `shows` says what is in it.
#[must_use]
pub fn picture(theme: &Said, is_dark: bool, shows: Shows) -> Seen {
    let mut drawn = Map::new();
    drawn.insert("look".into(), Json::Object(theme.clone()));
    drawn.insert("dark".into(), json!(is_dark));
    if shows != Shows::List {
        drawn.insert("shows".into(), json!(shows.name()));
    }
    Seen::Drawn(Json::Object(drawn))
}

/// One of Glint's signs, in a `color` and as a `theme` draws it if those are said.
#[must_use]
pub fn sign(sign: &str, color: Option<&str>, theme: Option<&Said>) -> Seen {
    let mut drawn = Map::new();
    drawn.insert("sign".into(), json!(sign));
    if let Some(color) = color {
        drawn.insert("color".into(), json!(color));
    }
    if let Some(theme) = theme {
        drawn.insert("look".into(), Json::Object(theme.clone()));
    }
    Seen::Drawn(Json::Object(drawn))
}

/// Glint's own controls for these options of the look, by their names.
#[must_use]
pub fn rows<Name: AsRef<str>>(options: &[Name]) -> Block {
    let options: Vec<&str> = options.iter().map(AsRef::as_ref).collect();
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

/// The same for only one of them: "stickers", "light" or "wind".
#[must_use]
pub fn handles_of(only: &str) -> Block {
    Block::Other(json!({ "surface": { "kind": "handles", "of": only } }))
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
