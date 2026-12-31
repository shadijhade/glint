//! What a theme lets fall, rise or drift over the window: snow of its own, petals, sparks, runes.
//!
//! An [`Emitter`] says what each of its specks looks like and how all of them go. Where a speck is at a time follows
//! from which one it is and from the time alone, so nothing of them is kept between two frames, and a picture of a
//! theme shows them where the window would.

use super::sticker::{ModeFilter, Motif, StickOn};
use super::{Ink, choice};
use crate::english;
use crate::num::nearest_f32;
use crate::wallpaper::Percent;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::sync::Arc;

choice! {
    /// A speck that needs no drawing.
    Speck {
        /// A dot.
        Disk "disk" english!("Dots"),
        /// A ring.
        Ring "ring" english!("Rings"),
        /// A short line along the way it goes.
        Streak "streak" english!("Streaks"),
        /// A star of four rays.
        Spark "spark" english!("Sparks"),
    } default Disk
}

/// What each speck of an emitter is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Mote {
    /// A shape that needs no drawing: `disk`, `ring`, `streak` or `spark`.
    Speck(Speck),
    /// A sign, an emoji, one of Glint's drawings or of the theme's, or one of the letters of a few words.
    Motif(Motif),
}

impl Mote {
    /// What `text` names: a speck by its name, and else what a sticker shows by it.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let speck = Speck::ALL.iter().find(|speck| speck.slot() == text.trim());
        speck.map_or_else(
            || Motif::parse(text).map(Self::Motif),
            |speck| Some(Self::Speck(*speck)),
        )
    }

    /// It as [`Self::parse`] reads it.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Speck(speck) => speck.slot().to_owned(),
            Self::Motif(motif) => motif.text(),
        }
    }
}

choice! {
    /// Where the specks of an emitter come from.
    SpawnEdge {
        /// The top.
        Top "top" english!("From the top"),
        /// The foot.
        Bottom "bottom" english!("From the bottom"),
        /// The side where reading starts.
        Start "start" english!("From the left"),
        /// The side where it ends.
        End "end" english!("From the right"),
        /// Anywhere at all.
        Anywhere "anywhere" english!("Everywhere"),
        /// The foot of the head over the files.
        Header "header" english!("From the header"),
        /// The four corners.
        Corners "corners" english!("From the corners"),
    } default Top
}

choice! {
    /// How a speck comes and goes while it is on its way.
    FadeCurve {
        /// It is there all the way.
        Endless "endless" english!("Always there"),
        /// It is paler the farther it has come.
        FadeOut "fadeOut" english!("Fades away"),
        /// It is there and gone again, quickly, as a star.
        Twinkle "twinkle" english!("Twinkles"),
        /// It comes and goes slowly, as a firefly.
        Pulse "pulse" english!("Pulses"),
        /// It is bright at first, smaller and paler as it rises, as a spark of a fire.
        EmberRise "emberRise" english!("Burns out"),
    } default Endless
}

/// The colors the specks of an emitter have: up to four, each speck one of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Inks([Option<Ink>; 4]);

impl Inks {
    /// The most there are.
    pub const MOST: usize = 4;

    /// Each of them, in their order.
    pub fn iter(&self) -> impl Iterator<Item = Ink> + '_ {
        self.0.iter().flatten().copied()
    }

    /// Whether there is none: the specks are in what suits what they are on.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    /// The one that the speck `nth` has.
    #[must_use]
    pub fn of(&self, nth: usize) -> Option<Ink> {
        let many = self.iter().count();
        self.iter().nth(nth.checked_rem(many)?)
    }
}

impl FromIterator<Ink> for Inks {
    /// The first [`Self::MOST`] of them.
    fn from_iter<I: IntoIterator<Item = Ink>>(all: I) -> Self {
        let mut inks = [None; 4];
        for (slot, ink) in inks.iter_mut().zip(all) {
            *slot = Some(ink);
        }
        Self(inks)
    }
}

/// Something that lets specks go over a part of the window.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Emitter {
    /// What each speck is.
    pub draw: Mote,
    /// The part of the window they are on.
    pub on: StickOn,
    /// Where they come from.
    pub from: SpawnEdge,
    /// How many there are, of the most there can be.
    pub amount: Percent,
    /// How small the smallest is and how large the largest, in pixels.
    pub size: (u16, u16),
    /// How many distances from the eye they are at, one to four: those farther away are smaller, slower and paler.
    pub planes: u8,
    /// How far they go in a second, across and down, in pixels. Across is the way reading goes.
    pub velocity: (i16, i16),
    /// How much each differs from the rest in where it goes and how fast.
    pub spread: Percent,
    /// How far they sway to either side of their way, in pixels, and how quickly.
    pub sway: (u16, Percent),
    /// Whether each turns over as it goes, as a leaf does: now its face is seen, now its edge.
    pub tumble: bool,
    /// How far they turn in a second, in degrees round the clock.
    pub spin: i16,
    /// How each comes and goes on its way.
    pub life: FadeCurve,
    /// Whether each has a soft light round it.
    pub halo: bool,
    /// The colors they have. Empty for what suits what they are on.
    pub inks: Inks,
    /// The mode they are there in.
    pub mode: ModeFilter,
}

impl Emitter {
    /// The sizes a speck can have.
    pub const SIZES: std::ops::RangeInclusive<u16> = 1..=400;
    /// The fastest a speck goes, in pixels a second.
    pub const FASTEST: i16 = 2000;
    /// The farthest one sways, in pixels.
    pub const WIDEST: u16 = 400;
    /// The fastest one turns, in degrees a second.
    pub const QUICKEST: i16 = 720;
    /// The most distances from the eye.
    pub const PLANES: u8 = 4;
    /// How many specks one has that has all it can.
    pub const MOST: u16 = 300;

    /// Specks of `draw` that fall slowly from the top of the window.
    #[must_use]
    pub fn new(draw: Mote) -> Self {
        Self {
            draw,
            on: StickOn::Window,
            from: SpawnEdge::default(),
            amount: Percent::new(50),
            size: (2, 6),
            planes: 2,
            velocity: (0, 40),
            spread: Percent::new(30),
            sway: (0, Percent::new(50)),
            tumble: false,
            spin: 0,
            life: FadeCurve::default(),
            halo: false,
            inks: Inks::default(),
            mode: ModeFilter::default(),
        }
    }

    /// How many specks it asks for.
    #[must_use]
    pub fn asks(&self) -> u16 {
        let asked = nearest_f32(Self::MOST) * self.amount.share();
        crate::num::saturating_u16(asked.round())
    }

    /// How large, how fast and how plain a speck at the distance `plane` is, next to one that is nearest: 1 for that
    /// one.
    #[must_use]
    pub fn far(&self, plane: u8) -> f32 {
        let planes = self.planes.clamp(1, Self::PLANES);
        1. - 0.22 * f32::from(plane.min(planes - 1))
    }

    /// The emitter `value` is. `None` where it says nothing that can be drawn.
    fn read(value: &Value) -> Option<Self> {
        /// The option called `key`, where it is there and reads.
        fn field<T: serde::de::DeserializeOwned>(value: &Value, key: &str) -> Option<T> {
            value.get(key).and_then(|field| T::deserialize(field).ok())
        }
        let usual = Self::new(Mote::parse(value.get("draw")?.as_str()?)?);
        let size = |size: u16| size.clamp(*Self::SIZES.start(), *Self::SIZES.end());
        // One number is the size of all of them.
        let sizes = field::<(u16, u16)>(value, "size").or_else(|| field::<u16>(value, "size").map(|one| (one, one)));
        let fast = |fast: i16| fast.clamp(-Self::FASTEST, Self::FASTEST);
        let inks = field::<Vec<Value>>(value, "colors").unwrap_or_default();
        let inks = inks
            .into_iter()
            .filter_map(|ink| serde_json::from_value::<Ink>(ink).ok());
        Some(Self {
            on: field(value, "on").unwrap_or(usual.on),
            from: field(value, "from").unwrap_or_default(),
            amount: field(value, "amount").unwrap_or(usual.amount),
            size: sizes.map_or(usual.size, |(small, large)| {
                let (small, large) = (size(small), size(large));
                (small.min(large), small.max(large))
            }),
            planes: field(value, "planes").map_or(usual.planes, |planes: u8| planes.clamp(1, Self::PLANES)),
            velocity: field(value, "velocity")
                .map_or(usual.velocity, |(across, down): (i16, i16)| (fast(across), fast(down))),
            spread: field(value, "spread").unwrap_or(usual.spread),
            sway: field(value, "sway").map_or(usual.sway, |(far, quick): (u16, Percent)| {
                (far.min(Self::WIDEST), quick)
            }),
            tumble: field(value, "tumble").unwrap_or_default(),
            spin: field(value, "spin").map_or(0, |spin: i16| spin.clamp(-Self::QUICKEST, Self::QUICKEST)),
            life: field(value, "life").unwrap_or_default(),
            halo: field(value, "halo").unwrap_or_default(),
            inks: inks.collect(),
            mode: field(value, "mode").unwrap_or_default(),
            ..usual
        })
    }
}

impl Serialize for Emitter {
    /// What its specks are, and of the rest what it says otherwise than one that doesn't say.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let usual = Self::new(self.draw.clone());
        let mut out = serializer.serialize_map(None)?;
        out.serialize_entry("draw", &self.draw.text())?;
        macro_rules! said {
            ($($json:literal => $field:ident),+ $(,)?) => {
                $(if self.$field != usual.$field {
                    out.serialize_entry($json, &self.$field)?;
                })+
            };
        }
        said! {
            "on" => on,
            "from" => from,
            "amount" => amount,
            "size" => size,
            "planes" => planes,
            "velocity" => velocity,
            "spread" => spread,
            "sway" => sway,
            "tumble" => tumble,
            "spin" => spin,
            "life" => life,
            "halo" => halo,
        }
        if !self.inks.is_empty() {
            out.serialize_entry("colors", &self.inks.iter().collect::<Vec<_>>())?;
        }
        said!("mode" => mode);
        out.end()
    }
}

/// The emitters of a window, from the back to the front.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Emitters(Arc<[Emitter]>);

impl Default for Emitters {
    fn default() -> Self {
        Self(Arc::from([]))
    }
}

impl std::ops::Deref for Emitters {
    type Target = [Emitter];

    fn deref(&self) -> &[Emitter] {
        &self.0
    }
}

impl Emitters {
    /// The most of them there are.
    pub const MOST: usize = 8;
    /// The most specks all of them have together: what a frame draws without anybody noticing.
    pub const MOST_SPECKS: u16 = 900;

    /// How many specks each of them has in the `dark` or in the light: what it asks for, or less of each where that is
    /// more together than a window has. None for one that isn't there in that mode.
    #[must_use]
    pub fn counts(&self, dark: bool) -> Vec<u16> {
        let asked = |emitter: &Emitter| if emitter.mode.fits(dark) { emitter.asks() } else { 0 };
        let asked: Vec<u16> = self.iter().map(asked).collect();
        let all: u32 = asked.iter().map(|asked| u32::from(*asked)).sum();
        let most = u32::from(Self::MOST_SPECKS);
        if all <= most {
            return asked;
        }
        let less = |asked: u16| u16::try_from(u32::from(asked) * most / all).unwrap_or(Self::MOST_SPECKS);
        asked.into_iter().map(less).collect()
    }

    /// Whether any of them is there in the `dark` or in the light.
    #[must_use]
    pub fn are_in(&self, dark: bool) -> bool {
        self.counts(dark).iter().any(|count| *count > 0)
    }

    /// These with `change` made to them.
    #[must_use]
    pub fn with(&self, change: impl FnOnce(&mut Vec<Emitter>)) -> Self {
        let mut all = self.0.to_vec();
        change(&mut all);
        all.into_iter().collect()
    }

    /// These with each sign that falls as `change` has it.
    pub(super) fn with_signs(&self, mut change: impl FnMut(&Motif) -> Motif) -> Self {
        let changed = self.iter().map(|emitter| Emitter {
            draw: match &emitter.draw {
                Mote::Motif(sign) => Mote::Motif(change(sign)),
                speck @ Mote::Speck(_) => speck.clone(),
            },
            ..emitter.clone()
        });
        changed.collect()
    }
}

impl FromIterator<Emitter> for Emitters {
    /// The first [`Self::MOST`] of them.
    fn from_iter<I: IntoIterator<Item = Emitter>>(all: I) -> Self {
        Self(all.into_iter().take(Self::MOST).collect())
    }
}

impl Serialize for Emitters {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for Emitters {
    /// Those that can be drawn: one that a newer Glint has is passed over.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let all = Vec::<Value>::deserialize(deserializer)?;
        Ok(all.iter().filter_map(Emitter::read).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Role;
    use serde_json::json;

    fn read(said: Value) -> Emitters {
        serde_json::from_value(said).unwrap()
    }

    #[test]
    fn an_emitter_says_what_falls_and_the_rest_is_as_snow_is() {
        let all = read(json!([{"draw": "disk"}, {"draw": "own:petal"}, {"draw": "words:ᚠᚢᚦ"}, {"on": "top"}, 7]));
        assert_eq!(all.len(), 3, "what names nothing to draw is passed over");
        assert_eq!(all[0], Emitter::new(Mote::Speck(Speck::Disk)));
        assert_eq!(all[1].draw, Mote::Motif(Motif::Own("petal".into())));
        assert_eq!(serde_json::to_value(&all[0]).unwrap(), json!({"draw": "disk"}));
        assert_eq!(all[0].asks(), 150);
    }

    #[test]
    fn what_an_emitter_says_comes_back_and_stays_in_its_bounds() {
        let said = json!([{
            "draw": "spark", "on": "head", "from": "header", "amount": 80, "size": [9, 3], "planes": 9,
            "velocity": [-30, -9000], "spread": 60, "sway": [900, 20], "tumble": true, "spin": 4000,
            "life": "emberRise", "halo": true, "colors": ["accent", "#ffcc00", "nothing", "glow", "text", "red", "blue"],
            "mode": "dark"
        }]);
        let all = read(said);
        let ember = &all[0];
        assert_eq!((ember.on, ember.from), (StickOn::Head, SpawnEdge::Header));
        assert_eq!(ember.size, (3, 9), "the smaller of the two is the smallest");
        assert_eq!((ember.planes, ember.velocity, ember.spin), (4, (-30, -2000), 720));
        assert_eq!(ember.sway, (400, Percent::new(20)));
        assert_eq!(
            (ember.life, ember.halo, ember.tumble, ember.mode),
            (FadeCurve::EmberRise, true, true, ModeFilter::Dark)
        );
        assert_eq!(ember.inks.iter().count(), 4, "four colors at the most");
        assert_eq!(ember.inks.of(0), Some(Ink::Of(Role::Accent)));
        assert_eq!(ember.inks.of(5), ember.inks.of(1));
        assert_eq!(Inks::default().of(3), None);
        let written = serde_json::to_value(&all).unwrap();
        assert_eq!(read(written), all);
        assert_eq!(read(json!([{"draw": "ring", "size": 12}]))[0].size, (12, 12));
        assert!((ember.far(0) - 1.).abs() < 1e-6 && ember.far(3) < ember.far(1) && ember.far(9) > 0.);
    }

    #[test]
    fn all_the_emitters_together_have_no_more_specks_than_a_frame_draws() {
        let one = |amount: u8, mode: &str| json!({"draw": "disk", "amount": amount, "mode": mode});
        let few = read(json!([one(50, "both"), one(100, "dark")]));
        assert_eq!(few.counts(true), [150, 300]);
        assert_eq!(few.counts(false), [150, 0]);
        let many = read(Value::from(vec![one(100, "both"); 12]));
        assert_eq!(many.len(), Emitters::MOST);
        let counts = many.counts(true);
        assert!(counts.iter().all(|count| *count == 112), "{counts:?}");
        assert!(counts.iter().sum::<u16>() <= Emitters::MOST_SPECKS);
        assert!(many.are_in(false) && !Emitters::default().are_in(true));
        let night = read(json!([one(40, "dark")]));
        assert!(night.are_in(true) && !night.are_in(false));
    }
}
