//! What "Resize and convert" does to a picture: its settings, and the steps that come of them for a picture of some size.

use super::Size;
use glint_plugin::js;
use glint_plugin::letters::trimmed;
use glint_plugin::picture::Picture;
use serde_json::{Value as Json, json};

one_of! {
    /// What says how large a picture becomes.
    Measure {
        /// It stays as large as it is.
        Same = "same",
        /// Its longest side.
        Longest = "longest",
        /// Its width.
        Width = "width",
        /// Its height.
        Height = "height",
        /// A part of what it was.
        Percent = "percent",
    }
}

one_of! {
    /// How a picture gets another shape.
    Way {
        /// Its edges are cut off.
        Cut = "cut",
        /// It is put on a ground.
        Ground = "ground",
    }
}

one_of! {
    /// What is left of a picture whose edges are cut off.
    Keep {
        /// Its top, or its left.
        Start = "start",
        /// Its middle.
        Middle = "middle",
        /// Its bottom, or its right.
        End = "end",
    }
}

one_of! {
    /// Whether a picture is seen as in a mirror.
    Flip {
        /// It isn't.
        None = "none",
        /// With its left at the right.
        Sideways = "sideways",
        /// With its top at the bottom.
        UpsideDown = "upside down",
    }
}

/// The shape that a picture has already, and the format.
pub const SAME: &str = "same";

/// The shape that the person types.
pub const OTHER: &str = "other";

/// What the person has set.
#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    /// What says how large it becomes.
    pub size: Measure,
    /// How many pixels that side has then.
    pub pixels: f64,
    /// Or how many percent are left.
    pub percent: f64,
    /// Whether a picture that is smaller than that becomes larger.
    pub enlarges: bool,
    /// [`SAME`], a shape such as "16:9", or [`OTHER`] for the one that is typed as `other_shape`.
    pub shape: String,
    /// What is typed as a shape.
    pub other_shape: String,
    /// How a picture gets that shape.
    pub by: Way,
    /// What is left where its edges are cut off.
    pub keep: Keep,
    /// The color of the ground: "#ffffff".
    pub ground: String,
    /// By how many degrees it is turned to the right.
    pub turn: f64,
    /// Whether it is seen as in a mirror.
    pub flip: Flip,
    /// How much brighter it becomes, from -100 to 100.
    pub brightness: f64,
    /// How much more contrast it gets.
    pub contrast: f64,
    /// How much stronger its colors become.
    pub saturation: f64,
    /// How much sharper it becomes, from 0 to 100.
    pub sharpness: f64,
    /// [`SAME`], or the kind of a format.
    pub format: String,
    /// With which quality it is written.
    pub quality: f64,
    /// How the new files are called: "{name} small".
    pub names: String,
}

impl Recipe {
    /// The settings that are kept as `kept`. What isn't there is as it is in `first`.
    #[must_use]
    pub fn read(kept: &Json, first: &Self) -> Self {
        let number = |key: &str, first: f64| kept[key].as_f64().unwrap_or(first);
        let text = |key: &str, first: &str| kept[key].as_str().unwrap_or(first).to_owned();
        let one = |key: &str| kept[key].as_str().unwrap_or_default();
        Self {
            size: Measure::of(one("size")).unwrap_or(first.size),
            pixels: number("pixels", first.pixels),
            percent: number("percent", first.percent),
            enlarges: kept["enlarges"].as_bool().unwrap_or(first.enlarges),
            shape: text("shape", &first.shape),
            other_shape: text("otherShape", &first.other_shape),
            by: Way::of(one("by")).unwrap_or(first.by),
            keep: Keep::of(one("keep")).unwrap_or(first.keep),
            ground: text("ground", &first.ground),
            turn: number("turn", first.turn),
            flip: Flip::of(one("flip")).unwrap_or(first.flip),
            brightness: number("brightness", first.brightness),
            contrast: number("contrast", first.contrast),
            saturation: number("saturation", first.saturation),
            sharpness: number("sharpness", first.sharpness),
            format: text("format", &first.format),
            quality: number("quality", first.quality),
            names: text("names", &first.names),
        }
    }

    /// The settings as they are kept.
    #[must_use]
    pub fn written(&self) -> Json {
        json!({
            "size": self.size.to_string(),
            "pixels": js::num(self.pixels),
            "percent": js::num(self.percent),
            "enlarges": self.enlarges,
            "shape": self.shape,
            "otherShape": self.other_shape,
            "by": self.by.to_string(),
            "keep": self.keep.to_string(),
            "ground": self.ground,
            "turn": js::num(self.turn),
            "flip": self.flip.to_string(),
            "brightness": js::num(self.brightness),
            "contrast": js::num(self.contrast),
            "saturation": js::num(self.saturation),
            "sharpness": js::num(self.sharpness),
            "format": self.format,
            "quality": js::num(self.quality),
            "names": self.names,
        })
    }
}

/// A picture for which a recipe was followed.
#[derive(Debug, Clone)]
pub struct Followed {
    /// The picture as it was, but as large as the new one and in its shape, so that the two can be compared.
    pub before: Picture,
    /// The new one.
    pub after: Picture,
    /// How large that is.
    pub size: Size,
}

/// How much wider than high a shape is that is written as "16:9". `None` when that is no shape.
#[must_use]
pub fn ratio_of(shape: &str) -> Option<f64> {
    let side = |text: &str| {
        let text = trimmed(text);
        let (whole, part) = text
            .split_once(['.', ','])
            .map_or((text, None), |(whole, part)| (whole, Some(part)));
        let is_number = |text: &str| !text.is_empty() && text.bytes().all(|digit| digit.is_ascii_digit());
        let is_one = is_number(whole) && part.is_none_or(is_number);
        is_one.then(|| js::number(&text.replace(',', ".")))
    };
    let (width, height) = shape.split_once([':', '/', 'x', '×'])?;
    let ratio = side(width)? / side(height)?;
    (ratio > 0.0 && ratio < f64::INFINITY).then_some(ratio)
}

/// Follows the `recipe` for a `picture` of this `size`. When it `is_solid`, its see-through places get the ground's color.
#[must_use]
pub fn follow(picture: &Picture, size: Size, recipe: &Recipe, is_solid: bool) -> Followed {
    let turned = turned_by(picture, recipe);
    let is_across = recipe.turn % 180.0 != 0.0;
    let whole = if is_across {
        Size::from((size.height, size.width))
    } else {
        size
    };
    let shape = if recipe.shape == OTHER {
        &recipe.other_shape
    } else {
        &recipe.shape
    };
    let framed = ratio_of(shape).map_or(whole, |ratio| in_shape(whole, ratio, recipe.by));
    let is_cut = framed.width < whole.width || framed.height < whole.height;
    let part = scale_of(framed, recipe);

    let target = framed.scaled(part);
    let own = if is_cut { target } else { whole.scaled(part) };
    let cropped = if is_cut {
        cut(&turned, whole, framed, recipe.keep)
    } else {
        turned
    };
    let is_as_large = part.total_cmp(&1.0).is_eq();
    let before = if is_as_large {
        cropped
    } else {
        cropped.resize(own.width, own.height)
    };
    let is_on_ground = is_solid || own.width < target.width || own.height < target.height;
    let finished = |picture: Picture| {
        if is_on_ground {
            picture.on(target.width, target.height, &recipe.ground)
        } else {
            picture
        }
    };
    let after = touched_up(&before, recipe);
    Followed {
        before: finished(before),
        after: finished(after),
        size: target,
    }
}

fn turned_by(picture: &Picture, recipe: &Recipe) -> Picture {
    let quarters = glint_num::saturating_i32(recipe.turn / 90.0);
    let turned = if quarters == 0 {
        picture.clone()
    } else {
        picture.turn(quarters)
    };
    match recipe.flip {
        Flip::None => turned,
        Flip::Sideways => turned.flip(true),
        Flip::UpsideDown => turned.flip(false),
    }
}

/// The largest size of that shape within a picture, or the smallest one around it.
fn in_shape(Size { width, height }: Size, ratio: f64, by: Way) -> Size {
    let is_wider = width / height > ratio;
    let side = |side: f64| js::larger(1.0, js::round(side));
    if is_wider == (by == Way::Cut) {
        Size::from((side(height * ratio), height))
    } else {
        Size::from((width, side(width / ratio)))
    }
}

fn cut(picture: &Picture, whole: Size, left: Size, keep: Keep) -> Picture {
    let part = match keep {
        Keep::Start => 0.0,
        Keep::Middle => 0.5,
        Keep::End => 1.0,
    };
    let x = js::round((whole.width - left.width) * part);
    let y = js::round((whole.height - left.height) * part);
    picture.crop(x, y, left.width, left.height)
}

/// By what the sides of a picture are multiplied.
fn scale_of(own: Size, recipe: &Recipe) -> f64 {
    let side = match recipe.size {
        Measure::Same => return 1.0,
        Measure::Percent => return recipe.percent / 100.0,
        Measure::Longest => own.longest(),
        Measure::Width => own.width,
        Measure::Height => own.height,
    };
    let part = recipe.pixels / side;
    if recipe.enlarges { part } else { part.min(1.0) }
}

fn touched_up(picture: &Picture, recipe: &Recipe) -> Picture {
    let changes = [recipe.brightness, recipe.contrast, recipe.saturation];
    let is_adjusted = changes.iter().any(|change| *change != 0.0);
    let adjusted = if is_adjusted {
        picture.adjust(recipe.brightness, recipe.contrast, recipe.saturation)
    } else {
        picture.clone()
    };
    if recipe.sharpness > 0.0 {
        adjusted.sharpen(recipe.sharpness)
    } else {
        adjusted
    }
}
