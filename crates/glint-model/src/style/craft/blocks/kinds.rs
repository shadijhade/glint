//! What each block does: the steps that it is, and what of them there is to choose.

use super::super::super::shader::{OpCode, Source};
use super::{BlockKind, Dial, Group, Recipe, Slot, Step};
use crate::english;
use std::f64::consts::{PI, TAU};

/// The picture so far, where the dot is, how much of what is drawn is at it, and what a block works out on its way.
const PICTURE: Slot = register(0);
const PLACE: Slot = register(1);
const MUCH: Slot = register(2);
const WAY: Slot = register(3);
const ASIDE: Slot = register(4);
/// What a step says that it doesn't take.
const NONE: Slot = Slot::Is(Source::NONE);

/// A degree, in radians.
const DEGREE: f64 = PI / 180.;

const fn register(nth: u8) -> Slot {
    Slot::Is(Source::Reg(nth))
}

/// This number, in thousandths.
const fn number(one: i32) -> Slot {
    Slot::Is(Source::Num([one; 4]))
}

/// This point, in thousandths.
const fn point(across: i32, down: i32) -> Slot {
    Slot::Is(Source::Num([across, down, 0, 0]))
}

const fn step(code: OpCode, out: u8, takes: [Slot; 3]) -> Step {
    Step { code, out, takes }
}

const fn dial(name: &'static str, (least, usual, most): (i32, i32, i32), unit: &'static str, each: f64) -> Dial {
    Dial {
        name,
        least,
        most,
        usual,
        unit,
        each,
    }
}

const fn recipe(
    group: Group,
    hint: &'static str,
    dials: &'static [Dial],
    inks: &'static [Source],
    steps: &'static [Step],
) -> Recipe {
    Recipe {
        group,
        hint,
        dials,
        inks,
        steps,
    }
}

/// How strong a color is laid on.
const fn strength(usual: i32) -> Dial {
    dial(english!("Strength"), (1, usual, 100), "%", 0.01)
}

/// How soft the edges of a line are.
// For translators: the name of a slider: how soft the edges of the stripes in a drawing are.
const SOFTNESS: Dial = dial(english!("Softness"), (1, 50, 100), "%", 0.01);

static LAYER: Recipe = recipe(
    Group::Place,
    english!("What is there stays, and what comes is drawn over it"),
    &[],
    &[],
    &[step(OpCode::Set, 1, [Slot::Is(Source::P), NONE, NONE])],
);

static DRIFT: Recipe = recipe(
    Group::Place,
    english!("On and on, as clouds do"),
    &[
        // For translators: the name of a slider: how fast something moves from left to right.
        dial(english!("Speed across"), (-100, 10, 100), "", 0.01),
        // For translators: the name of a slider: how fast something moves from the top to the bottom.
        dial(english!("Speed down"), (-100, 0, 100), "", 0.01),
    ],
    &[],
    &[
        step(OpCode::Mul, 3, [Slot::Is(Source::Time), Slot::Both(0, 1), NONE]),
        step(OpCode::Sub, 1, [PLACE, WAY, NONE]),
    ],
);

static SPIN: Recipe = recipe(
    Group::Place,
    "",
    // For translators: the name of a slider: how far something turns in a second.
    &[dial(english!("Turn in a second"), (-90, 6, 90), "°", DEGREE)],
    &[],
    &[
        step(OpCode::Mul, 3, [Slot::Is(Source::Time), Slot::Dial(0), NONE]),
        step(OpCode::Rotate, 1, [PLACE, WAY, NONE]),
    ],
);

static TILT: Recipe = recipe(
    Group::Place,
    "",
    &[dial(english!("Which way"), (0, 45, 359), "°", DEGREE)],
    &[],
    &[step(OpCode::Rotate, 1, [PLACE, Slot::Dial(0), NONE])],
);

static ZOOM: Recipe = recipe(
    Group::Place,
    "",
    &[dial(english!("Size"), (10, 200, 400), "%", 0.01)],
    &[],
    &[step(OpCode::Div, 1, [PLACE, Slot::Dial(0), NONE])],
);

static ASIDE_BY: Recipe = recipe(
    Group::Place,
    "",
    &[
        // For translators: the name of a slider: how far something is moved to the right.
        dial(english!("Across"), (-200, 40, 200), "%", 0.01),
        // For translators: the name of a slider: how far something is moved down.
        dial(english!("Down"), (-200, 0, 200), "%", 0.01),
    ],
    &[],
    &[step(OpCode::Sub, 1, [PLACE, Slot::Both(0, 1), NONE])],
);

static KALEIDOSCOPE: Recipe = recipe(
    Group::Place,
    english!("Folded into slices round the middle"),
    // For translators: the name of a slider: how many slices a kaleidoscope has.
    &[dial(english!("Slices"), (2, 6, 24), "", 1.)],
    &[],
    &[step(OpCode::Fold, 1, [PLACE, Slot::Dial(0), NONE])],
);

static SWIRL: Recipe = recipe(
    Group::Place,
    english!("Pulled about, as ink in water"),
    // For translators: the name of a slider: how strongly something is stirred.
    &[dial(english!("How much"), (0, 50, 200), "%", 0.01)],
    &[],
    &[step(OpCode::Warp, 1, [PLACE, Slot::Dial(0), NONE])],
);

static WAVE: Recipe = recipe(
    Group::Place,
    english!("Up and down on its way across"),
    &[
        // For translators: the name of a slider: how many stripes, rings, dots or waves there are.
        dial(english!("How many"), (1, 4, 30), "", 1.),
        // For translators: the name of a slider: how high waves are.
        dial(english!("How high"), (0, 20, 100), "%", 0.01),
    ],
    &[],
    &[
        // What is across is down a quarter of a turn on, and there it goes up and down.
        step(OpCode::Rotate, 3, [PLACE, number(1571), NONE]),
        step(OpCode::Mul, 3, [WAY, Slot::Dial(0), NONE]),
        step(OpCode::Sin, 3, [WAY, NONE, NONE]),
        step(OpCode::Mul, 3, [WAY, Slot::Down(1), NONE]),
        step(OpCode::Add, 1, [PLACE, WAY, NONE]),
    ],
);

/// How far something goes with the pointer or with the files.
// For translators: the name of a slider: how far something goes along with the pointer or with the files.
const HOW_FAR: Dial = dial(english!("How far"), (-100, 30, 100), "%", 0.02);

static POINTER: Recipe = recipe(
    Group::Place,
    "",
    &[HOW_FAR],
    &[],
    &[
        step(OpCode::Sub, 3, [Slot::Is(Source::Pointer), point(500, 500), NONE]),
        step(OpCode::Mul, 3, [WAY, Slot::Dial(0), NONE]),
        step(OpCode::Sub, 1, [PLACE, WAY, NONE]),
    ],
);

static SCROLL: Recipe = recipe(
    Group::Place,
    english!("When they are scrolled"),
    &[HOW_FAR],
    &[],
    &[
        step(OpCode::Mul, 3, [Slot::Is(Source::Scroll), Slot::Dial(0), NONE]),
        step(OpCode::Add, 1, [PLACE, WAY, NONE]),
    ],
);

static CLOUDS: Recipe = recipe(
    Group::Shape,
    "",
    &[
        // For translators: the name of a slider: how fine a drawing is: at the end of it there are many small shapes.
        dial(english!("How fine"), (1, 15, 100), "", 0.1),
        // For translators: the name of a slider: how much there is to see in clouds, from smooth to rich.
        dial(english!("Detail"), (1, 4, 5), "", 1.),
    ],
    &[],
    &[
        step(OpCode::Fbm, 2, [PLACE, Slot::Dial(0), Slot::Dial(1)]),
        step(OpCode::Smoothstep, 2, [number(300), number(750), MUCH]),
    ],
);

static CELLS: Recipe = recipe(
    Group::Shape,
    "",
    &[dial(english!("How fine"), (1, 30, 200), "", 0.1)],
    &[],
    &[step(OpCode::Worley, 2, [PLACE, Slot::Dial(0), NONE])],
);

static STRIPES: Recipe = recipe(
    Group::Shape,
    "",
    &[dial(english!("How many"), (1, 6, 60), "", PI), SOFTNESS],
    &[],
    &[
        step(OpCode::Mul, 3, [PLACE, Slot::Dial(0), NONE]),
        step(OpCode::Sin, 3, [WAY, NONE, NONE]),
        step(OpCode::Pick, 3, [WAY, number(0), NONE]),
        step(OpCode::Smoothstep, 2, [Slot::Less(1), Slot::Dial(1), WAY]),
    ],
);

static RINGS: Recipe = recipe(
    Group::Shape,
    "",
    &[dial(english!("How many"), (1, 5, 60), "", PI), SOFTNESS],
    &[],
    &[
        step(OpCode::Length, 3, [PLACE, NONE, NONE]),
        step(OpCode::Mul, 3, [WAY, Slot::Dial(0), NONE]),
        step(OpCode::Sin, 3, [WAY, NONE, NONE]),
        step(OpCode::Smoothstep, 2, [Slot::Less(1), Slot::Dial(1), WAY]),
    ],
);

static RAYS: Recipe = recipe(
    Group::Shape,
    "",
    &[dial(english!("How many"), (1, 12, 60), "", TAU), SOFTNESS],
    &[],
    &[
        step(OpCode::Polar, 3, [PLACE, NONE, NONE]),
        step(OpCode::Pick, 3, [WAY, number(1000), NONE]),
        step(OpCode::Mul, 3, [WAY, Slot::Dial(0), NONE]),
        step(OpCode::Sin, 3, [WAY, NONE, NONE]),
        step(OpCode::Smoothstep, 2, [Slot::Less(1), Slot::Dial(1), WAY]),
    ],
);

static DISK: Recipe = recipe(
    Group::Shape,
    "",
    &[
        dial(english!("Size"), (1, 40, 200), "%", 0.01),
        dial(english!("Softness"), (1, 3, 100), "%", 0.01),
    ],
    &[],
    &[
        step(OpCode::Circle, 3, [PLACE, number(0), Slot::Dial(0)]),
        step(OpCode::Smoothstep, 2, [Slot::Dial(1), number(0), WAY]),
    ],
);

static GRID: Recipe = recipe(
    Group::Shape,
    "",
    &[
        dial(english!("How many"), (1, 8, 60), "", 0.5),
        // For translators: the name of a slider: how wide the lines of a drawing are.
        dial(english!("Width of the lines"), (1, 6, 50), "%", 0.01),
    ],
    &[],
    &[
        step(OpCode::Mul, 3, [PLACE, Slot::Dial(0), NONE]),
        step(OpCode::Fract, 3, [WAY, NONE, NONE]),
        step(OpCode::Box, 3, [WAY, point(500, 500), point(500, 500)]),
        step(OpCode::Smoothstep, 2, [Slot::Less(1), number(0), WAY]),
    ],
);

static DOTS: Recipe = recipe(
    Group::Shape,
    "",
    &[
        dial(english!("How many"), (1, 8, 60), "", 0.5),
        dial(english!("Size"), (1, 25, 70), "%", 0.01),
    ],
    &[],
    &[
        step(OpCode::Mul, 3, [PLACE, Slot::Dial(0), NONE]),
        step(OpCode::Fract, 3, [WAY, NONE, NONE]),
        step(OpCode::Circle, 3, [WAY, point(500, 500), Slot::Dial(1)]),
        step(OpCode::Smoothstep, 2, [number(50), number(0), WAY]),
    ],
);

static SLOPE: Recipe = recipe(
    Group::Shape,
    "",
    &[dial(english!("Which way"), (0, 0, 359), "°", DEGREE)],
    &[],
    &[
        step(OpCode::Rotate, 3, [PLACE, Slot::Dial(0), NONE]),
        step(OpCode::Pick, 3, [WAY, number(1000), NONE]),
        step(OpCode::Smoothstep, 2, [number(-1000), number(1000), WAY]),
    ],
);

static HARDER: Recipe = recipe(
    Group::Change,
    "",
    &[dial(english!("Softness"), (1, 15, 50), "%", 0.01)],
    &[],
    &[step(OpCode::Smoothstep, 2, [Slot::Under(0), Slot::Over(0), MUCH])],
);

static TURNED: Recipe = recipe(
    Group::Change,
    english!("Most of it is where there was least"),
    &[],
    &[],
    &[step(OpCode::Sub, 2, [number(1000), MUCH, NONE])],
);

static CONTOURS: Recipe = recipe(
    Group::Change,
    english!("As those that tell how high the land is"),
    &[
        dial(english!("How many"), (1, 8, 30), "", 1.),
        dial(english!("Width of the lines"), (1, 10, 50), "%", 0.01),
    ],
    &[],
    &[
        step(OpCode::Mul, 3, [MUCH, Slot::Dial(0), NONE]),
        step(OpCode::Fract, 3, [WAY, NONE, NONE]),
        step(OpCode::Circle, 3, [WAY, point(500, 500), number(0)]),
        step(OpCode::Smoothstep, 2, [Slot::Dial(1), number(0), WAY]),
    ],
);

static STEPS: Recipe = recipe(
    Group::Change,
    english!("As layers of cut paper"),
    &[dial(english!("How many"), (2, 5, 12), "", 1.)],
    &[],
    &[
        step(OpCode::Mul, 3, [MUCH, Slot::Dial(0), NONE]),
        step(OpCode::Fract, 4, [WAY, NONE, NONE]),
        step(OpCode::Sub, 3, [WAY, ASIDE, NONE]),
        step(OpCode::Div, 2, [WAY, Slot::Dial(0), NONE]),
    ],
);

static FADE: Recipe = recipe(
    Group::Change,
    english!("From where all of it is to where nothing is left"),
    &[
        // For translators: the name of a slider: how far down the window nothing is left of a drawing.
        dial(english!("Nothing at"), (0, 80, 100), "%", 0.01),
        // For translators: the name of a slider: how far down the window all of a drawing is there.
        dial(english!("All of it at"), (0, 10, 100), "%", 0.01),
    ],
    &[],
    &[
        step(OpCode::Pick, 3, [Slot::Is(Source::Uv), number(1000), NONE]),
        step(OpCode::Smoothstep, 3, [Slot::Dial(0), Slot::Dial(1), WAY]),
        step(OpCode::Mul, 2, [MUCH, WAY, NONE]),
    ],
);

static MIDDLE: Recipe = recipe(
    Group::Change,
    "",
    &[dial(english!("Size"), (10, 100, 300), "%", 0.01)],
    &[],
    &[
        step(OpCode::Length, 3, [Slot::Is(Source::P), NONE, NONE]),
        step(OpCode::Smoothstep, 3, [Slot::Dial(0), number(0), WAY]),
        step(OpCode::Mul, 2, [MUCH, WAY, NONE]),
    ],
);

static PULSE: Recipe = recipe(
    Group::Change,
    "",
    &[dial(english!("Speed"), (1, 20, 100), "", 0.05)],
    &[],
    &[
        step(OpCode::Mul, 3, [Slot::Is(Source::Time), Slot::Dial(0), NONE]),
        step(OpCode::Sin, 3, [WAY, NONE, NONE]),
        step(OpCode::Smoothstep, 3, [number(-1500), number(1000), WAY]),
        step(OpCode::Mul, 2, [MUCH, WAY, NONE]),
    ],
);

static PAINT: Recipe = recipe(
    Group::Paint,
    "",
    &[strength(80)],
    &[Source::Accent],
    &[
        step(OpCode::Mul, 3, [MUCH, Slot::Dial(0), NONE]),
        step(OpCode::Mix, 0, [PICTURE, Slot::Ink(0), WAY]),
    ],
);

static LIGHT: Recipe = recipe(
    Group::Paint,
    "",
    &[strength(50)],
    &[Source::Glow],
    &[
        step(OpCode::Mul, 3, [MUCH, Slot::Dial(0), NONE]),
        step(OpCode::Mul, 3, [WAY, Slot::Ink(0), NONE]),
        step(OpCode::Add, 0, [PICTURE, WAY, NONE]),
    ],
);

static BETWEEN: Recipe = recipe(
    Group::Paint,
    "",
    &[strength(100)],
    &[Source::Accent, Source::Second],
    &[
        step(OpCode::Mix, 4, [Slot::Ink(0), Slot::Ink(1), MUCH]),
        step(OpCode::Mix, 0, [PICTURE, ASIDE, Slot::Dial(0)]),
    ],
);

static RAINBOW: Recipe = recipe(
    Group::Paint,
    "",
    &[
        // For translators: the name of a slider: at which color a rainbow begins.
        dial(english!("Begins at"), (0, 0, 99), "%", 0.01),
        // For translators: the name of a slider: how often a rainbow goes through all its colors.
        dial(english!("How often"), (10, 100, 400), "%", 0.01),
        strength(60),
    ],
    &[],
    &[
        step(OpCode::Add, 3, [MUCH, Slot::Dial(0), NONE]),
        // Red, green and blue come a third of the way after each other.
        step(
            OpCode::Palette,
            4,
            [WAY, Slot::Is(Source::Num([0, 667, 333, 0])), Slot::Dial(1)],
        ),
        step(OpCode::Mix, 0, [PICTURE, ASIDE, Slot::Dial(2)]),
    ],
);

impl BlockKind {
    /// What a block of this kind is.
    pub(super) const fn recipe(self) -> &'static Recipe {
        match self {
            Self::Layer => &LAYER,
            Self::Drift => &DRIFT,
            Self::Spin => &SPIN,
            Self::Tilt => &TILT,
            Self::Zoom => &ZOOM,
            Self::Aside => &ASIDE_BY,
            Self::Kaleidoscope => &KALEIDOSCOPE,
            Self::Swirl => &SWIRL,
            Self::Wave => &WAVE,
            Self::Pointer => &POINTER,
            Self::Scroll => &SCROLL,
            Self::Clouds => &CLOUDS,
            Self::Cells => &CELLS,
            Self::Stripes => &STRIPES,
            Self::Rings => &RINGS,
            Self::Rays => &RAYS,
            Self::Disk => &DISK,
            Self::Grid => &GRID,
            Self::Dots => &DOTS,
            Self::Slope => &SLOPE,
            Self::Harder => &HARDER,
            Self::Turned => &TURNED,
            Self::Contours => &CONTOURS,
            Self::Steps => &STEPS,
            Self::Fade => &FADE,
            Self::Middle => &MIDDLE,
            Self::Pulse => &PULSE,
            Self::Paint => &PAINT,
            Self::Light => &LIGHT,
            Self::Between => &BETWEEN,
            Self::Rainbow => &RAINBOW,
        }
    }
}
