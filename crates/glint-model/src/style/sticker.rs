//! What a person sticks on their window: a sign, an emoji, a few words or a drawing of their own, anywhere in it.

use super::{Ink, choice};
use crate::english;
use crate::num::{nearest_f32, saturating_i16};
use crate::wallpaper::Percent;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::f32::consts::TAU;
use std::sync::Arc;

/// The most characters of the words of one.
const LONGEST_WORDS: usize = 40;
/// The most characters of an emoji: a family of four, each with a color of skin, is eleven.
const LONGEST_EMOJI: usize = 12;
/// The most characters of the name of a sign or of a drawing.
const LONGEST_NAME: usize = 40;

/// Something small to be drawn: on a sticker, in place of Glint's own mark, or on every folder.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Motif {
    /// One of the signs Glint has, by its name: `cat`.
    Sign(Arc<str>),
    /// An emoji, as Windows draws it.
    Emoji(Arc<str>),
    /// One of the drawings that come with Glint, in the theme's colors: `art:lighthouse`.
    Art(Arc<str>),
    /// A few words, in the font of the folder's name: `words:Hello`.
    Words(Arc<str>),
    /// A drawing that comes with the theme, by its name there: `own:moon`.
    Own(Arc<str>),
}

impl Motif {
    /// What `text` names. `None` where it names nothing.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Some(name) = text.strip_prefix("own:") {
            return is_name(name).then(|| Self::Own(name.into()));
        }
        if let Some(name) = text.strip_prefix("art:") {
            return is_name(name).then(|| Self::Art(name.into()));
        }
        if let Some(words) = text.strip_prefix("words:") {
            let words = super::file::one_line(words, LONGEST_WORDS);
            return (!words.is_empty()).then(|| Self::Words(words.into()));
        }
        if is_name(text) {
            return Some(Self::Sign(text.into()));
        }
        is_emoji(text).then(|| Self::Emoji(text.into()))
    }

    /// It as [`Self::parse`] reads it.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Sign(text) | Self::Emoji(text) => text.to_string(),
            Self::Words(words) => format!("words:{words}"),
            Self::Own(name) => format!("own:{name}"),
            Self::Art(name) => format!("art:{name}"),
        }
    }
}

/// Whether `text` can be the name of a sign or of a drawing.
pub(super) fn is_name(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    text.len() <= LONGEST_NAME && text.starts_with(|c: char| c.is_ascii_lowercase()) && text.chars().all(plain)
}

/// Whether `text` is an emoji and nothing else: no letter of any language, and none of the characters that turn the text
/// around them.
fn is_emoji(text: &str) -> bool {
    /// What joins several into one, and what asks for the picture of a sign.
    const JOINS: [char; 3] = ['\u{200d}', '\u{fe0f}', '\u{20e3}'];
    let part = |c: char| {
        JOINS.contains(&c)
            || c.is_ascii_digit()
            || matches!(c, '\u{2190}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}' | '\u{e0020}'..='\u{e007f}' | '\u{3030}' | '\u{303d}' | '\u{3297}' | '\u{3299}' | '©' | '®')
    };
    let shown = |c: char| !JOINS.contains(&c) && !c.is_ascii_digit();
    let drawn = text.contains('\u{20e3}') || text.chars().any(shown);
    text.chars().count() <= LONGEST_EMOJI && drawn && text.chars().all(part)
}

impl Serialize for Motif {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Motif {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("no sign, emoji, art:, words: or own:"))
    }
}

choice! {
    /// How far to the front of the window a sticker is.
    StickOn {
        /// Behind everything, seen where the window is and through the sheet.
        Window "window" english!("Behind"),
        /// On the sheet, under the files. At its top that is where they and their head are: a preview beside them has the
        /// rest of it.
        Files "files" english!("Under the files"),
        /// On the head over the files, under what is written there. It is there as long as the head is more than a line.
        Head "head" english!("Folder header"),
        /// On the head too, and out over its top where it is higher than that: over the tabs and the title bar.
        Breakout "breakout" english!("Out of the header"),
        /// In the sidebar, under what is written there.
        Sidebar "sidebar" english!("Sidebar"),
        /// Over everything. The pointer goes through it.
        Top "top" english!("On top"),
    } default Files
}

choice! {
    /// The place in the window a sticker keeps to when the window gets another size.
    Spot {
        /// The top corner where reading starts.
        TopStart "top-start" english!("Top left"),
        /// The middle of the top.
        Top "top" english!("Top"),
        /// The top corner where reading ends.
        TopEnd "top-end" english!("Top right"),
        /// The middle of the side where reading starts.
        Start "start" english!("Left"),
        /// The middle.
        Middle "middle" english!("Middle"),
        /// The middle of the side where reading ends.
        End "end" english!("Right"),
        /// The bottom corner where reading starts.
        BottomStart "bottom-start" english!("Bottom left"),
        /// The middle of the foot.
        Bottom "bottom" english!("Bottom"),
        /// The bottom corner where reading ends.
        BottomEnd "bottom-end" english!("Bottom right"),
    } default BottomEnd
}

impl Spot {
    /// Where it is along the way reading goes and down: 0 at the start or the top, 1 in the middle, 2 at the end or the foot.
    #[must_use]
    pub const fn at(self) -> (u8, u8) {
        match self {
            Self::TopStart => (0, 0),
            Self::Top => (1, 0),
            Self::TopEnd => (2, 0),
            Self::Start => (0, 1),
            Self::Middle => (1, 1),
            Self::End => (2, 1),
            Self::BottomStart => (0, 2),
            Self::Bottom => (1, 2),
            Self::BottomEnd => (2, 2),
        }
    }

    /// The one that is there, as [`Self::at`] tells.
    #[must_use]
    pub fn of(at: (u8, u8)) -> Self {
        Self::ALL
            .iter()
            .copied()
            .find(|spot| spot.at() == at)
            .unwrap_or_default()
    }
}

choice! {
    /// How something that is stuck on the window moves: slowly, and only while its window is in front.
    Moves {
        /// It stays where it is.
        // For translators: how a sticker moves: it doesn't.
        Still "still" english!("Stays still"),
        /// Up and down, as in the air or on water.
        // For translators: how a sticker moves: gently up and down, as a balloon.
        Floats "floats" english!("Floats"),
        /// To one side and back: slower, and farther.
        // For translators: how a sticker moves: slowly to one side and back, as a leaf on water.
        Drifts "drifts" english!("Drifts"),
        /// It turns pale and comes back.
        // For translators: how a sticker moves: it stays where it is, turns pale and comes back, as embers do.
        Glows "glows" english!("Glows"),
        /// All the way across what it is on, to the side it looks to, and in again at the other: a cloud, a train.
        // For translators: how a sticker moves: across the whole window, as a cloud, and in again at the other side.
        Passes "passes" english!("Passes by"),
    } default Still
}

impl Moves {
    /// How long one step of it is, in milliseconds: as long as it can be without anybody seeing steps. None where it stays.
    #[must_use]
    pub const fn step(self) -> Option<u64> {
        match self {
            Self::Still => None,
            Self::Floats => Some(50),
            Self::Drifts | Self::Passes => Some(40),
            Self::Glows => Some(66),
        }
    }
}

/// Where something that moves is beside its place, and how much of it is seen there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moved {
    /// How far to the right, in pixels.
    pub across: f32,
    /// How far down, in pixels.
    pub down: f32,
    /// How much of its strength it has, 0 to 1.
    pub seen: f32,
}

/// Something stuck on the window.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sticker {
    /// What it shows.
    pub draw: Motif,
    /// How far to the front it is.
    pub on: StickOn,
    /// The place it keeps to.
    pub at: Spot,
    /// How far from there it is along the way reading goes, in pixels: into the window from a side, and toward the end from
    /// the middle. Less than nothing is over the edge.
    pub x: i16,
    /// How far from there it is up or down: into the window from the top or the foot, and down from the middle.
    pub y: i16,
    /// How high it is, in pixels.
    pub size: u16,
    /// How far it is turned, in degrees round the clock.
    pub turn: i16,
    /// Whether it looks the other way than it was drawn.
    pub flip: bool,
    /// What a sign and words are drawn in.
    pub ink: Ink,
    /// How plain it is.
    pub strength: Percent,
    /// How it moves.
    pub moves: Moves,
    /// Whether it can look the other way where the window is mirrored. What has letters in it can't.
    pub mirrors: bool,
    /// How wide what it is on has to be for it to be there, in pixels. It is there everywhere at nothing.
    pub room: u16,
    /// Whether nothing lies over it in the sidebar: what is written there begins under one that keeps to the top, and ends
    /// over one at the foot.
    pub keeps_clear: bool,
}

impl Sticker {
    /// The sizes one can have.
    pub const SIZES: std::ops::RangeInclusive<u16> = 12..=1000;
    /// How high one is that doesn't say.
    pub const USUAL_SIZE: u16 = 120;
    /// How far from its place one can be.
    const FAR: i16 = 4000;
    /// The most room one can ask for.
    const ROOMIEST: u16 = 4000;
    /// How much of the sidebar's height is kept clear for one at the most: it isn't there where it would need more.
    const MOST_CLEAR: f32 = 0.34;

    /// `draw` on the files' sheet, in its lower corner.
    #[must_use]
    pub fn new(draw: Motif) -> Self {
        Self {
            draw,
            on: StickOn::default(),
            at: Spot::default(),
            x: 24,
            y: 24,
            size: Self::USUAL_SIZE,
            turn: 0,
            flip: false,
            ink: Ink::default(),
            strength: Percent::ALL,
            moves: Moves::default(),
            mirrors: true,
            room: 0,
            keeps_clear: false,
        }
    }

    /// Whether it is drawn with those on `part` of the window. One that goes out of a head is on that as well.
    #[must_use]
    pub fn is_on(&self, part: StickOn) -> bool {
        self.on == part || self.on == StickOn::Breakout && part == StickOn::Head
    }

    /// Where it is in a room of `room`, wide and high, when it takes up `own` of it: how far its box begins from the side where
    /// reading starts, and from the top.
    #[must_use]
    pub fn place(&self, room: (f32, f32), own: (f32, f32)) -> (f32, f32) {
        let along = |part: u8, off: i16, room: f32, own: f32| match part {
            0 => f32::from(off),
            1 => (room - own) / 2. + f32::from(off),
            _ => room - own - f32::from(off),
        };
        let (across, down) = self.at.at();
        (along(across, self.x, room.0, own.0), along(down, self.y, room.1, own.1))
    }

    /// Puts it where its box begins `at` from the side where reading starts and from the top, as [`Self::place`] says it: at
    /// the spot nearest to it there, so that it stays where it looks to be when the window gets another size.
    pub fn put(&mut self, at: (f32, f32), room: (f32, f32), own: (f32, f32)) {
        let part = |at: f32, room: f32, own: f32| {
            let middle = at + own / 2.;
            if middle < room / 3. {
                0_u8
            } else if middle <= room * 2. / 3. {
                1
            } else {
                2
            }
        };
        let off = |part: u8, at: f32, room: f32, own: f32| {
            let off = match part {
                0 => at,
                1 => at - (room - own) / 2.,
                _ => room - own - at,
            };
            saturating_i16(off.round()).clamp(-Self::FAR, Self::FAR)
        };
        let (across, down) = (part(at.0, room.0, own.0), part(at.1, room.1, own.1));
        self.at = Spot::of((across, down));
        self.x = off(across, at.0, room.0, own.0);
        self.y = off(down, at.1, room.1, own.1);
    }

    /// Whether it is there in a room of `room`, wide and high, when its box is so `tall`.
    #[must_use]
    pub fn has_room(&self, room: (f32, f32), tall: f32) -> bool {
        let is_low = || self.kept(tall).is_some_and(|(_, far)| far > room.1 * Self::MOST_CLEAR);
        room.0 >= f32::from(self.room) && !is_low()
    }

    /// Whether it can have something of the sidebar for itself: there, at its top or at its foot.
    #[must_use]
    pub fn can_keep_clear(&self) -> bool {
        self.on == StickOn::Sidebar && self.at.at().1 != 1
    }

    /// How far into the sidebar nothing else is, for a box so `tall`: from its foot, or else from its top. `None` where it
    /// keeps nothing for itself.
    fn kept(&self, tall: f32) -> Option<(bool, f32)> {
        let far = (f32::from(self.y) + tall).max(0.);
        (self.keeps_clear && self.can_keep_clear()).then(|| (self.at.at().1 == 2, far))
    }

    /// Where it is once it has moved for `time` seconds, beside its place. That begins `from_left` in a room so `wide`, and
    /// it takes up `own` of the width.
    #[must_use]
    pub fn moved(&self, time: f32, from_left: f32, wide: f32, own: f32) -> Moved {
        // From -1 to 1 and back, once in so many seconds. It begins at its place.
        let sway = |seconds: f32| (time / seconds * TAU).sin();
        let (size, one) = (f32::from(self.size), self.one_of_its_own());
        let still = Moved {
            across: 0.,
            down: 0.,
            seen: 1.,
        };
        match self.moves {
            Moves::Still => still,
            Moves::Floats => {
                let (far, seconds) = ((size * 0.035).clamp(3., 10.), 6. + 3. * one);
                Moved {
                    across: 0.4 * far * sway(seconds * 1.7),
                    down: -far * sway(seconds),
                    ..still
                }
            }
            Moves::Drifts => {
                let (far, seconds) = ((size * 0.14).clamp(10., 70.), 22. + 10. * one);
                Moved {
                    across: far * sway(seconds),
                    down: 0.1 * far * sway(seconds * 0.6),
                    ..still
                }
            }
            Moves::Glows => {
                let paler = 0.5 - 0.5 * (time / (3.6 + 2.4 * one) * TAU).cos();
                Moved {
                    seen: 1. - 0.6 * paler,
                    ..still
                }
            }
            // What is larger is nearer, and so it is faster.
            Moves::Passes => {
                let gone = time * (5. + size * 0.04) * if self.flip { -1. } else { 1. };
                let way = (wide + own).max(1.);
                Moved {
                    across: (from_left + own + gone).rem_euclid(way) - own - from_left,
                    ..still
                }
            }
        }
    }

    /// From 0 to 1, and other for each drawing and size: two that move in the same way are soon apart. One that is there on two
    /// layers, to go from one out into the other, moves as one.
    fn one_of_its_own(&self) -> f32 {
        let (Motif::Sign(of) | Motif::Emoji(of) | Motif::Art(of) | Motif::Words(of) | Motif::Own(of)) = &self.draw;
        let mix = |mixed: u32, byte: u8| (mixed * 31 + u32::from(byte)) % 9973;
        nearest_f32(of.bytes().fold(u32::from(self.size), mix) % 100) / 100.
    }

    /// The sticker `value` is. `None` where it says nothing that can be drawn.
    fn read(value: &serde_json::Value) -> Option<Self> {
        /// The option called `key`, where it is there and reads.
        fn field<T: serde::de::DeserializeOwned>(value: &serde_json::Value, key: &str) -> Option<T> {
            value.get(key).and_then(|field| T::deserialize(field).ok())
        }
        let usual = Self::new(field(value, "draw")?);
        let far = |key: &str, usual: i16| field(value, key).map_or(usual, |far: i16| far.clamp(-Self::FAR, Self::FAR));
        Some(Self {
            on: field(value, "on").unwrap_or_default(),
            at: field(value, "at").unwrap_or_default(),
            x: far("x", usual.x),
            y: far("y", usual.y),
            size: field(value, "size").map_or(usual.size, |size: u16| {
                size.clamp(*Self::SIZES.start(), *Self::SIZES.end())
            }),
            turn: field(value, "turn").map_or(0, |turn: i16| turn % 360),
            flip: field(value, "flip").unwrap_or_default(),
            ink: field(value, "color").unwrap_or_default(),
            strength: field(value, "strength").unwrap_or(usual.strength),
            moves: field(value, "moves").unwrap_or_default(),
            mirrors: field(value, "mirrors").unwrap_or(usual.mirrors),
            room: field(value, "room").map_or(usual.room, |room: u16| room.min(Self::ROOMIEST)),
            keeps_clear: field(value, "keepsClear").unwrap_or_default(),
            ..usual
        })
    }
}

/// How much of a sidebar's top and of its foot is kept clear for those of `all` that nothing is to lie over. It is a room of
/// `room`, wide and high, where each has a box as `tall` as that says.
#[must_use]
pub fn kept_clear(all: &[Sticker], room: (f32, f32), tall: impl Fn(&Sticker) -> f32) -> (f32, f32) {
    let kept = all.iter().filter_map(|sticker| {
        let tall = tall(sticker);
        sticker.kept(tall).filter(|_| sticker.has_room(room, tall))
    });
    kept.fold((0., 0.), |(top, foot), (is_at_foot, far)| {
        if is_at_foot {
            (top, far.max(foot))
        } else {
            (far.max(top), foot)
        }
    })
}

impl Serialize for Sticker {
    /// What it shows and where, and of the rest what it says otherwise than one that doesn't say.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let usual = Self::new(self.draw.clone());
        let mut out = serializer.serialize_map(None)?;
        out.serialize_entry("draw", &self.draw)?;
        out.serialize_entry("at", &self.at)?;
        out.serialize_entry("x", &self.x)?;
        out.serialize_entry("y", &self.y)?;
        out.serialize_entry("size", &self.size)?;
        if self.on != usual.on {
            out.serialize_entry("on", &self.on)?;
        }
        if self.turn != usual.turn {
            out.serialize_entry("turn", &self.turn)?;
        }
        if self.flip {
            out.serialize_entry("flip", &self.flip)?;
        }
        if self.ink != usual.ink {
            out.serialize_entry("color", &self.ink)?;
        }
        if self.strength != usual.strength {
            out.serialize_entry("strength", &self.strength)?;
        }
        if self.moves != usual.moves {
            out.serialize_entry("moves", &self.moves)?;
        }
        if self.mirrors != usual.mirrors {
            out.serialize_entry("mirrors", &self.mirrors)?;
        }
        if self.room != usual.room {
            out.serialize_entry("room", &self.room)?;
        }
        if self.keeps_clear {
            out.serialize_entry("keepsClear", &self.keeps_clear)?;
        }
        out.end()
    }
}

/// The stickers of a window, from the back to the front.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Stickers(Arc<[Sticker]>);

impl Default for Stickers {
    fn default() -> Self {
        Self(Arc::from([]))
    }
}

impl std::ops::Deref for Stickers {
    type Target = [Sticker];

    fn deref(&self) -> &[Sticker] {
        &self.0
    }
}

impl Stickers {
    /// The most of them there are.
    pub const MOST: usize = 24;

    /// These with `change` made to them.
    #[must_use]
    pub fn with(&self, change: impl FnOnce(&mut Vec<Sticker>)) -> Self {
        let mut all = self.0.to_vec();
        change(&mut all);
        all.into_iter().collect()
    }
}

impl FromIterator<Sticker> for Stickers {
    fn from_iter<I: IntoIterator<Item = Sticker>>(all: I) -> Self {
        Self(all.into_iter().take(Self::MOST).collect())
    }
}

impl Serialize for Stickers {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for Stickers {
    /// Those that can be drawn: one that a newer Glint has is passed over.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let all = Vec::<serde_json::Value>::deserialize(deserializer)?;
        Ok(all.iter().filter_map(Sticker::read).collect())
    }
}
