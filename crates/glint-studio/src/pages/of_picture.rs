//! Looks from colors: from those of a picture, from the wallpaper's, or from one alone. The window has one of the looks,
//! and small windows show the others.

use super::background::calm::after;
use super::of_theme::{Choice, windows_for};
use super::studio::{Side, Studio};
use super::work::{How, Known, for_both};
use crate::does;
use crate::making::color::{hex_of, middle, rgb_of};
use crate::making::js;
use crate::making::letters::{is_space, trimmed};
use crate::making::modes::{other_side, whole_of};
use crate::making::photo::{MOST, Main, READINGS, Reading, main_colors};
use crate::making::theme::{Theme, palette_of};
use crate::sdk::fault::{Done, Fault, Stop};
use crate::sdk::files::Item;
use crate::sdk::looks;
use crate::sdk::now;
use crate::sdk::page::{Block, Handle, Pick, ui};
use crate::sdk::picture::{Picture, Pixels};
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::{english, t};
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What the names of pictures end in.
pub const PICTURES: [&str; 11] = [
    "png", "jpg", "jpeg", "webp", "bmp", "gif", "heic", "avif", "tif", "tiff", "svg",
];

/// How large a picture is for its colors, and how large it is seen.
const SMALL: f64 = 160.0;
const LARGE: f64 = 640.0;

/// How much it counts that a place is in the middle of the picture, beside how near its color is.
const MIDDLE: f64 = 900.0;

/// How long the person rests before the small windows are drawn for what they have dragged, in milliseconds.
const RESTS: f64 = 300.0;

/// The colors that are offered where any can be chosen.
const ANY: [(&str, &str); 10] = [
    ("#e5484d", english!("Red")),
    ("#f76b15", english!("Orange")),
    ("#f5b400", english!("Yellow")),
    ("#30a46c", english!("Green")),
    ("#0d9b8a", english!("Teal")),
    ("#1c7ed6", english!("Blue")),
    ("#8e4ec6", english!("Purple")),
    ("#e93d82", english!("Pink")),
    ("#a07553", english!("Brown")),
    ("#7c828a", english!("Gray")),
];

/// What can be pressed for its color: one alone, or all of them where it doesn't say which.
#[derive(Clone)]
pub struct Swatch {
    one: Option<String>,
    colors: Vec<Main>,
    title: String,
}

/// A look from the colors, on one side of the window.
#[derive(Clone)]
struct Look {
    way: &'static Reading,
    choice: Choice,
}

impl AsRef<Choice> for Look {
    fn as_ref(&self) -> &Choice {
        &self.choice
    }
}

/// How a page of looks from colors begins.
#[derive(Default)]
pub struct Begins {
    /// What can be pressed on it for a color. Those are its own colors without this.
    pub swatches: Option<Vec<Swatch>>,
    /// Whether the window keeps the look that it has until something is chosen.
    pub waits: bool,
    /// Makes that one step with what was changed just before with the same word, as while somebody types.
    pub joins: Option<&'static str>,
    /// The way that the person has chosen before to see such colors in, which stays on the side that is seen.
    pub way: Option<&'static Reading>,
}

/// What was chosen for a look: one color, or none where it has all of them, and the way to see it.
type Chosen = (Option<String>, &'static Reading);

/// A page of looks from colors.
pub struct Colored {
    studio: Studio,
    name: String,
    colors: Vec<Main>,
    swatches: Vec<Swatch>,
    waits: Cell<bool>,
    joins: Option<&'static str>,
    /// Whether the way was chosen before.
    is_chosen: bool,
    /// What was chosen for each look that the window had from here. So "Undo" brings that back too.
    known: Known<Chosen>,
    one: RefCell<Option<String>>,
    way: Cell<&'static Reading>,
    all: RefCell<Vec<Look>>,
    /// What waits for the hand to rest.
    rests: RefCell<Option<Stop>>,
}

/// `theme` for the light and the dark, also where it has colors for one of them alone.
#[must_use]
pub fn on_both_sides(theme: &Theme) -> Theme {
    let mode = theme.get("mode").and_then(Json::as_str);
    let is_dark = mode == Some("dark");
    let has_both = (mode != Some("light") && !is_dark) || !palette_of(theme, !is_dark).is_empty();
    if has_both {
        return for_both(theme);
    }
    other_side(theme, is_dark, &whole_of(&palette_of(theme, is_dark), is_dark))
}

/// Colors of which only the order is known. The first one is the largest.
fn ranked(colors: &[String]) -> Vec<Main> {
    let main = |(nth, color): (usize, &String)| Main {
        color: color.clone(),
        share: 1.0 / nearest_f64(nth + 2),
    };
    colors.iter().enumerate().map(main).collect()
}

/// The colors beside one another, each as wide as its share.
fn drawn(colors: &[Main]) -> Picture {
    let whole = colors.iter().fold(0.0, |sum, main| sum + main.share);
    let mut from = 0.0;
    let bars = colors.iter().map(|Main { color, share }| {
        let at = js::text(from);
        from += (48.0 * share) / whole;
        format!("<path d=\"M{at} 0H48V32H{at}z\" fill=\"{color}\"/>")
    });
    let bars: String = bars.collect();
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"96\" height=\"64\" viewBox=\"0 0 48 32\">{bars}</svg>"
    );
    Picture::of_bytes(svg.into_bytes())
}

/// The colors as they can be pressed: all of them, and each alone.
fn swatches_of(colors: &[Main]) -> Vec<Swatch> {
    if colors.len() < 2 {
        return Vec::new();
    }
    let all = Swatch {
        one: None,
        colors: colors.to_vec(),
        title: t!("All its colors"),
    };
    let each = colors.iter().map(|main| Swatch {
        one: Some(main.color.clone()),
        colors: vec![main.clone()],
        title: main.color.clone(),
    });
    std::iter::once(all).chain(each).collect()
}

/// The page of the looks that some colors give, for themes with this name.
#[must_use]
pub fn from_colors(studio: &Studio, name: impl Into<String>, colors: Vec<Main>, begins: Begins) -> Rc<Colored> {
    let [first, ..] = &READINGS;
    let page = Colored {
        studio: studio.clone(),
        name: name.into(),
        swatches: begins.swatches.unwrap_or_else(|| swatches_of(&colors)),
        colors,
        waits: Cell::new(begins.waits),
        joins: begins.joins,
        is_chosen: begins.way.is_some(),
        known: Known::default(),
        one: RefCell::default(),
        way: Cell::new(begins.way.unwrap_or(first)),
        all: RefCell::default(),
        rests: RefCell::default(),
    };
    page.makes();
    Rc::new(page)
}

impl Colored {
    /// The way that the person has chosen to see the colors in, if that isn't the first one.
    #[must_use]
    pub fn way(&self) -> Option<&'static Reading> {
        let [first, ..] = &READINGS;
        Some(self.way.get()).filter(|way| way.id != first.id)
    }

    /// The color that is used alone, if one is.
    #[must_use]
    pub fn one(&self) -> Option<String> {
        self.one.borrow().clone()
    }

    /// The look that the colors give when they are seen in this `way`. Without a side it is seen on the one it is for.
    fn look_of(&self, way: &'static Reading, is_dark: Option<bool>) -> Look {
        let theme = match &*self.one.borrow() {
            Some(color) => {
                let one = Main {
                    color: color.clone(),
                    share: 1.0,
                };
                way.make(&[one], &self.name)
            }
            None => way.make(&self.colors, &self.name),
        };
        let is_dark = is_dark.unwrap_or_else(|| theme.get("mode").and_then(Json::as_str) == Some("dark"));
        Look {
            way,
            choice: Choice::new(on_both_sides(&theme), is_dark, say(way.label)),
        }
    }

    /// Makes the looks that are seen as small windows: each in the light, and in the dark.
    fn makes(&self) {
        let looks = READINGS.iter().map(|way| self.look_of(way, Some(false)));
        let both = looks.flat_map(|look| {
            let choice = look.choice.on(true);
            [look.clone(), Look { choice, ..look }]
        });
        let all = both.collect();
        *self.all.borrow_mut() = all;
    }

    async fn wear(&self, look: Look, joins: Option<&str>) -> Done {
        let Look { way, choice } = look;
        self.way.set(way);
        let how = How {
            is_dark: Some(choice.is_dark),
            joins: joins.map(str::to_owned),
        };
        let work = self.studio.work();
        work.change(choice.title, |_| (*choice.theme).clone(), how).await?;
        self.known.set(work, (self.one(), way));
        Ok(())
    }

    /// Uses one color alone, or all of them again. With `joins` it goes on, as while somebody drags.
    pub async fn uses(self: Rc<Self>, one: Option<String>, joins: Option<&'static str>) -> Done {
        *self.one.borrow_mut() = one;
        let look = self.look_of(self.way.get(), Some(self.studio.work().is_dark()));
        self.wear(look, joins).await?;
        if let Some(before) = self.rests.take() {
            before.stop();
        }
        if joins.is_none() {
            self.makes();
            return Ok(());
        }
        let dropped = Stop::new();
        *self.rests.borrow_mut() = Some(dropped.clone());
        now::goes_on(async move {
            if !after(RESTS, &dropped).await {
                return Ok(());
            }
            self.makes();
            self.studio.given().renew()
        });
        Ok(())
    }

    async fn begins(self: Rc<Self>) -> Done {
        let work = self.studio.work();
        if !self.waits.get() {
            let look = self.look_of(self.way.get(), self.is_chosen.then(|| work.is_dark()));
            self.wear(look, self.joins).await?;
        }
        self.waits.set(true);
        if let Some(before) = self.known.get(work) {
            let (one, way) = &*before;
            self.one.borrow_mut().clone_from(one);
            self.way.set(way);
            self.makes();
        }
        Ok(())
    }
}

impl Side for Colored {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(self.begins())
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, work) = (&self, self.studio.work());
        let (one, is_known) = (self.one(), self.known.get(work).is_some());
        let swatches = || {
            ui::tiles(self.swatches.clone())
                .id("colors")
                .size("small")
                .pick(Pick::One)
                .picked(|swatch| is_known && swatch.one == one)
                .picture(|swatch| drawn(&swatch.colors).into())
                .title(|swatch| swatch.title.clone())
                .on_change(does!([me] |picked: Vec<Swatch>| {
                    match picked.into_iter().next() {
                        Some(swatch) => me.uses(swatch.one, None).await,
                        None => Ok(()),
                    }
                }))
        };
        let all = self.all.borrow().clone();
        let wears = does!([me] |look: Look| { me.wear(look, None).await });
        vec![
            (!self.swatches.is_empty()).then(swatches).into(),
            windows_for(work, "ways", all, wears).into(),
        ]
    }
}

/// Where on the picture a color is, or the one that is nearest to it, as how far that is from the left and from the
/// top. Of many such places it is one in the middle.
fn place_of(pixels: &Pixels, color: &str) -> (f64, f64) {
    let wanted = rgb_of(color).map(|part| part * 255.0);
    let (wide, high) = (nearest_f64(pixels.width), nearest_f64(pixels.height));
    let (mut place, mut least) = ((0.5, 0.5), f64::INFINITY);
    for (row, line) in pixels.data.chunks(pixels.width.max(1) * 4).enumerate() {
        for (column, pixel) in line.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] < 128 {
                continue;
            }
            let here = ((nearest_f64(column) + 0.5) / wide, (nearest_f64(row) + 0.5) / high);
            let aside = (here.0 - 0.5) * (here.0 - 0.5) + (here.1 - 0.5) * (here.1 - 0.5);
            let far = wanted.iter().zip(pixel).fold(aside * MIDDLE, |sum, (part, own)| {
                let off = f64::from(*own) - part;
                sum + off * off
            });
            if far < least {
                (place, least) = (here, far);
            }
        }
    }
    place
}

/// The color of the picture there. There is none where it is seen through.
fn color_at(pixels: &Pixels, across: f64, down: f64) -> Option<String> {
    let at = |far: f64, count: usize| {
        let place = saturating_usize((far * nearest_f64(count)).floor());
        place.min(count.saturating_sub(1))
    };
    let (x, y) = (at(across, pixels.width), at(down, pixels.height));
    let pixel = pixels.data.as_chunks::<4>().0.get(y * pixels.width + x)?;
    let [red, green, blue, seen] = pixel.map(f64::from);
    (seen >= 128.0).then(|| hex_of([red, green, blue].map(|part| part / 255.0)))
}

/// The name of a theme from that of a file: "bay-at-dawn" is "Bay at dawn".
fn name_from(stem: &str) -> String {
    let words = stem.split(|letter: char| letter == '-' || letter == '_' || is_space(letter));
    let name = words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    let mut letters = trimmed(&name).chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    [first.unwrap_or_default().as_str(), letters.as_str()].concat()
}

/// Shows the page of a picture in the place of what is there.
pub async fn open_picture(studio: &Studio, item: Item) -> Done {
    let name = item.name.clone();
    let side = of_picture(studio, item).await?;
    studio.over(name, side).await
}

/// Has the page take a picture that is dropped on it.
#[must_use]
pub fn takes_pictures(studio: &Studio) -> Block {
    let opens = does!([studio] |items: Vec<Json>| {
        match items.first() {
            Some(item) => open_picture(&studio, Item::read(item)).await,
            None => Ok(()),
        }
    });
    ui::dropped(t!("Make a theme of its colors"), opens)
        .types(&PICTURES)
        .into()
}

/// The dot on a picture, with the color that is under it.
#[derive(Debug, Clone, PartialEq)]
struct Dot {
    color: String,
    across: f64,
    down: f64,
}

/// The page of a picture.
struct OfPicture {
    studio: Studio,
    colored: Rc<Colored>,
    name: String,
    pixels: Pixels,
    /// The picture as it is seen.
    seen: Picture,
    dot: RefCell<Dot>,
}

fn dot_on(pixels: &Pixels, color: &str) -> Dot {
    let (across, down) = place_of(pixels, color);
    Dot {
        color: color.to_owned(),
        across,
        down,
    }
}

/// The page of a picture. When the dot on it is dragged, the window has the color that is under it.
pub async fn of_picture(studio: &Studio, item: Item) -> Done<Rc<dyn Side>> {
    let pixels = item.picture().fit(SMALL, SMALL).pixels().await?;
    let colors = main_colors(&pixels, MOST);
    let Some(first) = colors.first() else {
        return Err(Fault::Said(t!("There are no colors in it")));
    };
    let dot = dot_on(&pixels, &first.color);
    let colored = from_colors(studio, name_from(item.stem()), colors, Begins::default());
    // The dot would cover a small one.
    let (wide, high) = (nearest_f64(pixels.width), nearest_f64(pixels.height));
    let larger = SMALL / js::larger(wide, high);
    let seen = if larger > 1.0 {
        let side = |side: f64| js::larger(1.0, js::round(side * larger));
        item.picture().resize(side(wide), side(high))
    } else {
        item.picture().fit(LARGE, LARGE)
    };
    Ok(Rc::new(OfPicture {
        studio: studio.clone(),
        colored,
        name: item.name,
        pixels,
        seen,
        dot: RefCell::new(dot),
    }))
}

impl OfPicture {
    async fn moves(&self, across: f64, down: f64) -> Done {
        let Some(color) = color_at(&self.pixels, across, down) else {
            return Ok(());
        };
        *self.dot.borrow_mut() = Dot {
            color: color.clone(),
            across,
            down,
        };
        Rc::clone(&self.colored).uses(Some(color), Some("picture")).await
    }
}

impl Side for OfPicture {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Rc::clone(&self.colored).opens()
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let me = &self;
        let one = self.colored.one();
        if let Some(color) = one.filter(|color| *color != self.dot.borrow().color) {
            let dot = dot_on(&self.pixels, &color);
            *self.dot.borrow_mut() = dot;
        }
        let Dot { color, across, down } = self.dot.borrow().clone();
        let handle = Handle {
            across,
            down,
            label: Some(t!("The color of the window")),
            color: Some(color),
            step: None,
        };
        vec![
            takes_pictures(&self.studio),
            ui::picture(self.seen.clone(), self.name.as_str())
                .id("picture")
                .handles(
                    vec![handle],
                    does!([me] |_handle: usize, across: f64, down: f64| { me.moves(across, down).await }),
                )
                .into(),
            Rc::clone(&self.colored).blocks().into(),
        ]
    }
}

/// The page of the picture that is behind the desktop, or behind Glint's window.
pub async fn of_wallpaper(studio: &Studio) -> Done<Rc<dyn Side>> {
    let colors = looks::wallpaper().await?;
    if colors.is_empty() {
        return Err(Fault::Said(t!("There is no picture behind your windows")));
    }
    Ok(from_colors(studio, "", ranked(&colors), Begins::default()))
}

/// The page of one color.
struct OfColor {
    colored: Rc<Colored>,
    /// The one that is there before any is chosen.
    first: String,
}

/// The page of one color that the person chooses.
#[must_use]
pub fn of_color(studio: &Studio) -> Rc<dyn Side> {
    let swatches = ANY.map(|(color, label)| Swatch {
        one: Some(color.to_owned()),
        colors: ranked(&[color.to_owned()]),
        title: say(label),
    });
    let first = middle(studio.work().seen().get("accent").map_or("", String::as_str));
    let begins = Begins {
        swatches: Some(swatches.to_vec()),
        waits: true,
        ..Begins::default()
    };
    Rc::new(OfColor {
        colored: from_colors(studio, "", ranked(std::slice::from_ref(&first)), begins),
        first,
    })
}

impl Side for OfColor {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Rc::clone(&self.colored).opens()
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, color) = (&self, self.colored.one());
        vec![
            ui::color(t!("Color"), color.unwrap_or_else(|| self.first.clone()))
                .id("color")
                .on_text(does!([me] |color: String| {
                    Rc::clone(&me.colored).uses(Some(color), Some("color")).await
                }))
                .into(),
            Rc::clone(&self.colored).blocks().into(),
        ]
    }
}

#[cfg(test)]
mod tests;
