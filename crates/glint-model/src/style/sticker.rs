//! What a person sticks on their window: a sign, an emoji, a few words or a drawing of their own, anywhere in it.

use super::{Ink, choice};
use crate::english;
use crate::num::{nearest_f32, saturating_i16, saturating_usize};
use crate::store::lenient_deserialize;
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
        /// It turns to one side and back round the point it hangs from ([`Sticker::pivot`]): a lantern, a sign.
        // For translators: how a sticker moves: to and fro, as a lantern that hangs from a hook.
        Swings "swings" english!("Swings"),
        /// It grows a little and comes back, as something that breathes.
        // For translators: how a sticker moves: it grows a little and shrinks again, as something asleep.
        Breathes "breathes" english!("Breathes"),
        /// Round and round, on a path a little wider than it is high.
        // For translators: how a sticker moves: round and round, as a moon.
        Orbits "orbits" english!("Circles"),
        /// Up and down and a little from side to side, as a boat on water.
        // For translators: how a sticker moves: gently up and down while it tilts, as a boat.
        Bobs "bobs" english!("Bobs"),
    } default Still
}

impl Moves {
    /// How long one step of it is, in milliseconds: as long as it can be without anybody seeing steps. None where it stays.
    #[must_use]
    pub const fn step(self) -> Option<u64> {
        match self {
            Self::Still => None,
            Self::Floats | Self::Breathes | Self::Bobs => Some(50),
            Self::Drifts | Self::Passes | Self::Swings | Self::Orbits => Some(40),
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
    /// How far it is turned beside how it stands, in degrees round the clock.
    pub turn: f32,
    /// How many times as large as it is: 1 where it is as it is.
    pub scale: f32,
}

choice! {
    /// The mode something is there in.
    ModeFilter {
        /// In the light and in the dark.
        Both "both" english!("Light and dark"),
        /// In the dark alone.
        Dark "dark" english!("Only in the dark"),
        /// In the light alone.
        Light "light" english!("Only in the light"),
    } default Both
}

impl ModeFilter {
    /// Whether it is there in the `dark`, or in the light.
    #[must_use]
    pub const fn fits(self, dark: bool) -> bool {
        match self {
            Self::Both => true,
            Self::Dark => dark,
            Self::Light => !dark,
        }
    }
}

/// How far a sticker goes with the files as they are scrolled, and with the pointer: what is nearer the eye goes farther.
/// Each is hundredths of the way, and less than nothing is the other way. Nothing moves where motion is not wanted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Parallax {
    /// With the files, across.
    #[serde(skip_serializing_if = "is_none")]
    pub scroll_x: i8,
    /// With the files, down.
    #[serde(skip_serializing_if = "is_none")]
    pub scroll_y: i8,
    /// With the pointer, across.
    #[serde(skip_serializing_if = "is_none")]
    pub pointer_x: i8,
    /// With the pointer, down.
    #[serde(skip_serializing_if = "is_none")]
    pub pointer_y: i8,
}

/// Whether `share` is none of the way.
#[expect(clippy::trivially_copy_pass_by_ref, reason = "what serde calls")]
const fn is_none(share: &i8) -> bool {
    *share == 0
}

/// Hundredths of the way, kept to all of it either way.
///
/// # Errors
/// Where `raw` is no whole number.
fn hundredths(raw: serde_json::Value) -> Result<i8, ()> {
    let share: i64 = serde_json::from_value(raw).map_err(|_| ())?;
    let share = share.clamp(-Parallax::ALL, Parallax::ALL);
    i8::try_from(share).map_err(|_| ())
}

lenient_deserialize!(Parallax {
    "scrollX" => scroll_x with hundredths,
    "scrollY" => scroll_y with hundredths,
    "pointerX" => pointer_x with hundredths,
    "pointerY" => pointer_y with hundredths,
});

impl Parallax {
    /// All of the way.
    const ALL: i64 = 100;

    /// Whether it goes with nothing.
    #[must_use]
    pub fn is_none(self) -> bool {
        self == Self::default()
    }

    /// How far it is beside its place, across and down, where the files are scrolled by `scroll` and the pointer is
    /// `pointer` from the middle of what it is on, all in pixels.
    #[must_use]
    pub fn shift(self, scroll: (f32, f32), pointer: (f32, f32)) -> (f32, f32) {
        let share = |part: i8| f32::from(part) / 100.;
        (
            -scroll.0 * share(self.scroll_x) + pointer.0 * share(self.pointer_x) * Self::POINTER,
            -scroll.1 * share(self.scroll_y) + pointer.1 * share(self.pointer_y) * Self::POINTER,
        )
    }

    /// How much of the pointer's way one goes that goes all of it: a nod, and no chase.
    const POINTER: f32 = 0.08;
}

/// The drawings a sticker shows one after another, after the one it shows first.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Frames(Arc<[Motif]>);

impl Default for Frames {
    fn default() -> Self {
        Self(Arc::from([]))
    }
}

impl std::ops::Deref for Frames {
    type Target = [Motif];

    fn deref(&self) -> &[Motif] {
        &self.0
    }
}

impl Frames {
    /// The most of them there are.
    pub const MOST: usize = 8;
}

impl FromIterator<Motif> for Frames {
    /// The first [`Self::MOST`] of them.
    fn from_iter<I: IntoIterator<Item = Motif>>(all: I) -> Self {
        Self(all.into_iter().take(Self::MOST).collect())
    }
}

/// Something stuck on the window.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is an option of its own in a theme's file"
)]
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
    /// What it shows after [`Self::draw`], one after another: a cat that blinks, a candle that flickers.
    pub frames: Frames,
    /// How many of those it shows in a second, up to [`Self::FASTEST`]. It stays what it is at none.
    pub fps: u8,
    /// Whether it goes back through them from the last, and not on from the first again.
    pub ping_pong: bool,
    /// The point of it that stays where it is while it swings.
    pub pivot: Spot,
    /// How fast it moves, [`Self::USUAL`] to begin with.
    pub speed: Percent,
    /// How far it moves, [`Self::USUAL`] to begin with.
    pub reach: Percent,
    /// How far it goes with the files and with the pointer.
    pub parallax: Parallax,
    /// The mode it is there in.
    pub mode: ModeFilter,
}

impl Sticker {
    /// The sizes one can have.
    pub const SIZES: std::ops::RangeInclusive<u16> = 8..=2400;
    /// How fast and how far one moves that doesn't say.
    pub const USUAL: Percent = Percent::new(50);
    /// The most drawings one shows in a second.
    pub const FASTEST: u8 = 24;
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
            frames: Frames::default(),
            fps: 0,
            ping_pong: false,
            pivot: Spot::Top,
            speed: Self::USUAL,
            reach: Self::USUAL,
            parallax: Parallax::default(),
            mode: ModeFilter::default(),
        }
    }

    /// What it shows once it has been there for `time` seconds.
    #[must_use]
    pub fn shown(&self, time: f32) -> &Motif {
        let many = self.frames.len() + 1;
        if self.fps == 0 || many == 1 {
            return &self.draw;
        }
        let step = saturating_usize((time.max(0.) * f32::from(self.fps)).floor());
        let nth = if self.ping_pong && many > 2 {
            let round = 2 * (many - 1);
            let at = step % round;
            if at < many { at } else { round - at }
        } else {
            step % many
        };
        let later = nth.checked_sub(1).and_then(|nth| self.frames.get(nth));
        later.unwrap_or(&self.draw)
    }

    /// How long it shows one drawing, in milliseconds. None where it shows one alone.
    #[must_use]
    pub fn frame_step(&self) -> Option<u64> {
        (self.fps > 0 && !self.frames.is_empty()).then(|| 1000 / u64::from(self.fps.min(Self::FASTEST)))
    }

    /// Whether it is there in the `dark`, or in the light.
    #[must_use]
    pub const fn is_in(&self, dark: bool) -> bool {
        self.mode.fits(dark)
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
        // As fast and as far as it says: once each, where it says nothing.
        let (pace, reach) = (
            self.speed.share() / Self::USUAL.share(),
            self.reach.share() / Self::USUAL.share(),
        );
        let time = time * pace;
        // From -1 to 1 and back, once in so many seconds. It begins at its place.
        let sway = |seconds: f32| (time / seconds * TAU).sin();
        let (size, one) = (f32::from(self.size), self.one_of_its_own());
        let still = Moved {
            across: 0.,
            down: 0.,
            seen: 1.,
            turn: 0.,
            scale: 1.,
        };
        match self.moves {
            Moves::Still => still,
            Moves::Floats => {
                let (far, seconds) = ((size * 0.035).clamp(3., 10.) * reach, 6. + 3. * one);
                Moved {
                    across: 0.4 * far * sway(seconds * 1.7),
                    down: -far * sway(seconds),
                    ..still
                }
            }
            Moves::Drifts => {
                let (far, seconds) = ((size * 0.14).clamp(10., 70.) * reach, 22. + 10. * one);
                Moved {
                    across: far * sway(seconds),
                    down: 0.1 * far * sway(seconds * 0.6),
                    ..still
                }
            }
            Moves::Glows => {
                let paler = 0.5 - 0.5 * (time / (3.6 + 2.4 * one) * TAU).cos();
                Moved {
                    seen: 1. - (0.6 * reach).min(1.) * paler,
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
            Moves::Swings => {
                let turn = 12. * reach * sway(4. + 2. * one);
                // The point it hangs from stays where it is, and so its middle goes round that.
                let (along, down) = self.pivot.at();
                let (to_x, to_y) = ((f32::from(along) / 2. - 0.5) * own, (f32::from(down) / 2. - 0.5) * size);
                let (rise, run) = turn.to_radians().sin_cos();
                Moved {
                    across: to_x - (to_x * run - to_y * rise),
                    down: to_y - (to_x * rise + to_y * run),
                    turn,
                    ..still
                }
            }
            Moves::Breathes => Moved {
                scale: 1. + 0.05 * reach * sway(5. + 2. * one),
                ..still
            },
            Moves::Orbits => {
                let (far, round) = ((size * 0.25).clamp(6., 120.) * reach, time / (14. + 6. * one) * TAU);
                Moved {
                    across: far * round.sin(),
                    down: 0.6 * far * (1. - round.cos()),
                    ..still
                }
            }
            Moves::Bobs => {
                let (far, seconds) = ((size * 0.03).clamp(2., 8.) * reach, 4. + 2. * one);
                Moved {
                    down: far * sway(seconds),
                    turn: 3. * reach * sway(seconds * 1.3),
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
            frames: {
                let frames = field::<Vec<serde_json::Value>>(value, "frames").unwrap_or_default();
                let frames = frames.iter().filter_map(|frame| Motif::parse(frame.as_str()?));
                frames.collect()
            },
            fps: field(value, "fps").map_or(0, |fps: u8| fps.min(Self::FASTEST)),
            ping_pong: field(value, "pingPong").unwrap_or_default(),
            pivot: field(value, "pivot").unwrap_or(usual.pivot),
            speed: field(value, "speed").unwrap_or(usual.speed),
            reach: field(value, "reach").unwrap_or(usual.reach),
            parallax: field(value, "parallax").unwrap_or_default(),
            mode: field(value, "mode").unwrap_or_default(),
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
        if !self.frames.is_empty() {
            out.serialize_entry("frames", &*self.frames)?;
        }
        if self.fps != usual.fps {
            out.serialize_entry("fps", &self.fps)?;
        }
        if self.ping_pong {
            out.serialize_entry("pingPong", &self.ping_pong)?;
        }
        if self.pivot != usual.pivot {
            out.serialize_entry("pivot", &self.pivot)?;
        }
        if self.speed != usual.speed {
            out.serialize_entry("speed", &self.speed)?;
        }
        if self.reach != usual.reach {
            out.serialize_entry("reach", &self.reach)?;
        }
        if !self.parallax.is_none() {
            out.serialize_entry("parallax", &self.parallax)?;
        }
        if self.mode != usual.mode {
            out.serialize_entry("mode", &self.mode)?;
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
    pub const MOST: usize = 64;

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
