//! The picture behind the window: what the settings keep of it, and its arithmetic, which needs no window.
//!
//! [`WallpaperSettings`] is saved as one object of the settings, `wallpaper`. A picture is laid into the window as
//! its [`Placing`] says, [`turn`] says which of several shows now, and a [`Look`] is what is done to it: how much of
//! it shows, what lies over it, and how much of the chrome's color it takes for text on it to stay readable
//! ([`Look::dim_over`]).

use crate::english;
use crate::num::{nearest_f32, nearest_f64, usize_from_u64};
use crate::store::{PathsOut, lenient_deserialize, read_paths};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Path, PathBuf};

/// The extensions of the files a folder's pictures are told by. The first ones are read here, animations as such;
/// the last six come from Windows' own picture of them, which needs its codec for each but the AVIF.
pub const KINDS: &[&str] = &[
    "png", "apng", "jpg", "jpeg", "jpe", "jfif", "gif", "webp", "bmp", "dib", "tif", "tiff", "ico", "ppm", "pgm",
    "pbm", "pnm", "svg", "svgz", "avif", "heic", "heif", "jxl", "jxr", "psd",
];

/// The most pictures taken from the files and folders chosen: a folder of a hundred thousand is cut short.
pub const MOST_PICTURES: usize = 5000;

/// The most files and folders that are chosen one by one: more pictures than that are a folder's.
pub const MOST_CHOSEN: usize = 200;

/// Whether a file of this name is a picture, by its extension.
#[must_use]
pub fn is_picture(name: &Path) -> bool {
    name.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| KINDS.iter().any(|kind| kind.eq_ignore_ascii_case(ext)))
}

/// A share of the whole, from 0 to 100. A larger number, which only an edited file has, is 100.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "u8", into = "u8")]
pub struct Percent(u8);

impl Percent {
    /// Nothing of it.
    pub const NONE: Self = Self(0);
    /// All of it.
    pub const ALL: Self = Self(100);

    /// `percent` of the whole, and no more than all of it.
    #[must_use]
    pub const fn new(percent: u8) -> Self {
        Self(if percent > 100 { 100 } else { percent })
    }

    /// The share in percent.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }

    /// The share from 0 to 1.
    #[must_use]
    pub fn share(self) -> f32 {
        f32::from(self.0) / 100.
    }

    /// Whether it is nothing.
    #[must_use]
    pub const fn is_none(self) -> bool {
        self.0 == 0
    }
}

impl From<u8> for Percent {
    fn from(percent: u8) -> Self {
        Self::new(percent)
    }
}

impl From<Percent> for u8 {
    fn from(percent: Percent) -> Self {
        percent.0
    }
}

/// How a picture is laid into the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Placing {
    /// As large as it takes to cover the window, the rest of it cut off.
    #[default]
    Fill,
    /// As large as the window lets all of it show.
    Fit,
    /// As wide and as tall as the window, whatever its own shape.
    Stretch,
    /// At its own size in the middle, and smaller in a window it doesn't fit in.
    Center,
    /// At its own size, again and again.
    Tile,
}

impl Placing {
    /// Every placing, in the order Settings offers them.
    pub const ALL: [Self; 5] = [Self::Fill, Self::Fit, Self::Stretch, Self::Center, Self::Tile];

    /// Its name in English, translated where it is shown.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fill => english!("Fill"),
            Self::Fit => english!("Fit"),
            Self::Stretch => english!("Stretch"),
            Self::Center => english!("Center"),
            Self::Tile => english!("Tile"),
        }
    }

    /// The size a picture of `own` pixels is drawn at in a room of `room` pixels, width and height. Nothing has no
    /// size.
    #[must_use]
    pub fn drawn(self, own: (f32, f32), room: (f32, f32)) -> (f32, f32) {
        let ((wide, tall), (across, down)) = (own, room);
        if !(wide > 0. && tall > 0. && across > 0. && down > 0.) {
            return (0., 0.);
        }
        let (by_width, by_height) = (across / wide, down / tall);
        let times = match self {
            Self::Fill => by_width.max(by_height),
            Self::Fit => by_width.min(by_height),
            Self::Stretch => return room,
            Self::Center | Self::Tile => by_width.min(by_height).min(1.),
        };
        (wide * times, tall * times)
    }

    /// Where a picture drawn at `drawn` starts in `room`, from its left and its top: in the middle (before the room
    /// when it is larger), and the first of the tiles in the corner.
    #[must_use]
    pub fn starts(self, drawn: (f32, f32), room: (f32, f32)) -> (f32, f32) {
        if self == Self::Tile {
            return (0., 0.);
        }
        ((room.0 - drawn.0) / 2., (room.1 - drawn.1) / 2.)
    }
}

/// What is drawn over the picture, again and again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Texture {
    /// Nothing.
    #[default]
    None,
    /// The lines of an old screen.
    Scanlines,
    /// The dots of a print.
    Dots,
    /// The squares of a drawing board.
    Grid,
    /// The threads of cloth.
    Linen,
    /// The fibers of paper.
    Paper,
}

impl Texture {
    /// Every texture, in the order Settings offers them.
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Scanlines,
        Self::Dots,
        Self::Grid,
        Self::Linen,
        Self::Paper,
    ];

    /// Its name in English, translated where it is shown.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => english!("No texture"),
            Self::Scanlines => english!("Scanlines"),
            Self::Dots => english!("Dots"),
            Self::Grid => english!("Grid"),
            Self::Linen => english!("Linen"),
            Self::Paper => english!("Paper"),
        }
    }
}

/// How often the picture changes when there are several: every so many minutes, or only when asked (0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Every(u32);

impl Every {
    /// Only when asked.
    pub const NEVER: Self = Self(0);
    /// What Settings offers, in minutes.
    pub const OFFERED: [Self; 8] = [
        Self(1),
        Self(5),
        Self(15),
        Self(30),
        Self(60),
        Self(180),
        Self(1440),
        Self::NEVER,
    ];

    /// Every so many minutes.
    #[must_use]
    pub const fn minutes(minutes: u32) -> Self {
        Self(minutes)
    }

    /// How many minutes a picture stays, or 0 for until asked.
    #[must_use]
    pub const fn in_minutes(self) -> u32 {
        self.0
    }

    /// How many seconds a picture stays. `None`: until asked.
    #[must_use]
    pub fn seconds(self) -> Option<u64> {
        (self.0 > 0).then(|| u64::from(self.0) * 60)
    }
}

impl Default for Every {
    fn default() -> Self {
        Self(30)
    }
}

/// What is done to the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    /// How much of the picture shows: less of it lets the window's own background through.
    pub opacity: Percent,
    /// How much of the chrome's color lies over it.
    pub dim: Percent,
    /// A picture too bright for a dark window, or too dark for a light one, is dimmed as much as it needs.
    pub readable: bool,
    /// How blurred it is.
    pub blur: Percent,
    /// It is drawn without its colors.
    pub gray: bool,
    /// How much of the accent color lies over it.
    pub tint: Percent,
    /// How much its edges fade into the chrome's color.
    pub vignette: Percent,
    /// How much film grain lies over it.
    pub grain: Percent,
    /// What is drawn over it.
    pub texture: Texture,
    /// How strongly.
    pub texture_strength: Percent,
    /// Under the panes the picture is blurred, as behind frosted glass.
    pub frost: bool,
    /// How much of the picture the panes cover with their own color.
    pub cover: Percent,
}

impl Default for Look {
    fn default() -> Self {
        Preset::Glass.look()
    }
}

/// How bright a picture is, from 0 (black) to 1 (white).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    /// The mean of its pixels.
    pub light: f32,
    /// How light its lightest parts are: nine tenths of it are no lighter.
    pub lightest: f32,
    /// How light its darkest parts are: nine tenths of it are no darker.
    pub darkest: f32,
}

impl Tone {
    /// The tone of pixels given as blue, green, red and how opaque, a byte each. A pixel counts for as much as it is
    /// opaque. `None` when nothing of them shows.
    #[must_use]
    pub fn of_bgra(pixels: &[u8]) -> Option<Self> {
        // How much of the picture is at each of 256 steps from black to white.
        let mut steps = [0_f64; 256];
        for [blue, green, red, opaque] in pixels.as_chunks::<4>().0 {
            // Rec. 601 luma of the gamma-coded values, which is how bright the eye takes them to be.
            let luma = (u32::from(*red) * 299 + u32::from(*green) * 587 + u32::from(*blue) * 114 + 500) / 1000;
            if let Some(step) = steps.get_mut(usize_from_u64(luma.into())) {
                *step += f64::from(*opaque) / 255.;
            }
        }
        let all: f64 = steps.iter().sum();
        if all <= 0. {
            return None;
        }
        let light = |step: usize| nearest_f32(step) / 255.;
        let sum: f64 = steps
            .iter()
            .enumerate()
            .map(|(step, part)| nearest_f64(step) * part)
            .sum();
        // The step that `share` of the picture is no lighter than.
        let reached = |share: f64| {
            let mut so_far = 0.;
            let step = steps.iter().position(|part| {
                so_far += part;
                so_far >= all * share
            });
            light(step.unwrap_or(255))
        };
        Some(Self {
            light: nearest_f32(sum / all / 255.),
            lightest: reached(0.9),
            darkest: reached(0.1),
        })
    }
}

/// How light the chrome is in the dark and in the light theme (`Tokens::chrome`).
const CHROME: (f32, f32) = (0.075, 0.956);
/// The lightest a dark window's chrome may get under its text, and the darkest a light window's.
const READABLE: (f32, f32) = (0.28, 0.8);

impl Look {
    /// How much of the chrome's color lies over a picture of this `tone` (0 to 1) in a dark or a light window: what
    /// was chosen, and at least what the picture needs while text is to stay readable on it.
    ///
    /// Text has the hardest time on a picture's lightest parts in a dark window, and on its darkest in a light one.
    /// Those, as much as the picture shows, are brought to where the window's text reads well. A tenth of the
    /// picture may be past them: a sun in a dark sky doesn't dim the sky.
    #[must_use]
    pub fn dim_over(&self, tone: Option<Tone>, dark: bool) -> f32 {
        let chosen = self.dim.share();
        let Some(tone) = tone.filter(|_| self.readable) else {
            return chosen;
        };
        let (chrome, limit) = if dark {
            (CHROME.0, READABLE.0)
        } else {
            (CHROME.1, READABLE.1)
        };
        let hardest = if dark { tone.lightest } else { tone.darkest };
        // The picture at its opacity over the chrome's color.
        let under = chrome + (hardest.clamp(0., 1.) - chrome) * self.opacity.share();
        let past = if dark { under - limit } else { limit - under };
        if past <= 0. {
            return chosen;
        }
        chosen.max((past / (under - chrome).abs()).clamp(0., 1.))
    }
}

/// A look with a name: one press sets all of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// The picture as it is, a little dimmed, frosted under the panes.
    Glass,
    /// All of it behind frosted glass.
    Frosted,
    /// A dark room: faded edges and film grain.
    Cinema,
    /// Black and white, with grain.
    Noir,
    /// Washed in the accent color, behind the lines of an old screen.
    Neon,
    /// A hologram: no colors but the accent's, under a grid.
    Hologram,
}

impl Preset {
    /// Every preset, in the order Settings offers them.
    pub const ALL: [Self; 6] = [
        Self::Glass,
        Self::Frosted,
        Self::Cinema,
        Self::Noir,
        Self::Neon,
        Self::Hologram,
    ];

    /// Its name in English, translated where it is shown.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Glass => english!("Glass"),
            Self::Frosted => english!("Frosted"),
            Self::Cinema => english!("Cinema"),
            Self::Noir => english!("Noir"),
            Self::Neon => english!("Neon"),
            Self::Hologram => english!("Hologram"),
        }
    }

    /// The look it sets.
    #[must_use]
    pub const fn look(self) -> Look {
        let glass = Look {
            opacity: Percent::ALL,
            dim: Percent(20),
            readable: true,
            blur: Percent::NONE,
            gray: false,
            tint: Percent::NONE,
            vignette: Percent::NONE,
            grain: Percent::NONE,
            texture: Texture::None,
            texture_strength: Percent(40),
            frost: true,
            cover: Percent(70),
        };
        match self {
            Self::Glass => glass,
            Self::Frosted => Look {
                dim: Percent(15),
                blur: Percent(45),
                grain: Percent(12),
                cover: Percent(55),
                ..glass
            },
            Self::Cinema => Look {
                dim: Percent(30),
                vignette: Percent(60),
                grain: Percent(18),
                ..glass
            },
            Self::Noir => Look {
                dim: Percent(25),
                gray: true,
                vignette: Percent(45),
                grain: Percent(28),
                ..glass
            },
            Self::Neon => Look {
                dim: Percent(25),
                tint: Percent(35),
                vignette: Percent(35),
                texture: Texture::Scanlines,
                texture_strength: Percent(35),
                ..glass
            },
            Self::Hologram => Look {
                dim: Percent(30),
                gray: true,
                tint: Percent(60),
                texture: Texture::Grid,
                texture_strength: Percent(45),
                ..glass
            },
        }
    }

    /// The preset that sets exactly this look, if one does.
    #[must_use]
    pub fn of(look: &Look) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.look() == *look)
    }
}

/// The picture behind the window, as the settings keep it. Saved as one object, `wallpaper`, and only once something
/// differs from the default, so a file from before it stays as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WallpaperSettings {
    /// Whether a picture shows at all, off until chosen.
    pub on: bool,
    /// The pictures, and the folders whose pictures are taken. Of several, one shows at a time.
    #[serde(serialize_with = "write_paths")]
    pub pictures: Vec<PathBuf>,
    /// How long each of several stays.
    pub every: Every,
    /// Several come in an order that is new each round.
    pub shuffle: bool,
    /// How a picture is laid into the window.
    pub placing: Placing,
    /// An animated picture plays, on by default. Off, its first frame shows.
    pub animate: bool,
    /// What is done to the picture.
    #[serde(flatten)]
    pub look: Look,
}

impl Default for WallpaperSettings {
    fn default() -> Self {
        Self {
            on: false,
            pictures: Vec::new(),
            every: Every::default(),
            shuffle: false,
            placing: Placing::default(),
            animate: true,
            look: Look::default(),
        }
    }
}

impl WallpaperSettings {
    /// Whether a picture is to show: it is on, and there is something to take one from.
    #[must_use]
    pub fn shows(&self) -> bool {
        self.on && !self.pictures.is_empty()
    }

    /// How much of the picture the panes cover, while one is to show.
    #[must_use]
    pub fn cover(&self) -> Option<Percent> {
        self.shows().then_some(self.look.cover)
    }
}

/// Writes the pictures' paths as the settings' other paths are written.
///
/// # Errors
///
/// When the serializer fails.
fn write_paths<S: serde::Serializer>(paths: &[PathBuf], serializer: S) -> Result<S::Ok, S::Error> {
    PathsOut(paths).serialize(serializer)
}

lenient_deserialize!(WallpaperSettings {
    "on" => on,
    "pictures" => pictures with read_paths,
    "every" => every,
    "shuffle" => shuffle,
    "placing" => placing,
    "animate" => animate,
    "opacity" => look.opacity,
    "dim" => look.dim,
    "readable" => look.readable,
    "blur" => look.blur,
    "gray" => look.gray,
    "tint" => look.tint,
    "vignette" => look.vignette,
    "grain" => look.grain,
    "texture" => look.texture,
    "textureStrength" => look.texture_strength,
    "frost" => look.frost,
    "cover" => look.cover,
});

/// Which of several pictures shows, and for how long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    /// The picture, counted from 0.
    pub shows: usize,
    /// How many seconds it stays from now. `None`: until asked.
    pub lasts: Option<u64>,
}

/// Which of `count` pictures shows at `now`, in seconds since 1970, changing as `every` says. `skipped` is how often
/// the next one was asked for. `None` when there are no pictures.
///
/// Nothing is kept between two calls: the time alone says where the turn is, so two windows show the same picture
/// and a window that was away is where it would have been. Shuffled, each round goes through all of them in an
/// order of its own, and none comes twice in a row.
#[must_use]
pub fn turn(count: usize, every: Every, shuffle: bool, now: u64, skipped: u64) -> Option<Turn> {
    if count == 0 {
        return None;
    }
    let many = u64::try_from(count).unwrap_or(u64::MAX);
    let (slot, lasts) = match every.seconds() {
        Some(seconds) => ((now / seconds).wrapping_add(skipped), Some(seconds - now % seconds)),
        None => (skipped, None),
    };
    let lasts = lasts.filter(|_| count > 1);
    let (round, at) = (slot / many, usize_from_u64(slot % many));
    // Two pictures only ever take turns.
    let shows = if shuffle && count > 2 {
        let mut order = shuffled(count, round);
        // The round before ended on its last, which its own first two changing places didn't move.
        let before = round.checked_sub(1).and_then(|round| shuffled(count, round).pop());
        if order.first().copied() == before {
            order.swap(0, 1);
        }
        order.get(at).copied().unwrap_or(at)
    } else {
        at
    };
    Some(Turn { shows, lasts })
}

/// The numbers below `count` in an order that `round` alone decides.
fn shuffled(count: usize, round: u64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    let mut state = round ^ 0x9E37_79B9_7F4A_7C15;
    // Fisher and Yates' shuffle over SplitMix64's numbers.
    for last in (1..count).rev() {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        let below = u64::try_from(last).unwrap_or(u64::MAX).saturating_add(1);
        order.swap(last, usize_from_u64(mixed % below));
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{AppState, load_persisted, persisted_json};
    use std::collections::HashSet;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn a_picture_is_told_by_its_extension_whatever_its_case() {
        assert!(is_picture(Path::new(r"C:\Pictures\Sea.JPG")));
        assert!(is_picture(Path::new("loop.gif")));
        assert!(is_picture(Path::new("a.b.webp")));
        assert!(!is_picture(Path::new("notes.txt")));
        assert!(!is_picture(Path::new("png")), "a name isn't an extension");
        assert!(!is_picture(Path::new(r"C:\Pictures")));
    }

    #[test]
    fn a_percent_is_never_more_than_all() {
        assert_eq!(Percent::new(40).get(), 40);
        assert_eq!(Percent::new(250), Percent::ALL);
        assert!(close(Percent::new(25).share(), 0.25));
        assert!(Percent::NONE.is_none());
        assert_eq!(serde_json::from_str::<Percent>("180").unwrap(), Percent::ALL);
        assert_eq!(serde_json::to_string(&Percent::new(7)).unwrap(), "7");
    }

    #[test]
    fn a_picture_fills_fits_or_keeps_its_size() {
        let (wide, room) = ((4000., 2000.), (1000., 1000.));
        assert_eq!(Placing::Fill.drawn(wide, room), (2000., 1000.));
        assert_eq!(Placing::Fill.starts((2000., 1000.), room), (-500., 0.));
        assert_eq!(Placing::Fit.drawn(wide, room), (1000., 500.));
        assert_eq!(Placing::Fit.starts((1000., 500.), room), (0., 250.));
        assert_eq!(Placing::Stretch.drawn(wide, room), room);
        // A small one keeps its size in the middle, and a large one is made to fit.
        assert_eq!(Placing::Center.drawn((200., 100.), room), (200., 100.));
        assert_eq!(Placing::Center.starts((200., 100.), room), (400., 450.));
        assert_eq!(Placing::Center.drawn(wide, room), (1000., 500.));
        assert_eq!(Placing::Tile.drawn((200., 100.), room), (200., 100.));
        assert_eq!(Placing::Tile.starts((200., 100.), room), (0., 0.));
    }

    #[test]
    fn nothing_and_no_room_have_no_size() {
        for placing in Placing::ALL {
            assert_eq!(placing.drawn((0., 100.), (800., 600.)), (0., 0.), "{placing:?}");
            assert_eq!(placing.drawn((100., 100.), (0., 600.)), (0., 0.), "{placing:?}");
            assert_eq!(placing.drawn((f32::NAN, 100.), (800., 600.)), (0., 0.), "{placing:?}");
        }
    }

    #[test]
    fn pictures_take_turns_in_order_and_the_time_alone_says_whose_it_is() {
        let every = Every::minutes(5);
        let at = |now| turn(3, every, false, now, 0).unwrap();
        assert_eq!(at(0).shows, 0);
        assert_eq!(at(299).shows, 0);
        assert_eq!(at(300).shows, 1);
        assert_eq!(at(600).shows, 2);
        assert_eq!(at(900).shows, 0);
        // How long it stays is what is left of its five minutes.
        assert_eq!(at(0).lasts, Some(300));
        assert_eq!(at(290).lasts, Some(10));
        assert_eq!(at(300).lasts, Some(300));
        // Asking for the next one moves on from wherever the time is.
        assert_eq!(turn(3, every, false, 300, 1).unwrap().shows, 2);
        assert_eq!(turn(3, every, false, 300, 2).unwrap().shows, 0);
    }

    #[test]
    fn one_picture_stays_and_none_is_none() {
        assert_eq!(turn(0, Every::default(), true, 12_345, 0), None);
        let one = turn(1, Every::minutes(1), true, 12_345, 7).unwrap();
        assert_eq!(one, Turn { shows: 0, lasts: None });
    }

    #[test]
    fn pictures_that_never_change_by_themselves_change_when_asked() {
        let at = |skipped| turn(4, Every::NEVER, false, 99_999, skipped).unwrap();
        assert_eq!(at(0), Turn { shows: 0, lasts: None });
        assert_eq!(at(1).shows, 1);
        assert_eq!(at(5).shows, 1);
    }

    #[test]
    fn a_shuffled_round_shows_every_picture_once_and_none_twice_in_a_row() {
        let (count, every) = (7_usize, Every::minutes(1));
        let mut last = None;
        for round in 0..200_u64 {
            let mut seen = HashSet::new();
            for at in 0..7_u64 {
                let shows = turn(count, every, true, (round * 7 + at) * 60, 0).unwrap().shows;
                assert!(shows < count);
                assert!(seen.insert(shows), "round {round} shows {shows} twice");
                assert_ne!(Some(shows), last, "round {round} starts with what the last ended on");
                last = Some(shows);
            }
        }
        // The rounds differ from one another.
        let round = |round: u64| -> Vec<usize> {
            (0..7_u64)
                .map(|at| turn(count, every, true, (round * 7 + at) * 60, 0).unwrap().shows)
                .collect()
        };
        assert_ne!(round(0), round(1));
        assert_ne!(round(1), round(2));
        // And the same time is the same picture, whoever asks.
        assert_eq!(round(5), round(5));
    }

    #[test]
    fn two_shuffled_pictures_take_turns() {
        let shows = |minute: u64| turn(2, Every::minutes(1), true, minute * 60, 0).unwrap().shows;
        for minute in 0..50 {
            assert_ne!(shows(minute), shows(minute + 1));
        }
    }

    #[test]
    fn the_tone_of_pixels_is_their_mean_and_how_light_their_lightest_and_darkest_parts_are() {
        let white = [255, 255, 255, 255];
        let black = [0, 0, 0, 255];
        let tone = Tone::of_bgra(&[white, black].concat()).unwrap();
        assert!(close(tone.light, 0.5), "{tone:?}");
        assert!(close(tone.lightest, 1.) && close(tone.darkest, 0.), "{tone:?}");
        let flat = Tone::of_bgra(&[white, white].concat()).unwrap();
        assert!(
            close(flat.light, 1.) && close(flat.lightest, 1.) && close(flat.darkest, 1.),
            "{flat:?}"
        );
        // A small part that is far lighter or darker than the rest is passed over: a sun in a dark sky.
        let gray = [51, 51, 51, 255];
        let sky = Tone::of_bgra(&[[gray; 19].concat(), white.to_vec()].concat()).unwrap();
        assert!(close(sky.lightest, 0.2) && close(sky.darkest, 0.2), "{sky:?}");
        assert!(sky.light > 0.2 && sky.light < 0.25, "{sky:?}");
        // Green is brighter to the eye than blue.
        let green = Tone::of_bgra(&[0, 255, 0, 255]).unwrap();
        let blue = Tone::of_bgra(&[255, 0, 0, 255]).unwrap();
        assert!(green.light > blue.light * 4.);
        // What is see-through doesn't count, and nothing at all has no tone.
        let through = Tone::of_bgra(&[white, [0, 0, 0, 0]].concat()).unwrap();
        assert!(close(through.light, 1.), "{through:?}");
        assert_eq!(Tone::of_bgra(&[0, 0, 0, 0]), None);
        assert_eq!(Tone::of_bgra(&[]), None);
    }

    #[test]
    fn a_bright_picture_is_dimmed_in_a_dark_window_as_much_as_text_needs() {
        let look = Look {
            dim: Percent::NONE,
            ..Look::default()
        };
        let bright = Tone {
            light: 0.85,
            lightest: 0.9,
            darkest: 0.8,
        };
        let dark = Tone {
            light: 0.1,
            lightest: 0.125,
            darkest: 0.075,
        };
        // In a dark window the dark picture is left alone, and the bright one comes down to where text reads.
        assert!(close(look.dim_over(Some(dark), true), 0.));
        let needed = look.dim_over(Some(bright), true);
        assert!(needed > 0.6 && needed < 0.85, "{needed}");
        let left = CHROME.0 + (0.9 - CHROME.0) * (1. - needed);
        assert!(close(left, READABLE.0), "{left}");
        // In a light window it is the other way around.
        assert!(close(look.dim_over(Some(bright), false), 0.));
        assert!(look.dim_over(Some(dark), false) > 0.6);
        // What was chosen stays when it is more, and is all there is when the picture isn't looked at.
        let chosen = Look {
            dim: Percent::new(90),
            ..look
        };
        assert!(close(chosen.dim_over(Some(bright), true), 0.9));
        let as_chosen = Look {
            readable: false,
            ..look
        };
        assert!(close(as_chosen.dim_over(Some(bright), true), 0.));
        assert!(close(look.dim_over(None, true), 0.));
    }

    #[test]
    fn a_picture_that_shows_less_needs_less_dimming() {
        let bright = Tone {
            light: 0.9,
            lightest: 0.9,
            darkest: 0.9,
        };
        let all = Look {
            dim: Percent::NONE,
            ..Look::default()
        };
        let half = Look {
            opacity: Percent::new(50),
            ..all
        };
        let faint = Look {
            opacity: Percent::new(10),
            ..all
        };
        assert!(half.dim_over(Some(bright), true) < all.dim_over(Some(bright), true));
        assert!(close(faint.dim_over(Some(bright), true), 0.));
    }

    #[test]
    fn each_preset_is_found_by_its_look_and_a_look_of_ones_own_by_none() {
        for preset in Preset::ALL {
            assert_eq!(Preset::of(&preset.look()), Some(preset));
        }
        assert_eq!(Preset::of(&Look::default()), Some(Preset::Glass));
        let own = Look {
            grain: Percent::new(3),
            ..Look::default()
        };
        assert_eq!(Preset::of(&own), None);
        let names: HashSet<_> = Preset::ALL.iter().map(|preset| preset.name()).collect();
        assert_eq!(names.len(), Preset::ALL.len());
    }

    /// The wallpaper came after the file format: a file from before it loads with its defaults, and it is written
    /// only once something differs, so that file stays as it was.
    #[test]
    fn the_wallpaper_loads_as_its_defaults_and_stays_out_of_the_file_while_default() {
        let old = r#"{"state":{"settings":{"theme":"dark"}},"version":0}"#;
        let wallpaper = load_persisted(old).settings.wallpaper;
        assert_eq!(wallpaper, WallpaperSettings::default());
        assert!(!wallpaper.on && !wallpaper.shows());
        assert_eq!(wallpaper.cover(), None);
        assert!(wallpaper.animate && wallpaper.look.readable && wallpaper.look.frost);
        assert!(
            !persisted_json(&AppState::default()).unwrap().contains("wallpaper"),
            "nothing is written for the defaults"
        );
    }

    #[test]
    fn the_wallpaper_round_trips() {
        let mut state = AppState::default();
        state.settings.wallpaper = WallpaperSettings {
            on: true,
            pictures: vec![r"D:\Pictures\sea.jpg".into(), r"D:\Loops".into()],
            every: Every::minutes(5),
            shuffle: true,
            placing: Placing::Fit,
            animate: false,
            look: Preset::Neon.look(),
        };
        let json = persisted_json(&state).unwrap();
        assert!(
            json.contains(concat!(
                r#""wallpaper":{"on":true,"pictures":["D:\\Pictures\\sea.jpg","D:\\Loops"],"every":5,"#,
                r#""shuffle":true,"placing":"fit","animate":false,"opacity":100,"dim":25,"readable":true,"blur":0,"#,
                r#""gray":false,"tint":35,"vignette":35,"grain":0,"texture":"scanlines","textureStrength":35,"#,
                r#""frost":true,"cover":70}"#
            )),
            "{json}"
        );
        let back = load_persisted(&json);
        assert_eq!(back, state);
        assert!(back.settings.wallpaper.shows());
        assert_eq!(back.settings.wallpaper.cover(), Some(Percent::new(70)));
    }

    #[test]
    fn a_wallpaper_that_does_not_read_falls_back_field_by_field() {
        for value in ["5", "\"sea.jpg\"", "[]", "null"] {
            let text = format!(r#"{{"state":{{"settings":{{"wallpaper":{value}}}}},"version":0}}"#);
            assert_eq!(
                load_persisted(&text).settings.wallpaper,
                WallpaperSettings::default(),
                "{value}"
            );
        }
        let read = load_persisted(
            r#"{"state":{"settings":{"wallpaper":{"on":"yes","pictures":["D:\\a.png"],"every":-3,"placing":"askew",
                "dim":300,"blur":140,"texture":"grid","cover":"all","grain":9}}},"version":0}"#,
        )
        .settings
        .wallpaper;
        assert!(!read.on, "what doesn't read keeps its default");
        assert_eq!(read.pictures, vec![PathBuf::from(r"D:\a.png")]);
        assert_eq!(read.every, Every::default());
        assert_eq!(read.placing, Placing::Fill);
        assert_eq!(read.look.dim, Look::default().dim, "a number no byte holds");
        assert_eq!(read.look.blur, Percent::ALL, "more than all is all");
        assert_eq!(read.look.texture, Texture::Grid);
        assert_eq!(read.look.cover, Look::default().cover);
        assert_eq!(read.look.grain, Percent::new(9));
    }
}
