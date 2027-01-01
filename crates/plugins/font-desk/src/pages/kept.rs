//! How the person has set the preview of a font. It stays so for the next font, and for the next time.

use glint_plugin::fault::Done;
use glint_plugin::now::{self, even_so};
use glint_plugin::{js, run, store};
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

/// What it is kept as.
const KEY: &str = "preview";

/// After how many milliseconds a change is written. Somebody who moves a slider makes many.
const RESTS: f64 = 400.0;

/// The most of a text that is kept.
const LONGEST: usize = 2_000;

/// Names each of some things by a word that is kept, and that Glint knows it by on a page.
macro_rules! named {
    ($(#[$about:meta])* $name:ident { $($(#[$each:meta])* $one:ident = $id:literal),+ $(,)? }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$each])* $one),+
        }

        impl $name {
            /// All of them.
            pub const ALL: &'static [Self] = &[$(Self::$one),+];

            /// The one that is called so.
            #[must_use]
            pub fn called(id: &str) -> Option<Self> {
                match id {
                    $($id => Some(Self::$one),)+
                    _ => None,
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(match self {
                    $(Self::$one => $id),+
                })
            }
        }
    };
}

named! {
    /// The parts of the preview.
    Tab {
        /// A text in the font.
        Specimen = "specimen",
        /// Its glyphs.
        Glyphs = "glyphs",
        /// What it says of itself.
        Details = "details",
        /// The CSS that brings it into a web page.
        Css = "css",
    }
}

named! {
    /// Texts that a font is tried with.
    Preset {
        /// A sentence with all letters.
        Pangram = "pangram",
        /// The letters and the digits.
        Alphabet = "alphabet",
        /// A line of code.
        Code = "code",
        /// Numbers and prices.
        Numbers = "numbers",
        /// Arabic.
        Arabic = "arabic",
        /// Russian.
        Cyrillic = "cyrillic",
        /// Greek.
        Greek = "greek",
        /// Hebrew.
        Hebrew = "hebrew",
    }
}

named! {
    /// Characters that stand together in Unicode.
    Block {
        /// A to Z.
        Basic = "basic",
        /// Digits and the signs of a sentence.
        Signs = "punct",
        /// Latin letters with marks.
        LatinExtended = "latin-ext",
        /// Arrows and signs of mathematics.
        Symbols = "symbols",
        /// Greek.
        Greek = "greek",
        /// Cyrillic.
        Cyrillic = "cyrillic",
        /// Arabic.
        Arabic = "arabic",
        /// Hebrew.
        Hebrew = "hebrew",
        /// All that the font has.
        All = "all",
    }
}

/// The text that the person wants to see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sample {
    /// One of those that are there.
    Preset(Preset),
    /// One of their own.
    Own(String),
}

/// How the preview is set.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// The part that is open.
    pub tab: Tab,
    /// The text, if the person has chosen one. Without that it goes with the font.
    pub sample: Option<Sample>,
    /// How large it is, in pixels.
    pub size: f64,
    /// How much more room there is between its letters.
    pub tracking: f64,
    /// Whether it is shown in several sizes.
    pub is_waterfall: bool,
    /// Whether lines say how high the letters are.
    pub has_guides: bool,
    /// Whether the paper is light.
    pub is_light: bool,
    /// Which glyphs are shown, if the person has chosen them.
    pub block: Option<Block>,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            tab: Tab::Specimen,
            sample: None,
            size: 44.0,
            tracking: 0.0,
            is_waterfall: false,
            has_guides: true,
            is_light: false,
            block: None,
        }
    }
}

impl Kept {
    /// What was kept as `json`. What isn't there, or is something else, is as it is at first.
    fn read(json: &Json) -> Self {
        let first = Self::default();
        let text = |key: &str| json.get(key).and_then(Json::as_str);
        let number = |key: &str, least: f64, most: f64, first: f64| {
            let number = json.get(key).and_then(Json::as_f64);
            number.map_or(first, |number| number.clamp(least, most))
        };
        let flag = |key: &str, first: bool| json.get(key).and_then(Json::as_bool).unwrap_or(first);
        let preset = text("preset").and_then(Preset::called).map(Sample::Preset);
        Self {
            tab: text("tab").and_then(Tab::called).unwrap_or(first.tab),
            sample: text("text").map(|text| Sample::Own(text.to_owned())).or(preset),
            size: number("size", 18.0, 88.0, first.size),
            tracking: number("tracking", -40.0, 160.0, first.tracking),
            is_waterfall: flag("waterfall", first.is_waterfall),
            has_guides: flag("guides", first.has_guides),
            is_light: flag("light", first.is_light),
            block: text("block").and_then(Block::called),
        }
    }

    fn written(&self) -> Json {
        let (preset, text) = match &self.sample {
            Some(Sample::Preset(preset)) => (Some(preset.to_string()), None),
            Some(Sample::Own(text)) => (None, Some(js::first(text, LONGEST))),
            None => (None, None),
        };
        json!({
            "tab": self.tab.to_string(),
            "preset": preset,
            "text": text,
            "size": self.size,
            "tracking": self.tracking,
            "waterfall": self.is_waterfall,
            "guides": self.has_guides,
            "light": self.is_light,
            "block": self.block.map(|block| block.to_string()),
        })
    }
}

/// Keeps how the preview is set.
#[derive(Debug, Default)]
pub struct Keeps {
    /// How it is, once that was read.
    kept: RefCell<Option<Kept>>,
    is_written: Cell<bool>,
}

impl Keeps {
    /// How the preview is set.
    pub async fn get(&self) -> Done<Kept> {
        if let Some(kept) = &*self.kept.borrow() {
            return Ok(kept.clone());
        }
        let read = Kept::read(&store::get(KEY).await?);
        Ok(self.kept.borrow_mut().get_or_insert(read).clone())
    }

    /// The preview is set so from now on.
    pub fn set(self: &Rc<Self>, kept: Kept) {
        if self.kept.borrow().as_ref() == Some(&kept) {
            return;
        }
        *self.kept.borrow_mut() = Some(kept);
        if self.is_written.replace(true) {
            return;
        }
        let keeps = Rc::clone(self);
        // Also when the preview is closed meanwhile: the next font is to be shown so.
        now::goes_on(even_so(async move {
            run::sleep(RESTS).await;
            keeps.is_written.set(false);
            let written = keeps.kept.borrow().as_ref().map(Kept::written);
            store::set(KEY, &written.unwrap_or_default()).await
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_comes_back_and_what_is_broken_is_as_at_first() {
        for sample in [
            None,
            Some(Sample::Preset(Preset::Greek)),
            Some(Sample::Own("Hé".into())),
        ] {
            let kept = Kept {
                tab: Tab::Glyphs,
                sample,
                size: 60.0,
                tracking: -20.0,
                is_waterfall: true,
                has_guides: false,
                is_light: true,
                block: Some(Block::LatinExtended),
            };
            assert_eq!(Kept::read(&kept.written()), kept);
        }
        assert_eq!(Kept::read(&Json::Null), Kept::default());
        let broken = json!({"tab": "gone", "size": 9_000, "guides": "no", "preset": 3, "block": ""});
        assert_eq!(
            Kept::read(&broken),
            Kept {
                size: 88.0,
                ..Kept::default()
            }
        );
        for block in Block::ALL {
            assert_eq!(Block::called(&block.to_string()), Some(*block));
        }
    }
}
