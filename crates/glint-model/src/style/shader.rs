//! A picture behind the window that is worked out for each dot of it, from a short list of steps.
//!
//! A theme can't bring a program for the graphics card: one of those can hang the screen, and it isn't a look. What it
//! brings is at most [`ShaderProgram::MOST`] steps for a machine of eight registers, each step one of the few things
//! an [`OpCode`] names. Nothing in it loops or jumps, so it ends after as many steps as it has, on every dot, and what
//! runs them is Glint's own and the same for every theme. [`ShaderProgram::at`] runs them here, where a small picture
//! of a theme is made; the window's are run by the graphics card, the same steps in its language.

use super::{Color, choice};
use crate::english;
use crate::num::saturating_i32;
use crate::wallpaper::Percent;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::sync::{Arc, LazyLock};

mod presets;
mod run;
#[cfg(test)]
mod tests;

pub use run::Inputs;

/// Declares the things a step can do: its name in a file, and how many values it takes.
macro_rules! opcodes {
    ($($(#[$doc:meta])* $value:ident $saved:literal $takes:literal,)+) => {
        /// What a step does. Each value is four numbers; where a step is about a point, that is the first two of them,
        /// and where it gives one number, all four are that number.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum OpCode {
            $($(#[$doc])* $value,)+
        }

        impl OpCode {
            /// Every one, in the order of their numbers.
            pub const ALL: &[Self] = &[$(Self::$value,)+];

            /// Its name in a file.
            #[must_use]
            pub const fn slot(self) -> &'static str {
                match self {
                    $(Self::$value => $saved,)+
                }
            }

            /// How many values it takes: one to three.
            #[must_use]
            pub const fn takes(self) -> usize {
                match self {
                    $(Self::$value => $takes,)+
                }
            }
        }
    };
}

opcodes! {
    /// The value itself.
    Set "set" 1,
    /// The sum of two.
    Add "add" 2,
    /// The first less the second.
    Sub "sub" 2,
    /// The product of two.
    Mul "mul" 2,
    /// The first divided by the second, and nothing where that is nothing.
    Div "div" 2,
    /// The first, without its sign, to the power of the second.
    Pow "pow" 2,
    /// It without its sign.
    Abs "abs" 1,
    /// What is after its point.
    Fract "fract" 1,
    /// The lesser of two.
    Min "min" 2,
    /// The greater of two.
    Max "max" 2,
    /// Its sine.
    Sin "sin" 1,
    /// The sine and the cosine of its first number, and those of its second.
    SinCos "sinCos" 1,
    /// How long it is.
    Length "length" 1,
    /// The sum of the products of two, number by number.
    Dot "dot" 2,
    /// The point turned round the middle by as much as the second says, in radians.
    Rotate "rotate" 2,
    /// The point as how far it is from the middle, and where round it: 0 to 1.
    Polar "polar" 1,
    /// The point folded into one of as many slices as the second says, as a kaleidoscope does.
    Fold "fold" 2,
    /// From 0 where the third is at the first, to 1 where it is at the second, smoothly.
    Smoothstep "smoothstep" 3,
    /// From the first to the second, as far as the third says.
    Mix "mix" 3,
    /// Soft noise at the point, as fine as the second says: 0 to 1.
    Noise "noise" 2,
    /// How far the point is from the nearest of points that are strewn about, as fine as the second says: 0 to 1.
    Worley "worley" 2,
    /// Noise of several sizes at once, as fine as the second says, of as many sizes as the third: one to five.
    Fbm "fbm" 3,
    /// The point moved by noise, as far as the second says.
    Warp "warp" 2,
    /// How far the point is outside a circle round the second with the third as its radius. Less than nothing is inside.
    Circle "circle" 3,
    /// How far it is outside a box round the second, half as wide and high as the third.
    Box "box" 3,
    /// How far it is from a ring round the second, with the third as its radius and half its width.
    Ring "ring" 3,
    /// How far it is from the line between the two points of the second, less the third.
    Line "line" 3,
    /// A color for the first number: a cosine round the wheel with the second as where it begins and the third as
    /// how often it goes round.
    Palette "palette" 3,
    /// 1 where the second is at least the first, and else 0.
    Step "step" 2,
    /// The first kept between the second and the third.
    Clamp "clamp" 3,
    /// One number of the first, the one the second counts to from 0.
    Pick "pick" 2,
    /// The first numbers of the three as one value.
    Vec "vec" 3,
}

impl OpCode {
    /// The one called `name` in a file.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|code| code.slot() == name)
    }

    /// Its number where the graphics card runs it.
    #[must_use]
    pub const fn number(self) -> u32 {
        self as u32
    }
}

/// Where a step takes a value from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    /// One of the registers: `r0` to `r7`. Each is nothing until a step has put something there.
    Reg(u8),
    /// Where the dot is in the picture: from 0 at its start and its top to 1: `uv`.
    Uv,
    /// Where it is from the middle, as far up and down as across: -1 at the top to 1 at the foot: `p`.
    P,
    /// How long the window has been in front, in seconds. It stands still where motion is not wanted: `time`.
    Time,
    /// How far the files are scrolled, gently: `scroll`.
    Scroll,
    /// Where the pointer is in the picture, gently: `pointer`.
    Pointer,
    /// The window's color: `@window`.
    Window,
    /// Its accent: `@accent`.
    Accent,
    /// The color its accent or its light goes to: `@second`.
    Second,
    /// Its light: `@glow`.
    Glow,
    /// Its folders: `@folder`.
    Folder,
    /// A color that stays what it is: `#ff4d8d`.
    Color(Color),
    /// Four numbers, in thousandths: `0.5` for four alike, `[1, 0.25]` for two and nothing after them.
    Num([i32; 4]),
}

/// The names of what a step can read that is not a register, a color or a number.
const NAMED: [(&str, Source); 10] = [
    ("uv", Source::Uv),
    ("p", Source::P),
    ("time", Source::Time),
    ("scroll", Source::Scroll),
    ("pointer", Source::Pointer),
    ("@window", Source::Window),
    ("@accent", Source::Accent),
    ("@second", Source::Second),
    ("@glow", Source::Glow),
    ("@folder", Source::Folder),
];

impl Source {
    /// Nothing: four zeros.
    pub const NONE: Self = Self::Num([0; 4]);
    /// The greatest number a step can be given, and the least with a minus in front.
    pub const FAR: f64 = 10_000.;

    /// The number `number`, four times.
    #[must_use]
    pub fn number(number: f64) -> Option<Self> {
        thousandths(number).map(|number| Self::Num([number; 4]))
    }

    /// The register `text` names.
    fn register(text: &str) -> Option<u8> {
        let nth = text.strip_prefix('r')?.parse::<u8>().ok()?;
        (nth < ShaderProgram::REGISTERS && text.len() == 2).then_some(nth)
    }

    /// What `said` names. `None` where it names nothing a step can read.
    fn read(said: &Value) -> Option<Self> {
        match said {
            Value::String(text) => {
                let text = text.trim();
                if text.starts_with('#') {
                    return Color::parse(text).map(Self::Color);
                }
                let named = NAMED.iter().find(|(name, _)| *name == text).map(|(_, source)| *source);
                named.or_else(|| Self::register(text).map(Self::Reg))
            }
            Value::Number(number) => Self::number(number.as_f64()?),
            Value::Array(numbers) if (1..=4).contains(&numbers.len()) => {
                let mut all = [0; 4];
                for (slot, number) in all.iter_mut().zip(numbers) {
                    *slot = thousandths(number.as_f64()?)?;
                }
                Some(Self::Num(all))
            }
            _ => None,
        }
    }

    /// It as [`Self::read`] reads it.
    fn said(self) -> Value {
        // A whole number is written as one: `4`, and not `4.0`.
        let number = |thousandths: i32| {
            if thousandths % 1000 == 0 {
                Value::from(thousandths / 1000)
            } else {
                Value::from(f64::from(thousandths) / 1000.)
            }
        };
        match self {
            Self::Reg(nth) => Value::from(format!("r{nth}")),
            Self::Color(color) => Value::from(color.hex()),
            Self::Num([first, second, third, fourth]) => {
                if first == second && second == third && third == fourth {
                    return number(first);
                }
                let all = [first, second, third, fourth];
                // Nothing after the last that says something, and never fewer than two: one alone is four alike.
                let said = all
                    .iter()
                    .rposition(|number| *number != 0)
                    .map_or(2, |last| (last + 1).max(2));
                Value::from(all.iter().take(said).map(|part| number(*part)).collect::<Vec<_>>())
            }
            named => {
                let name = NAMED.iter().find(|(_, source)| *source == named).map(|(name, _)| *name);
                Value::from(name.unwrap_or_default())
            }
        }
    }

    /// Whether it is another with every look at it: the time, the scrolling or the pointer.
    #[must_use]
    pub const fn moves(self) -> bool {
        matches!(self, Self::Time | Self::Scroll | Self::Pointer)
    }
}

/// `number` in thousandths. `None` where it is no number, or farther from nothing than [`Source::FAR`].
fn thousandths(number: f64) -> Option<i32> {
    (number.is_finite() && number.abs() <= Source::FAR).then(|| saturating_i32((number * 1000.).round()))
}

/// One step: what it does, the register it puts that in, and the values it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Op {
    /// What it does.
    pub code: OpCode,
    /// The register the outcome goes to.
    pub out: u8,
    /// What it takes. Those after the last it takes are [`Source::NONE`].
    pub takes: [Source; 3],
}

impl Op {
    /// The step `said` is: `["mix", "r0", "@window", "@accent", "r1"]`, what it does, the register it is put in, and
    /// as many values as that takes.
    ///
    /// # Errors
    /// Where it is no list of these, names a step or a register there is none of, or a value that is none.
    fn read(said: &Value) -> Result<Self, ShaderError> {
        let parts = said.as_array().ok_or(ShaderError::NotAStep)?;
        let name = parts.first().and_then(Value::as_str).ok_or(ShaderError::NotAStep)?;
        let code = OpCode::named(name).ok_or_else(|| ShaderError::NoSuchStep(name.to_owned()))?;
        let out = parts.get(1).and_then(Value::as_str).and_then(Source::register);
        let out = out.ok_or(ShaderError::Register)?;
        let given = parts.get(2..).unwrap_or_default();
        if given.len() != code.takes() {
            return Err(ShaderError::Values(code.slot(), code.takes()));
        }
        let mut takes = [Source::NONE; 3];
        for (slot, said) in takes.iter_mut().zip(given) {
            *slot = Source::read(said).ok_or(ShaderError::Value)?;
        }
        Ok(Self { code, out, takes })
    }

    /// It as [`Self::read`] reads it.
    fn said(&self) -> Value {
        let mut parts = vec![Value::from(self.code.slot()), Value::from(format!("r{}", self.out))];
        parts.extend(self.takes.iter().take(self.code.takes()).map(|source| source.said()));
        Value::from(parts)
    }

    /// The values it takes, without those it has no use for.
    #[must_use]
    pub fn taken(&self) -> &[Source] {
        self.takes.get(..self.code.takes()).unwrap_or(&self.takes)
    }
}

/// Why a list of steps is no program.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShaderError {
    /// It has no step, or more than [`ShaderProgram::MOST`].
    #[error("A picture is made in 1 to 32 steps")]
    Length,
    /// A step is not a list that begins with what it does.
    #[error("Each step is a list: what it does, the register it is put in, and what it takes")]
    NotAStep,
    /// A step does something there is no name for.
    #[error("There is no step called \"{0}\"")]
    NoSuchStep(String),
    /// A step is put where there is no register.
    #[error("The registers are r0 to r7")]
    Register,
    /// A step is given more values than it takes, or fewer.
    #[error("\"{0}\" takes {1} values")]
    Values(&'static str, usize),
    /// A value is none of what a step can read.
    #[error("A value is a register, uv, p, time, scroll, pointer, one of the window's colors, a color or numbers")]
    Value,
    /// There are more numbers and colors in it than [`ShaderProgram::MOST_NUMBERS`] different ones.
    #[error("A picture has at most 32 different numbers and colors")]
    Numbers,
}

/// The steps a picture is made in, for every dot of it. What is in the register `r0` after the last is the dot's
/// color: red, green and blue, each from 0 to 1.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShaderProgram(Arc<[Op]>);

/// A program as the graphics card is given it.
#[derive(Debug, Clone, PartialEq)]
pub struct Packed {
    /// For each step its number, its register, and where its three values are: a register's number, a name's from
    /// [`Packed::NAMED`] on, or a number's place among [`Self::numbers`] from [`Packed::NUMBERS`] on.
    pub steps: Vec<[u32; 5]>,
    /// The numbers and colors the steps name, each once.
    pub numbers: Vec<[f32; 4]>,
}

impl Packed {
    /// Where the names begin, after the registers: `uv`, `p`, `time`, `scroll`, `pointer` and the five colors.
    pub const NAMED: u32 = 8;
    /// Where the numbers begin.
    pub const NUMBERS: u32 = 32;
}

impl ShaderProgram {
    /// The most steps one has.
    pub const MOST: usize = 32;
    /// How many registers there are.
    pub const REGISTERS: u8 = 8;
    /// The most different numbers and colors its steps name.
    pub const MOST_NUMBERS: usize = 32;

    /// The program of `steps`, where they are one.
    ///
    /// # Errors
    /// Where there are none or too many, a register is none of the eight, or they name too many different numbers.
    pub fn new(steps: Vec<Op>) -> Result<Self, ShaderError> {
        if steps.is_empty() || steps.len() > Self::MOST {
            return Err(ShaderError::Length);
        }
        let is_register = |source: &Source| !matches!(source, Source::Reg(nth) if *nth >= Self::REGISTERS);
        if steps
            .iter()
            .any(|step| step.out >= Self::REGISTERS || !step.taken().iter().all(is_register))
        {
            return Err(ShaderError::Register);
        }
        let program = Self(steps.into());
        if program.packed().numbers.len() > Self::MOST_NUMBERS {
            return Err(ShaderError::Numbers);
        }
        Ok(program)
    }

    /// The program that `said`, a list of steps, writes.
    ///
    /// # Errors
    /// Where it is no list, a step of it doesn't read, or the steps are no program.
    pub fn read(said: &Value) -> Result<Self, ShaderError> {
        let steps = said.as_array().ok_or(ShaderError::NotAStep)?;
        if steps.len() > Self::MOST {
            return Err(ShaderError::Length);
        }
        Self::new(steps.iter().map(Op::read).collect::<Result<_, _>>()?)
    }

    /// Its steps, in their order.
    #[must_use]
    pub fn steps(&self) -> &[Op] {
        &self.0
    }

    /// Whether a step of it reads `source`.
    #[must_use]
    pub fn reads(&self, source: Source) -> bool {
        self.0.iter().any(|step| step.taken().contains(&source))
    }

    /// Whether its picture is another with every look at it. One that isn't is drawn once.
    #[must_use]
    pub fn moves(&self) -> bool {
        self.0
            .iter()
            .any(|step| step.taken().iter().any(|source| source.moves()))
    }

    /// It as the graphics card is given it.
    #[must_use]
    pub fn packed(&self) -> Packed {
        let mut numbers: Vec<[i32; 4]> = Vec::new();
        let mut place = |source: Source| -> u32 {
            if let Source::Reg(nth) = source {
                return u32::from(nth);
            }
            let Some(number) = run::numbers_of(source) else {
                let nth = NAMED.iter().position(|(_, named)| *named == source).unwrap_or_default();
                return Packed::NAMED + u32::try_from(nth).unwrap_or_default();
            };
            let nth = numbers.iter().position(|known| *known == number).unwrap_or_else(|| {
                numbers.push(number);
                numbers.len() - 1
            });
            Packed::NUMBERS + u32::try_from(nth).unwrap_or_default()
        };
        let steps = self.0.iter().map(|step| {
            // What a step has no use for is nothing, and takes no place among the numbers.
            let mut places = [0_u32; 3];
            for (slot, source) in places.iter_mut().zip(step.taken()) {
                *slot = place(*source);
            }
            let [first, second, third] = places;
            [step.code.number(), u32::from(step.out), first, second, third]
        });
        let steps = steps.collect();
        let numbers = numbers.iter().map(|number| number.map(|part| run::real(part) / 1000.));
        Packed {
            steps,
            numbers: numbers.collect(),
        }
    }
}

impl Serialize for ShaderProgram {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(Op::said))
    }
}

impl<'de> Deserialize<'de> for ShaderProgram {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::read(&Value::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

choice! {
    /// A picture behind the window that Glint has the steps for.
    BackdropPreset {
        /// Curtains of light, as in the north.
        Aurora "aurora" english!("Northern lights"),
        /// Colors that run into each other, slowly.
        FluidMesh "fluidMesh" english!("Flowing colors"),
        /// The light on the floor of a pool.
        Caustics "caustics" english!("Light in water"),
        /// Dust between stars.
        Nebula "nebula" english!("Nebula"),
        /// A grid to the horizon, and a sun over it.
        SynthGrid "synthGrid" english!("Grid to the horizon"),
        /// The lines of a map that tell how high the land is.
        Isolines "isolines" english!("Contour lines"),
        /// Ribbons that wave.
        SilkWaves "silkWaves" english!("Silk"),
    } default Aurora
}

impl BackdropPreset {
    /// The steps it is made in.
    #[must_use]
    pub fn program(self) -> &'static ShaderProgram {
        static ALL: LazyLock<Vec<ShaderProgram>> = LazyLock::new(presets::all);
        static NONE: LazyLock<ShaderProgram> = LazyLock::new(presets::plain);
        ALL.get(self as usize).unwrap_or(&NONE)
    }
}

/// What a picture behind the window is made of: steps that Glint has, or the theme's own.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BackdropSource {
    /// One of Glint's.
    Preset(BackdropPreset),
    /// The theme's own steps.
    Custom(ShaderProgram),
}

/// A picture behind the window that is worked out, and can move.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BackdropFx {
    /// What it is made of.
    pub what: BackdropSource,
    /// How plain it is on the window's color, [`Self::USUAL`] to begin with.
    pub strength: Percent,
    /// How fast it moves, [`Self::USUAL`] to begin with. It stands still at nothing.
    pub speed: Percent,
    /// How large its shapes are, [`Self::USUAL`] to begin with.
    pub scale: Percent,
}

impl BackdropFx {
    /// How plain, how fast and how large one is that doesn't say.
    pub const USUAL: Percent = Percent::new(50);

    /// `what`, as plain, as fast and as large as one is that doesn't say.
    #[must_use]
    pub const fn new(what: BackdropSource) -> Self {
        Self {
            what,
            strength: Self::USUAL,
            speed: Self::USUAL,
            scale: Self::USUAL,
        }
    }

    /// The steps it is made in.
    #[must_use]
    pub fn program(&self) -> &ShaderProgram {
        match &self.what {
            BackdropSource::Preset(preset) => preset.program(),
            BackdropSource::Custom(program) => program,
        }
    }

    /// Whether its picture is another with every look at it.
    #[must_use]
    pub fn moves(&self) -> bool {
        let reads = |source: Source| self.program().reads(source);
        (!self.speed.is_none() && reads(Source::Time)) || reads(Source::Scroll) || reads(Source::Pointer)
    }

    /// How many times as fast as one that doesn't say its time goes.
    #[must_use]
    pub fn pace(&self) -> f32 {
        self.speed.share() / Self::USUAL.share()
    }

    /// How many times as large as in one that doesn't say its shapes are: a quarter to four times.
    #[must_use]
    pub fn zoom(&self) -> f32 {
        4_f32.powf(self.scale.share() / Self::USUAL.share() - 1.)
    }

    /// The one `said` is: the name of one of Glint's, or an object with its `kind`, and with `ops` where that is
    /// `custom`.
    fn read(said: &Value) -> Option<Self> {
        let preset = |name: &Value| serde_json::from_value::<BackdropPreset>(name.clone()).ok();
        if said.is_string() {
            return Some(Self::new(BackdropSource::Preset(preset(said)?)));
        }
        let kind = said.get("kind")?;
        let what = if kind == "custom" {
            BackdropSource::Custom(ShaderProgram::read(said.get("ops")?).ok()?)
        } else {
            BackdropSource::Preset(preset(kind)?)
        };
        let share = |key: &str| {
            let share = said.get(key).and_then(Value::as_u64);
            share.map_or(Self::USUAL, |share| {
                Percent::new(u8::try_from(share).unwrap_or(u8::MAX))
            })
        };
        Some(Self {
            what,
            strength: share("strength"),
            speed: share("speed"),
            scale: share("scale"),
        })
    }
}

impl Serialize for BackdropFx {
    /// The name alone, where it is one of Glint's and says nothing else.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let usual = [self.strength, self.speed, self.scale] == [Self::USUAL; 3];
        if let (BackdropSource::Preset(preset), true) = (&self.what, usual) {
            return preset.serialize(serializer);
        }
        let mut out = serializer.serialize_map(None)?;
        match &self.what {
            BackdropSource::Preset(preset) => out.serialize_entry("kind", preset)?,
            BackdropSource::Custom(program) => {
                out.serialize_entry("kind", "custom")?;
                out.serialize_entry("ops", program)?;
            }
        }
        for (key, share) in [
            ("strength", self.strength),
            ("speed", self.speed),
            ("scale", self.scale),
        ] {
            if share != Self::USUAL {
                out.serialize_entry(key, &share)?;
            }
        }
        out.end()
    }
}

impl<'de> Deserialize<'de> for BackdropFx {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let said = Value::deserialize(deserializer)?;
        Self::read(&said).ok_or_else(|| serde::de::Error::custom("no picture: a name, or a kind with its steps"))
    }
}
