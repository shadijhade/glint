//! A drawing of one's own, made by hand ([`look::Surface::Pad`]): the scene behind the window, a sign for folders, a frame
//! round a part, or any other that a look can have.
//!
//! - `board` is what is drawn on, in the panel or large over the window,
//! - `hands` what the pointer and the keys do there,
//! - `rows` the tools, and all that is chosen about them.
//!
//! What is drawn is in the look as soon as the pointer lets go. What the look gets under the same name from elsewhere, such
//! as from the page's code, is one more step of the drawing, and is gone on with.
//!
//! [`look::Surface::Pad`]: glint_model::plugins::look::Surface::Pad

mod board;
mod hands;
mod rows;

pub(super) use board::Large;

use super::{Bench, Dial, slider};
use crate::components::settings::mixer::Mixer;
use crate::kit::prelude::*;
use crate::{state, t, theme};
use board::Cuts;
use glint_model::num::saturating_u8;
use glint_model::style::craft::pad::{self, Area, Board, Corner, Dye, Hand, Paint, Shape, Steps, Symmetry, Tool};
use glint_model::style::craft::snap::Snap;
use glint_model::style::{Drawing, Drawings};
use glint_model::wallpaper::Percent;
use hands::Held;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

actions!(
    glint_pad,
    [
        /// Takes back what was done last on the drawing.
        TakeBack,
        /// Does again what was taken back.
        DoAgain,
    ]
);

/// The key context of what is drawn on. It is inside that of the window, where the same keys take back what was done to
/// files.
const CONTEXT: &str = "DrawingPad";

/// The keys of the pad are bound in this app.
struct Bound;

impl Global for Bound {}

fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("ctrl-z", TakeBack, Some(CONTEXT)),
        KeyBinding::new("ctrl-y", DoAgain, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-z", DoAgain, Some(CONTEXT)),
    ]);
}

/// It is drawn on over the window now, or not any more.
pub(super) struct Enlarged;

/// What there was on the board at a time, and what the look had of it.
#[derive(Clone, Debug, PartialEq)]
struct Step {
    board: Rc<Board>,
    drawing: Option<Drawing>,
}

impl Step {
    /// What the look has as `name`, taken apart.
    fn of(name: &str, drawing: Option<Drawing>) -> Self {
        let board = drawing.as_ref().map_or_else(|| Board::named(name), Drawing::apart);
        Self {
            board: Rc::new(board),
            drawing,
        }
    }
}

/// Which of the two a color is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Of {
    /// What shapes are filled with.
    #[default]
    Fill,
    /// What lines are drawn in.
    Line,
}

/// A number about what is drawn with.
struct Amount {
    slot: &'static str,
    name: fn() -> SharedString,
    ends: (i32, i32),
    unit: &'static str,
    get: fn(&Pad) -> i32,
    set: fn(&mut Pad, i32),
}

/// The slots of the numbers.
const TIMES: &str = "pad-times";
const CORNERS: &str = "pad-corners";
const ROUND: &str = "pad-round";
const THICK: &str = "pad-thick";
const MUCH: &str = "pad-much";

static AMOUNTS: [Amount; 5] = [
    Amount {
        slot: TIMES,
        // For translators: the name of a slider: how many times what is drawn is there again, turned round the middle.
        name: || t!("How many times round"),
        ends: (*Symmetry::TIMES.start() as i32, *Symmetry::TIMES.end() as i32),
        unit: "",
        get: |pad| pad.hand.times.into(),
        set: |pad, at| pad.hand.times = saturating_u8(at),
    },
    Amount {
        slot: CORNERS,
        // For translators: the name of a slider: how many corners a polygon has, or how many points a star.
        name: || t!("How many corners"),
        ends: (*pad::Figure::CORNERS.start() as i32, *pad::Figure::CORNERS.end() as i32),
        unit: "",
        get: |pad| pad.hand.corners.into(),
        set: |pad, at| pad.hand.corners = saturating_u8(at),
    },
    Amount {
        slot: ROUND,
        // For translators: the name of a slider: how round the corners of a rectangle are that is drawn.
        name: || t!("How round its corners are"),
        ends: (0, 100),
        unit: "%",
        get: |pad| pad.hand.round.get().into(),
        set: |pad, at| pad.hand.round = Percent::new(saturating_u8(at)),
    },
    Amount {
        slot: THICK,
        name: || t!("Thickness"),
        ends: (1, 100),
        unit: "",
        get: |pad| pad.hand.thick.get().into(),
        set: |pad, at| pad.hand.thick = Percent::new(saturating_u8(at)),
    },
    Amount {
        slot: MUCH,
        name: || t!("Opacity"),
        ends: (5, 100),
        unit: "%",
        get: |pad| pad.paint().map_or(100, |paint| paint.much.get().into()),
        set: |pad, at| {
            if let Some(paint) = pad.paint_mut() {
                paint.much = Percent::new(saturating_u8(at));
            }
        },
    },
];

/// The block.
pub(in crate::plugins::page) struct Pad {
    bench: Bench,
    /// What the drawing is called in the look.
    name: String,
    /// All that was done to it, with what it is now.
    steps: Steps<Step>,
    /// The control that the last step was made with. What it does next is one with that.
    by: Option<&'static str>,
    tool: Tool,
    hand: Hand,
    /// Which color is chosen.
    of: Of,
    /// The shape that is changed, by its number.
    chosen: Option<usize>,
    /// What the pointer holds.
    held: Option<Held>,
    /// What the board is like with what is being drawn on it, which isn't in the look yet.
    live: Option<Rc<Board>>,
    /// The corners of a path, as far as they are set.
    corners: Vec<Corner>,
    /// The lines that what is moved is on.
    snap: Snap,
    /// The cell of the grid that the keyboard is on.
    cell: pad::Cell,
    /// What a color of its own is mixed in.
    mixing: Option<(Entity<Mixer>, Subscription)>,
    amounts: Vec<Dial>,
    /// Why what was done last isn't in the look.
    refusal: Option<SharedString>,
    is_large: bool,
    keyboard: FocusHandle,
    /// Where the board was drawn last.
    area: Rc<Cell<Bounds<Pixels>>>,
    cuts: Rc<RefCell<Cuts>>,
    _heard: [Subscription; 2],
}

impl EventEmitter<Enlarged> for Pad {}

impl Pad {
    /// One for the drawing that the look has as `name`, or will have.
    pub(super) fn new(name: String, bench: Bench, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let amounts = AMOUNTS.iter().map(|amount| {
            let ends = (amount.ends.0, amount.ends.0, amount.ends.1);
            let moved = |this: &mut Self, at: i32, cx: &mut Context<Self>| {
                (amount.set)(this, at);
                this.dresses(Some(amount.slot), cx);
            };
            slider(amount.slot, (amount.name)(), ends, amount.unit, moved, cx)
        });
        let amounts = amounts.collect();
        let heard = [
            cx.observe_global_in::<theme::GlintTheme>(window, |_, _, cx| cx.notify()),
            cx.observe_global_in::<state::UiState>(window, |this, _, cx| this.shows(cx)),
        ];
        let first = Step::of(&name, state::settings(cx).style.drawings.get(&name).cloned());
        let mut this = Self {
            bench,
            name,
            hand: Hand::usual(first.board.view),
            tool: Tool::default(),
            steps: Steps::new(first),
            by: None,
            of: Of::default(),
            chosen: None,
            held: None,
            live: None,
            corners: Vec::new(),
            snap: Snap::default(),
            cell: (0, 0),
            mixing: None,
            amounts,
            refusal: None,
            is_large: false,
            keyboard: cx.focus_handle().tab_stop(true),
            area: Rc::default(),
            cuts: Rc::default(),
            _heard: heard,
        };
        if let Some(count) = pad::count_in(&this.now()) {
            // It is drawn in pixels, and goes on like that.
            (this.hand.count, this.tool) = (count, Tool::Pixels);
        }
        this.stands(cx);
        this
    }

    /// Whether it is for the drawing that is called `name`.
    pub(super) fn is_of(&self, name: &str) -> bool {
        self.name == name
    }

    /// Whether it is drawn on over the window.
    pub(super) const fn is_large(&self) -> bool {
        self.is_large
    }

    /// The drawing as the last step left it.
    fn now(&self) -> Rc<Board> {
        self.steps.now().board.clone()
    }

    /// What is seen on the board.
    fn seen(&self) -> Rc<Board> {
        self.live.clone().unwrap_or_else(|| self.now())
    }

    /// The board with one more shape on it.
    fn with(&self, shape: Shape) -> Board {
        let mut board = Board::clone(&self.now());
        board.put(shape);
        board
    }

    /// The look can have another drawing by this name: then that is what is gone on with.
    fn shows(&mut self, cx: &mut Context<Self>) {
        let there = state::settings(cx).style.drawings.get(&self.name);
        if there == self.steps.now().drawing.as_ref() {
            return;
        }
        let step = Step::of(&self.name, there.cloned());
        if let Some(count) = pad::count_in(&step.board) {
            self.hand.count = count;
        }
        self.steps.goes(step);
        self.by = None;
        self.begins_anew(cx);
    }

    /// Nothing of what is on the board is chosen or held.
    fn begins_anew(&mut self, cx: &mut Context<Self>) {
        self.chosen = None;
        self.held = None;
        self.live = None;
        self.corners.clear();
        self.snap = Snap::default();
        self.refusal = None;
        cx.notify();
    }

    /// The drawing is `board` from now on, in the look too. What `by` the same control is done again is one step.
    fn goes(&mut self, board: Board, by: Option<&'static str>, cx: &mut Context<Self>) {
        self.live = None;
        match board.drawing() {
            Ok(drawing) => self.steps_to(
                Step {
                    board: Rc::new(board),
                    drawing,
                },
                by,
                cx,
            ),
            Err(error) => self.refusal = Some(error.to_string().into()),
        }
        cx.notify();
    }

    fn steps_to(&mut self, step: Step, by: Option<&'static str>, cx: &mut Context<Self>) {
        let drawings = &state::settings(cx).style.drawings;
        let is_more = step.drawing.is_some() && drawings.get(&self.name).is_none();
        if is_more && drawings.iter().count() >= Drawings::MOST {
            self.refusal = Some(t!("There is no room for another drawing"));
            return;
        }
        self.refusal = None;
        if by.is_some() && by == self.by {
            self.steps.go(true);
        }
        self.by = by;
        self.steps.goes(step);
        self.writes(cx);
    }

    /// The look has the drawing as it is now. One that it had none of before is seen from then on.
    fn writes(&self, cx: &mut Context<Self>) {
        let (name, drawing) = (&self.name, self.steps.now().drawing.clone());
        let there = state::settings(cx).style.drawings.get(name);
        if there == drawing.as_ref() {
            return;
        }
        let is_new = there.is_none();
        self.bench.changes(
            |style| {
                style.drawings = style.drawings.with(name, drawing);
                if is_new {
                    pad::show(style, name);
                }
            },
            cx,
        );
    }

    /// Takes the last step back, or does it again. A path loses the corner first that was set last.
    fn goes_back(&mut self, back: bool, cx: &mut Context<Self>) {
        if back && self.corners.pop().is_some() {
            self.sets_path(cx);
        } else if self.steps.go(back) {
            self.by = None;
            self.begins_anew(cx);
            self.writes(cx);
        }
    }

    /// `drawing` takes the place of what there is.
    fn takes_in(&mut self, drawing: Drawing, cx: &mut Context<Self>) {
        self.begins_anew(cx);
        self.steps_to(Step::of(&self.name, Some(drawing)), None, cx);
        if let Some(count) = pad::count_in(&self.now()) {
            self.hand.count = count;
        }
    }

    /// Draws with `tool` from now on.
    fn takes(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.ends_path(false, cx);
        self.chosen = None;
        self.tool = tool;
        cx.notify();
    }

    /// It is drawn on over the window, or in the panel again.
    fn enlarges(&mut self, is_large: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_large = is_large;
        window.focus(&self.keyboard, cx);
        cx.emit(Enlarged);
        cx.notify();
    }

    /// Escape: what is being drawn is gone, or no shape is chosen any more, or it is no longer drawn on over the window.
    /// Whether there was any of it.
    pub(super) fn lets_go(&mut self, cx: &mut Context<Self>) -> bool {
        let is_drawn = self.held.take().is_some() || !self.corners.is_empty();
        if is_drawn {
            self.corners.clear();
            self.live = None;
            self.snap = Snap::default();
        } else if self.chosen.take().is_none() {
            if !std::mem::take(&mut self.is_large) {
                return false;
            }
            cx.emit(Enlarged);
        }
        cx.notify();
        true
    }

    /// The shape of this number is the one that is changed, and what is drawn next looks like it.
    fn choose(&mut self, nth: Option<usize>, cx: &mut Context<Self>) {
        let board = self.now();
        let shape = nth.and_then(|nth| board.shapes.get(nth));
        self.chosen = nth.filter(|_| shape.is_some());
        self.by = None;
        if let Some(shape) = shape {
            (self.hand.fill, self.hand.line) = (shape.fill, shape.line);
            if shape.line.is_some() {
                self.hand.thick = Hand::share_of(shape.thick, board.view);
                self.hand.ends = shape.ends;
            }
            self.of = if shape.fill.is_some() { Of::Fill } else { Of::Line };
            self.mixing = None;
        }
        self.stands(cx);
        cx.notify();
    }

    /// Makes `change` to the shape that is chosen.
    fn change(&mut self, by: Option<&'static str>, change: impl FnOnce(&mut Shape), cx: &mut Context<Self>) {
        let mut board = Board::clone(&self.now());
        if let Some(shape) = self.chosen.and_then(|nth| board.shapes.get_mut(nth)) {
            change(shape);
            self.goes(board, by, cx);
        }
    }

    /// Something was chosen about what is drawn next: the shape that is chosen looks like that too. What `by` the same
    /// control is chosen again and again, such as by a slider that is dragged, is one step.
    fn dresses(&mut self, by: Option<&'static str>, cx: &mut Context<Self>) {
        let hand = self.hand;
        if self.chosen.is_some() && !by.is_some_and(|by| [TIMES, CORNERS, ROUND].contains(&by)) {
            let thick = hand.thick_in(self.now().view);
            self.change(
                by,
                |shape| {
                    (shape.fill, shape.line) = (hand.fill, hand.line);
                    if hand.line.is_some() {
                        (shape.thick, shape.ends) = (thick, hand.ends);
                    }
                },
                cx,
            );
        }
        self.stands(cx);
        cx.notify();
    }

    /// The color that is chosen: that of shapes, or that of lines.
    const fn paint(&self) -> Option<Paint> {
        match self.of {
            Of::Fill => self.hand.fill,
            Of::Line => self.hand.line,
        }
    }

    const fn paint_mut(&mut self) -> Option<&mut Paint> {
        match self.of {
            Of::Fill => self.hand.fill.as_mut(),
            Of::Line => self.hand.line.as_mut(),
        }
    }

    /// Shapes are filled with `dye`, or lines drawn in it, or neither has any color.
    fn dyes(&mut self, dye: Option<Dye>, by: Option<&'static str>, cx: &mut Context<Self>) {
        let much = self.paint().map_or(Percent::ALL, |paint| paint.much);
        let paint = dye.map(|dye| Paint { dye, much });
        // A shape that has neither would be gone.
        let other = match self.of {
            Of::Fill => self.hand.line,
            Of::Line => self.hand.fill,
        };
        if paint.is_none() && other.is_none() {
            return;
        }
        match self.of {
            Of::Fill => self.hand.fill = paint,
            Of::Line => self.hand.line = paint,
        }
        self.dresses(by, cx);
    }

    /// The sliders are where what is drawn with has them.
    fn stands(&self, cx: &mut Context<Self>) {
        for (dial, amount) in self.amounts.iter().zip(&AMOUNTS) {
            dial.stands((amount.get)(self), cx);
        }
    }

    /// The box that says something of the whole drawing: where the sign goes, or the middle of a frame.
    fn boxed(&self) -> Option<Area> {
        let board = self.seen();
        if let Some(mark) = board.mark {
            return Some(mark.area);
        }
        Drawings::is_frame(&self.name).then(|| board.middle.unwrap_or_else(|| board.usual_middle()).area)
    }

    /// The board with that box elsewhere.
    fn with_box(&self, area: Area) -> Board {
        let mut board = Board::clone(&self.now());
        if let Some(mark) = &mut board.mark {
            mark.area = area;
        } else {
            let middle = board.middle.unwrap_or_else(|| board.usual_middle());
            board.middle = Some(pad::Middle { area, ..middle });
        }
        board
    }
}
