//! A picture behind the window made of blocks, as people think of one: where it is looked at, what is drawn there, what
//! is done to that, and the colors it is laid on in.
//!
//! Each block is a few steps of a [`ShaderProgram`], always the same ones with its own numbers in them. So a theme has
//! nothing to say but the program, and its blocks are found in that again ([`Chain::of`]).
//!
//! The picture so far is in the register `r0`, where a dot is in `r1`, and how much of what is drawn there is at it in
//! `r2`: from 0 to 1. What a block works out on its way is in `r3` and `r4`.

use super::super::shader::{Op, OpCode, ShaderProgram, Source};
use super::super::{BackdropPreset, Role, choice};
use crate::english;
use crate::num::saturating_i32;
use serde::{Deserialize, Serialize};

mod kinds;
#[cfg(test)]
mod tests;

choice! {
    /// What a block is about.
    Group {
        /// Where a dot is, for what is drawn after it.
        // For translators: a group of blocks that a picture is made of: they move, turn and bend it.
        Place "place" english!("Where it is"),
        /// How much there is at a dot.
        // For translators: a group of blocks that a picture is made of: clouds, stripes, rings.
        Shape "shape" english!("What is drawn"),
        /// What is made of how much there is.
        // For translators: a group of blocks that a picture is made of: they change what was drawn before them.
        Change "change" english!("What is done to it"),
        /// The color that is laid on, by how much there is.
        // For translators: a group of blocks that a picture is made of: the colors that it is painted with.
        Paint "paint" english!("Its colors"),
    } default Shape
}

choice! {
    /// What a block does.
    BlockKind {
        /// The place is the dot's own again: what was painted stays, and what comes is drawn over it.
        Layer "layer" english!("A new layer"),
        /// It goes on and on in one direction.
        // For translators: a block that a picture is made of: it moves on and on, as clouds do.
        Drift "drift" english!("It drifts"),
        /// It turns on and on.
        // For translators: a block that a picture is made of: it turns on and on, as a wheel does.
        Spin "spin" english!("It turns round"),
        /// It is turned.
        // For translators: a block that a picture is made of: it stands at an angle.
        Tilt "tilt" english!("Tilted"),
        /// It is larger or smaller.
        // For translators: a block that a picture is made of: all that comes after it is larger or smaller.
        Zoom "zoom" english!("Larger or smaller"),
        /// It is somewhere else.
        // For translators: a block that a picture is made of: all that comes after it is moved aside.
        Aside "aside" english!("Moved aside"),
        /// It is folded into slices round the middle.
        Kaleidoscope "kaleidoscope" english!("Kaleidoscope"),
        /// It is pulled about, as ink is that somebody stirs.
        // For translators: a block that a picture is made of: it is pulled about, as ink is that somebody stirs.
        Swirl "swirl" english!("Stirred"),
        /// It goes up and down on its way across.
        // For translators: a block that a picture is made of: it goes up and down on its way across.
        Wave "wave" english!("In waves"),
        /// It goes after the pointer.
        // For translators: a block that a picture is made of: it moves with the mouse pointer.
        Pointer "pointer" english!("It follows the pointer"),
        /// It goes with the files when they are scrolled.
        // For translators: a block that a picture is made of: it moves when the files are scrolled.
        Scroll "scroll" english!("It goes with the files"),
        /// Soft noise.
        Clouds "clouds" english!("Clouds"),
        /// Points that are strewn about, and how far it is to the nearest.
        // For translators: something that is drawn: cells side by side, as under a microscope.
        Cells "cells" english!("Living cells"),
        /// Lines side by side.
        Stripes "stripes" english!("Stripes"),
        /// Circles round the middle.
        Rings "rings" english!("Rings"),
        /// Lines out of the middle.
        // For translators: something that is drawn: beams out of the middle, as round a sun.
        Rays "rays" english!("Beams"),
        /// A disk in the middle.
        // For translators: something that is drawn: a round disk, as a sun or a moon.
        Disk "disk" english!("Sun or moon"),
        /// Lines across and down.
        // For translators: something that is drawn: lines across and down, as on squared paper.
        Grid "grid" english!("Squared paper"),
        /// Dots in rows.
        // For translators: something that is drawn: round dots in rows.
        Dots "dots" english!("Rows of dots"),
        /// Nothing at one side, and all of it at the other.
        // For translators: something that is drawn: it goes from nothing at one side to all at the other.
        Slope "slope" english!("From side to side"),
        /// There is nothing or all of it, and less between.
        // For translators: what is done to a drawing: the way from none of it to all of it is harder.
        Harder "harder" english!("Harder edges"),
        /// There is most where there was least.
        // For translators: what is done to a drawing: there is most of it where there was least.
        Turned "turned" english!("The other way round"),
        /// The lines at which there is as much, as on a map.
        // For translators: what is done to a drawing: lines as those on a map that tell how high the land is.
        Contours "contours" english!("Lines of a map"),
        /// It goes up in steps.
        // For translators: what is done to a drawing: it has a few even steps, as cut paper in layers.
        Steps "steps" english!("In steps"),
        /// There is less of it up or down the window.
        // For translators: what is done to a drawing: there is less and less of it down the window.
        Fade "fade" english!("Less down the window"),
        /// There is less of it away from the middle.
        // For translators: what is done to a drawing: it is only seen round the middle of the window.
        Middle "middle" english!("Only in the middle"),
        /// It comes and goes.
        // For translators: what is done to a drawing: it comes and goes, slowly.
        Pulse "pulse" english!("It comes and goes"),
        /// A color is laid over what there is.
        // For translators: a color is laid on, as with a brush.
        Paint "paint" english!("Painted"),
        /// It gives light in a color.
        // For translators: a color is laid on as light, which makes what is under it brighter.
        Light "light" english!("As light"),
        /// From one color to another.
        // For translators: a drawing goes from one color where there is none of it to another where all of it is.
        Between "between" english!("From one color to another"),
        /// All colors, one after another.
        Rainbow "rainbow" english!("Rainbow"),
    } default Clouds
}

/// A value that a step of a block takes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Slot {
    /// This one, always.
    Is(Source),
    /// The dial of this number.
    Dial(usize),
    /// The dial with a minus in front.
    Less(usize),
    /// As far under a half as the dial says, and as far over it.
    Under(usize),
    Over(usize),
    /// One dial across, and another down.
    Both(usize, usize),
    /// Nothing across, and a dial down.
    Down(usize),
    /// The color of this number.
    Ink(usize),
}

/// A step of a block, with what is to be filled in.
struct Step {
    code: OpCode,
    out: u8,
    takes: [Slot; 3],
}

/// Something about a block that can be more or less, in whole numbers.
#[derive(Debug, PartialEq)]
pub struct Dial {
    /// What it is called, in English.
    pub name: &'static str,
    /// The least that it can be.
    pub least: i32,
    /// The most that it can be.
    pub most: i32,
    /// What it is to begin with.
    pub usual: i32,
    /// What stands after its number: `%`, `°`, or nothing.
    pub unit: &'static str,
    /// How much one of it is in a step.
    each: f64,
}

/// How a half is written in a step, in thousandths.
const HALF: i32 = 500;

impl Dial {
    /// It at `at` as a step says it: in thousandths.
    fn said(&self, at: i32) -> i32 {
        saturating_i32((f64::from(at) * self.each * 1000.).round())
    }

    /// Where it is when a step says `said`. `None` where it can't be there.
    fn read(&self, said: i32) -> Option<i32> {
        let at = saturating_i32((f64::from(said) / (self.each * 1000.)).round());
        ((self.least..=self.most).contains(&at) && self.said(at) == said).then_some(at)
    }
}

/// What a block of one kind is.
struct Recipe {
    group: Group,
    /// What it does, in English. Empty where its name says it.
    hint: &'static str,
    dials: &'static [Dial],
    /// The colors it has to begin with.
    inks: &'static [Source],
    steps: &'static [Step],
}

/// The most dials a block has, and the most colors.
const DIALS: usize = 3;
const INKS: usize = 2;

/// The colors of the look that a block can have, and what they are called in English. It can have one of its own too.
pub const NAMED: [(Source, &str); 5] = [
    (Source::Accent, Role::Accent.name()),
    (Source::Second, Role::Second.name()),
    (Source::Glow, english!("The light's own color")),
    (Source::Folder, Role::Folder.name()),
    (Source::Window, Role::Window.name()),
];

/// One block of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    kind: BlockKind,
    dials: [i32; DIALS],
    inks: [Source; INKS],
}

/// What is known of a block while its steps are read.
#[derive(Default)]
struct Found {
    dials: [Option<i32>; DIALS],
    inks: [Option<Source>; INKS],
}

impl Found {
    /// The dial `nth` is at `at`. Whether it can be: another step may have said otherwise.
    fn dial(&mut self, nth: usize, at: Option<i32>) -> bool {
        let (Some(slot), Some(at)) = (self.dials.get_mut(nth), at) else {
            return false;
        };
        *slot.get_or_insert(at) == at
    }

    /// Whether `source` can be what stands at `slot` in a block with these `dials`: what it says is noted.
    fn reads(&mut self, slot: Slot, source: Source, dials: &[Dial]) -> bool {
        // The number that stands there four times.
        let one = || match source {
            Source::Num([one, second, third, fourth]) if one == second && one == third && one == fourth => Some(one),
            _ => None,
        };
        let pair = || match source {
            Source::Num([across, down, 0, 0]) => Some((across, down)),
            _ => None,
        };
        let read = |nth: usize, said: Option<i32>| dials.get(nth).zip(said).and_then(|(dial, said)| dial.read(said));
        match slot {
            Slot::Is(always) => always == source,
            Slot::Dial(nth) => self.dial(nth, read(nth, one())),
            Slot::Less(nth) => self.dial(nth, read(nth, one().and_then(i32::checked_neg))),
            Slot::Under(nth) => self.dial(nth, read(nth, one().map(|one| HALF.saturating_sub(one)))),
            Slot::Over(nth) => self.dial(nth, read(nth, one().map(|one| one.saturating_sub(HALF)))),
            Slot::Both(across, down) => pair().is_some_and(|(to_x, to_y)| {
                self.dial(across, read(across, Some(to_x))) && self.dial(down, read(down, Some(to_y)))
            }),
            Slot::Down(nth) => {
                let down = pair().filter(|(across, _)| *across == 0).map(|(_, down)| down);
                self.dial(nth, read(nth, down))
            }
            Slot::Ink(nth) => {
                let Some(ink) = self.inks.get_mut(nth).filter(|_| is_ink(source)) else {
                    return false;
                };
                *ink.get_or_insert(source) == source
            }
        }
    }
}

/// Whether `source` is a color.
fn is_ink(source: Source) -> bool {
    matches!(source, Source::Color(_)) || NAMED.iter().any(|(named, _)| *named == source)
}

impl BlockKind {
    /// What it is about.
    #[must_use]
    pub fn group(self) -> Group {
        self.recipe().group
    }

    /// What it does, in English. Empty where its name says it.
    #[must_use]
    pub fn hint(self) -> &'static str {
        self.recipe().hint
    }

    /// What can be more or less about it.
    #[must_use]
    pub fn dials(self) -> &'static [Dial] {
        self.recipe().dials
    }

    /// How many colors it has.
    #[must_use]
    pub fn inks(self) -> usize {
        self.recipe().inks.len()
    }

    /// How many steps of a program it is.
    #[must_use]
    pub fn steps(self) -> usize {
        self.recipe().steps.len()
    }
}

impl Block {
    /// One that does what `kind` says, as it is to begin with.
    #[must_use]
    pub fn new(kind: BlockKind) -> Self {
        let recipe = kind.recipe();
        let mut dials = [0; DIALS];
        for (slot, dial) in dials.iter_mut().zip(recipe.dials) {
            *slot = dial.usual;
        }
        let mut inks = [Source::Accent; INKS];
        for (slot, ink) in inks.iter_mut().zip(recipe.inks) {
            *slot = *ink;
        }
        Self { kind, dials, inks }
    }

    /// What it does.
    #[must_use]
    pub const fn kind(&self) -> BlockKind {
        self.kind
    }

    /// Where its dial `nth` is.
    #[must_use]
    pub fn dial(&self, nth: usize) -> i32 {
        self.dials.get(nth).copied().unwrap_or_default()
    }

    /// Its color `nth`. `None` where it has none of that number.
    #[must_use]
    pub fn ink(&self, nth: usize) -> Option<Source> {
        self.inks.get(nth).filter(|_| nth < self.kind.inks()).copied()
    }

    /// It with the dial `nth` at `at`, or as near to that as it goes.
    #[must_use]
    pub fn with_dial(mut self, nth: usize, at: i32) -> Self {
        if let (Some(slot), Some(dial)) = (self.dials.get_mut(nth), self.kind.dials().get(nth)) {
            *slot = at.clamp(dial.least, dial.most);
        }
        self
    }

    /// It with `ink` as its color `nth`: one of [`NAMED`], or a color of its own.
    #[must_use]
    pub fn with_ink(mut self, nth: usize, ink: Source) -> Self {
        if nth < self.kind.inks()
            && is_ink(ink)
            && let Some(slot) = self.inks.get_mut(nth)
        {
            *slot = ink;
        }
        self
    }

    /// What stands at `slot` in it.
    fn fills(&self, slot: Slot) -> Source {
        let said = |nth: usize| {
            let dial = self.kind.dials().get(nth);
            dial.map_or(0, |dial| dial.said(self.dial(nth)))
        };
        let four = |one: i32| Source::Num([one; 4]);
        match slot {
            Slot::Is(always) => always,
            Slot::Dial(nth) => four(said(nth)),
            Slot::Less(nth) => four(-said(nth)),
            Slot::Under(nth) => four(HALF - said(nth)),
            Slot::Over(nth) => four(HALF + said(nth)),
            Slot::Both(across, down) => Source::Num([said(across), said(down), 0, 0]),
            Slot::Down(nth) => Source::Num([0, said(nth), 0, 0]),
            Slot::Ink(nth) => self.ink(nth).unwrap_or(Source::Accent),
        }
    }

    /// The steps it is.
    fn steps(&self) -> impl Iterator<Item = Op> + '_ {
        let steps = self.kind.recipe().steps.iter();
        steps.map(|step| Op {
            code: step.code,
            out: step.out,
            takes: step.takes.map(|slot| self.fills(slot)),
        })
    }

    /// The block of this `kind` that `steps` begin with. `None` where they don't.
    fn read(kind: BlockKind, steps: &[Op]) -> Option<Self> {
        let recipe = kind.recipe();
        let steps = steps.get(..recipe.steps.len())?;
        let mut found = Found::default();
        let is_so = steps.iter().zip(recipe.steps).all(|(op, step)| {
            let mut takes = op.takes.iter().zip(step.takes);
            op.code == step.code
                && op.out == step.out
                && takes.all(|(source, slot)| found.reads(slot, *source, recipe.dials))
        });
        if !is_so {
            return None;
        }
        let mut block = Self::new(kind);
        for (slot, at) in block.dials.iter_mut().zip(found.dials) {
            *slot = at.unwrap_or(*slot);
        }
        for (slot, ink) in block.inks.iter_mut().zip(found.inks) {
            *slot = ink.unwrap_or(*slot);
        }
        Some(block)
    }
}

/// What every picture made of blocks begins with: the window's color, and each dot where it is.
const BEGINS: [Op; 2] = [
    Op {
        code: OpCode::Set,
        out: 0,
        takes: [Source::Window, Source::NONE, Source::NONE],
    },
    Op {
        code: OpCode::Set,
        out: 1,
        takes: [Source::P, Source::NONE, Source::NONE],
    },
];

/// The blocks of a picture, in the order in which they are done.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Chain(Vec<Block>);

impl Chain {
    /// The picture that these `blocks` make. `None` where they are more than a program has room for.
    #[must_use]
    pub fn new(blocks: Vec<Block>) -> Option<Self> {
        let chain = Self(blocks);
        program_of(chain.0.iter()).map(|_| chain)
    }

    /// The blocks that `program` is made of. `None` where it was made another way.
    #[must_use]
    pub fn of(program: &ShaderProgram) -> Option<Self> {
        let mut left = program.steps().strip_prefix(&BEGINS)?;
        let mut blocks = Vec::new();
        while !left.is_empty() {
            let all = BlockKind::ALL.iter().filter_map(|kind| Block::read(*kind, left));
            // No two of them are the same steps, but one may be how another begins.
            let block = all.max_by_key(|block| block.kind.steps())?;
            left = left.get(block.kind.steps()..)?;
            blocks.push(block);
        }
        Some(Self(blocks))
    }

    /// Its blocks.
    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.0
    }

    /// How many steps of a program it is.
    #[must_use]
    pub fn steps(&self) -> usize {
        BEGINS.len() + self.0.iter().map(|block| block.kind.steps()).sum::<usize>()
    }

    /// Whether there is room for one more of this `kind`.
    #[must_use]
    pub fn has_room(&self, kind: BlockKind) -> bool {
        self.steps() + kind.steps() <= ShaderProgram::MOST
    }

    /// The program that draws it.
    #[must_use]
    pub fn program(&self) -> ShaderProgram {
        // Whoever made it has seen that there is one.
        program_of(self.0.iter()).unwrap_or_else(|| BackdropPreset::default().program().clone())
    }

    /// It with one more block of this `kind`, as it is to begin with, as the one of the number `at`, or as the last.
    #[must_use]
    pub fn added(&self, at: usize, kind: BlockKind) -> Option<Self> {
        let mut blocks = self.0.clone();
        blocks.insert(at.min(blocks.len()), Block::new(kind));
        Self::new(blocks)
    }

    /// It without the block `nth`.
    #[must_use]
    pub fn removed(&self, nth: usize) -> Self {
        let blocks = self.0.iter().enumerate();
        Self(blocks.filter(|(at, _)| *at != nth).map(|(_, block)| *block).collect())
    }

    /// It with the block `nth` as the one of the number `to`.
    #[must_use]
    pub fn moved(&self, nth: usize, to: usize) -> Self {
        let mut blocks = self.0.clone();
        if nth < blocks.len() {
            let block = blocks.remove(nth);
            blocks.insert(to.min(blocks.len()), block);
        }
        Self(blocks)
    }

    /// It with `block` in the place of the one of the number `nth`. `None` where there is no room for that, or no
    /// such place.
    #[must_use]
    pub fn with(&self, nth: usize, block: Block) -> Option<Self> {
        let mut blocks = self.0.clone();
        *blocks.get_mut(nth)? = block;
        Self::new(blocks)
    }

    /// What there is to see at the block `nth`: the picture as far as that, where it lays on a color. Of any other it
    /// is what the block is about, from the window's color to its accent: where things are, as squared paper that goes
    /// with them, or how much is drawn. `None` where that is more than a program has room for.
    #[must_use]
    pub fn shown(&self, nth: usize) -> Option<ShaderProgram> {
        let so_far = self.0.get(..=nth)?;
        let group = so_far.last()?.kind.group();
        if group == Group::Paint {
            return program_of(so_far.iter());
        }
        let seen = [
            Block::new(BlockKind::Grid),
            Block::new(BlockKind::Paint).with_dial(0, 100),
        ];
        let [paper, paint] = &seen;
        // What was painted before it is over it, and nothing here hangs on that.
        let drawn = so_far.iter().filter(|block| block.kind.group() != Group::Paint);
        let paper = (group == Group::Place).then_some(paper);
        program_of(drawn.chain(paper).chain([paint]))
    }
}

/// The program of `blocks`. `None` where they are more than one has room for.
fn program_of<'a>(blocks: impl Iterator<Item = &'a Block>) -> Option<ShaderProgram> {
    let steps = BEGINS.into_iter().chain(blocks.flat_map(Block::steps));
    ShaderProgram::new(steps.collect()).ok()
}

choice! {
    /// A picture to begin with.
    Start {
        /// Soft clouds that drift.
        // For translators: a picture to begin with, made of blocks: soft clouds of light that drift.
        Clouds "clouds" english!("Clouds of light"),
        /// A sun that goes down over waves.
        // For translators: a picture to begin with, made of blocks: a sun that goes down over the sea.
        Sunset "sunset" english!("Sun over the sea"),
        /// Slices of cells that turn.
        Kaleidoscope "kaleidoscope" english!("Kaleidoscope"),
        /// Beams out of the middle.
        // For translators: a picture to begin with, made of blocks: beams of light out of the middle.
        Beams "beams" english!("Beams of light"),
        /// Lines as on a map of hills.
        // For translators: a picture to begin with, made of blocks: lines as on a map of hills.
        Hills "hills" english!("Map of hills"),
        /// Curtains of light that hang from the top.
        // For translators: a picture to begin with, made of blocks: curtains of light that hang from the top.
        Curtains "curtains" english!("Curtains of light"),
        /// The window's color, and nothing on it.
        // For translators: a picture to begin with, made of blocks: nothing yet.
        Empty "empty" english!("Nothing yet"),
    } default Clouds
}

impl Start {
    /// Its blocks.
    #[must_use]
    pub fn chain(self) -> Chain {
        use BlockKind as K;
        let block = Block::new;
        let all = match self {
            Self::Clouds => vec![
                block(K::Drift).with_dial(0, 5),
                block(K::Swirl).with_dial(0, 60),
                block(K::Clouds).with_dial(0, 14),
                block(K::Paint).with_dial(0, 75),
                block(K::Layer),
                block(K::Drift).with_dial(0, -3).with_dial(1, 2),
                block(K::Clouds).with_dial(0, 9).with_dial(1, 3),
                block(K::Paint).with_dial(0, 45).with_ink(0, Source::Second),
            ],
            Self::Sunset => vec![
                block(K::Slope),
                block(K::Between)
                    .with_ink(0, Source::Window)
                    .with_ink(1, Source::Second),
                block(K::Aside).with_dial(0, 0).with_dial(1, 5),
                block(K::Disk).with_dial(0, 38),
                block(K::Fade).with_dial(0, 62).with_dial(1, 61),
                block(K::Paint).with_dial(0, 100).with_ink(0, Source::Glow),
                block(K::Layer),
                block(K::Wave).with_dial(0, 9).with_dial(1, 2),
                block(K::Tilt).with_dial(0, 90),
                block(K::Stripes).with_dial(0, 14).with_dial(1, 60),
                block(K::Fade).with_dial(0, 60).with_dial(1, 100),
                block(K::Paint).with_dial(0, 60),
            ],
            Self::Kaleidoscope => vec![
                block(K::Spin).with_dial(0, 3),
                block(K::Kaleidoscope).with_dial(0, 8),
                block(K::Swirl).with_dial(0, 45),
                block(K::Cells).with_dial(0, 24),
                block(K::Between)
                    .with_ink(0, Source::Accent)
                    .with_ink(1, Source::Second),
                block(K::Contours).with_dial(0, 4),
                block(K::Light).with_dial(0, 35),
            ],
            Self::Beams => vec![
                block(K::Aside).with_dial(0, 0).with_dial(1, -110),
                block(K::Spin).with_dial(0, 2),
                block(K::Rays).with_dial(0, 16).with_dial(1, 90),
                block(K::Middle).with_dial(0, 190),
                block(K::Light).with_dial(0, 45),
            ],
            Self::Hills => vec![
                block(K::Drift).with_dial(0, 2),
                block(K::Clouds).with_dial(0, 9),
                block(K::Contours),
                block(K::Paint).with_dial(0, 60),
            ],
            Self::Curtains => vec![
                block(K::Drift).with_dial(0, 6),
                block(K::Wave).with_dial(0, 3).with_dial(1, 25),
                block(K::Clouds).with_dial(0, 18),
                block(K::Fade).with_dial(0, 90).with_dial(1, 5),
                block(K::Between)
                    .with_ink(0, Source::Window)
                    .with_ink(1, Source::Accent),
            ],
            Self::Empty => Vec::new(),
        };
        // Each has room: a test sees to it.
        Chain::new(all).unwrap_or_default()
    }
}
