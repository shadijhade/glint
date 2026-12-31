//! The toolbar in a picture of the window, at the edge of the files it was put at, and what the window's foot says.

use super::brush::{Area, Brush, To, Words};
use super::window::{Plan, corners};
use super::world::World;
use super::{Files, Look};
use crate::kit::joined::{part_fill, strip_fill};
use crate::kit::prelude::*;
use crate::theme::glass::Pane;
use crate::theme::{self, Ground, Region, size};
use crate::{art, t};
use glint_model::num::nearest_f32;
use glint_model::style::{Bar, BarAlign, BarAt, BarEdge, BarPart, BarShape, BarWords, SheetShape};

/// The room at either end of the toolbar, between two buttons, and between two groups of them.
const PAD: f32 = 7.;
const APART: f32 = 2.;
const GROUPS_APART: f32 = 11.;
/// How high it is where it floats.
const HIGH: f32 = 40.;
/// How far from the side of the files it is.
const ASIDE: f32 = 8.;
/// How wide each of the signs is that choose how the files are shown.
const VIEW: f32 = 24.;
/// How often it can give way to less room.
const STEPS: u8 = 6;
/// The step that never comes.
const NEVER: u8 = u8::MAX;

/// A button of it.
#[derive(Clone, Copy)]
struct Button {
    sign: IconName,
    /// What it says, in English.
    word: Option<&'static str>,
    /// Whether a menu opens from it.
    more: bool,
    /// Which part of the toolbar it is in. A part can be left out.
    part: Option<BarPart>,
    /// The step at which it is gone, and the one at which it says nothing any more.
    gone: u8,
    silent: u8,
}

impl Button {
    const fn sign(sign: IconName, gone: u8) -> Self {
        Self {
            sign,
            word: None,
            more: false,
            part: None,
            gone,
            silent: NEVER,
        }
    }

    const fn says(self, word: &'static str) -> Self {
        Self {
            word: Some(word),
            ..self
        }
    }

    const fn opens(self, silent: u8) -> Self {
        Self {
            more: true,
            silent,
            ..self
        }
    }

    const fn of(self, part: BarPart) -> Self {
        Self {
            part: Some(part),
            ..self
        }
    }
}

/// The signs that choose how the files are shown: together they are one of the buttons.
const VIEWS: [IconName; 4] = [
    IconName::List,
    IconName::LayoutGrid,
    IconName::LayoutTemplate,
    IconName::Columns3,
];

/// The toolbar's buttons in their groups.
const GROUPS: [&[Button]; 5] = [
    &[Button::sign(IconName::FolderPlus, NEVER)
        .says("New folder")
        .opens(4)
        .of(BarPart::New)],
    &[
        Button::sign(IconName::Scissors, 6),
        Button::sign(IconName::Copy, 6),
        Button::sign(IconName::ClipboardPaste, 6).of(BarPart::Paste),
        Button::sign(IconName::PenLine, 6),
        Button::sign(IconName::Trash, 6),
    ],
    &[Button::sign(IconName::Wrench, NEVER)
        .says("Tools")
        .opens(5)
        .of(BarPart::Tools)],
    &[
        Button::sign(IconName::List, 3).of(BarPart::Views),
        Button::sign(IconName::LayoutDashboard, 2)
            .says("Disk usage")
            .of(BarPart::Disk),
        Button::sign(IconName::HardDrive, 2)
            .says("Folder sizes")
            .of(BarPart::Disk),
        Button::sign(IconName::Command, 1)
            .says("Command palette")
            .of(BarPart::Palette),
    ],
    &[Button::sign(IconName::SlidersHorizontal, NEVER).says("View").opens(5)],
];

/// A button as it is shown.
struct Shown {
    button: Button,
    word: Option<SharedString>,
    group: usize,
    wide: f32,
}

impl Shown {
    fn new(brush: &Brush<'_>, group: usize, button: Button, word: Option<SharedString>) -> Self {
        let more = if button.more { 22. } else { 0. };
        let wide = match &word {
            _ if button.part == Some(BarPart::Views) => VIEW * nearest_f32(VIEWS.len()) + 6.,
            Some(word) => 44. + brush.measured(word.clone(), &Words::of(black())) + more,
            None if button.more => 52.,
            None => 32.,
        };
        Self {
            button,
            word,
            group,
            wide,
        }
    }

    /// How far it is from the one `before` it.
    const fn off(&self, before: Option<&Self>) -> f32 {
        match before {
            None => 0.,
            Some(before) if before.group == self.group => APART,
            Some(_) => GROUPS_APART,
        }
    }
}

/// The buttons that are there after so many `steps` of giving way.
fn shown(brush: &Brush<'_>, bar: Bar, steps: u8) -> Vec<Shown> {
    let groups = GROUPS.iter().enumerate();
    let all = groups.flat_map(|(group, buttons)| buttons.iter().map(move |button| (group, *button)));
    let there = |button: &Button| steps < button.gone && !button.part.is_some_and(|part| bar.hides.has(part));
    all.filter(|(_, button)| there(button))
        .map(|(group, button)| {
            let says = bar.words == BarWords::Auto && steps < button.silent;
            let word = button.word.filter(|_| says).map(|word| t!(word));
            Shown::new(brush, group, button, word)
        })
        .collect()
}

/// How wide a toolbar of these `buttons` is.
fn across(buttons: &[Shown]) -> f32 {
    let mut before = None;
    let mut wide = 2. * PAD;
    for button in buttons {
        wide += button.off(before) + button.wide;
        before = Some(button);
    }
    wide
}

/// The toolbar, which says that `files` are shown so, and the words beside it or at the foot. While it is hidden there are
/// only the words.
pub(super) fn toolbar(brush: &mut Brush<'_>, plan: &Plan, look: &Look, files: Files) {
    let (bar, dock) = (look.style().bar, plan.bar);
    let is_apart = theme::sheet(brush.cx) == SheetShape::Islands;
    // Between islands it is on the window itself.
    let around = if is_apart { Region::Window } else { Region::Sheet };
    let Some(at) = look.bar_at() else {
        return around.within(|| foot(brush, look, (plan.sheet.x, plan.sheet.right), 0., plan.foot));
    };
    let under_address = at == BarAt::Rows;
    let own = Region::of_bar(look.style(), brush.cx);
    // At the foot of a wide window the words there keep their room beside it.
    let kept = if bar.edge == BarEdge::Top {
        0.
    } else {
        (dock.wide() - 480.).clamp(0., 320.)
    };
    let room = dock.wide() - 13. - kept;
    let buttons = (0..STEPS)
        .map(|steps| shown(brush, bar, steps))
        .find(|buttons| across(buttons) <= room)
        .unwrap_or_else(|| shown(brush, bar, STEPS));
    let wide = across(&buttons);
    let x = match bar.align {
        BarAlign::Start => dock.x + ASIDE,
        BarAlign::Center => f32::midpoint(dock.x, dock.right) - wide / 2.,
        BarAlign::End => dock.right - ASIDE - wide,
    };
    let island = Area::round((x + wide / 2., dock.middle()), wide, HIGH);
    // A flat one without a color of its own is on what is round it.
    let on = if bar.shape == BarShape::Flat && own != Region::Bar && !under_address {
        around
    } else {
        own
    };
    on.within(|| {
        // Under the address it is on what that is on.
        if bar.shape != BarShape::Strip || !under_address {
            ground(brush, plan, island, bar);
        }
        drawn(brush, island, &buttons, usize::from(files == Files::Tiles));
    });
    let is_strip = bar.shape == BarShape::Strip && bar.edge == BarEdge::Bottom;
    let words = if is_strip { own } else { around };
    let (from, to, between) = match (bar.edge, bar.align) {
        (BarEdge::Top, _) => (plan.sheet.x, plan.sheet.right, 0.),
        (BarEdge::Bottom, BarAlign::Start) => (island.right, dock.right, 0.),
        (BarEdge::Bottom, BarAlign::Center) => (dock.x, dock.right, wide),
        (BarEdge::Bottom, BarAlign::End) => (dock.x, island.x, 0.),
    };
    words.within(|| foot(brush, look, (from, to), between, plan.foot));
}

/// What the toolbar is on: a strip from side to side, a bar of its own, or nothing.
fn ground(brush: &mut Brush<'_>, plan: &Plan, island: Area, bar: Bar) {
    let t = brush.tokens();
    let has_own = Region::now() == Region::Bar;
    let round = size::RADIUS_BAR.now().min(px(HIGH / 2.));
    match bar.shape {
        BarShape::Strip if theme::sheet(brush.cx) == SheetShape::Islands => {
            let (round, fill) = (size::RADIUS_SHEET.now(), part_fill(brush.cx));
            raised(brush, plan.bar, round, fill, t.stroke);
        }
        BarShape::Strip => {
            let is_top = bar.edge == BarEdge::Top;
            // It is a part of the sheet, and has the corners of that it is at.
            let (sheet, none) = (corners(brush, plan), px(0.));
            let (round, y) = if is_top {
                let top = Corners {
                    bottom_left: none,
                    bottom_right: none,
                    ..sheet
                };
                (top, plan.bar.bottom - 1.)
            } else {
                let foot = Corners {
                    top_left: none,
                    top_right: none,
                    ..sheet
                };
                (foot, plan.bar.y)
            };
            let fill = strip_fill(brush.cx);
            brush.cut(theme::Cornered::Bar, |brush| brush.ground(plan.bar, round, fill));
            // A theme's frame round the toolbar is its line.
            if !brush.frame(plan.bar, art::Frame::Bar) {
                brush.rule((plan.bar.x, y), plan.bar.wide(), t.stroke);
            }
        }
        BarShape::Floating => {
            let fill = if has_own { t.ground } else { Ground::plain(t.popover) };
            raised(brush, island, round, fill, t.stroke);
        }
        BarShape::Flat if has_own => brush.cut(theme::Cornered::Bar, |brush| brush.ground(island, round, t.ground)),
        BarShape::Flat => {}
    }
}

/// A toolbar that lies on what is under it, in `area`: of glass, or with its shadow, its `fill` and the `line` round it,
/// which the theme's frame for a toolbar is where it has one.
fn raised(brush: &mut Brush<'_>, area: Area, round: Pixels, fill: Ground, line: Hsla) {
    let is_glass = brush.cut(theme::Cornered::Bar, |brush| {
        if brush.glass(area, round, Pane::Bar, fill.middle()) {
            return true;
        }
        brush.shadow(area, round);
        brush.ground(area, round, fill);
        false
    });
    if !brush.frame(area, art::Frame::Bar) && !is_glass {
        brush.cut(theme::Cornered::Bar, |brush| {
            brush.ruled(area, round, Edges::all(px(1.)), line);
        });
    }
}

/// The buttons on the toolbar. The files are shown as the `view`th of [`VIEWS`] says.
fn drawn(brush: &mut Brush<'_>, island: Area, buttons: &[Shown], view: usize) {
    let (t, middle) = (brush.tokens(), island.middle());
    let mut x = island.x + PAD;
    let mut before = None;
    for shown in buttons {
        let off = shown.off(before);
        x += off;
        if off > APART {
            brush.post((x - 6., middle - 10.), 20., t.border);
        }
        if shown.button.part == Some(BarPart::Views) {
            views(brush, Area::round((x + shown.wide / 2., middle), shown.wide, 28.), view);
        } else {
            button(brush, shown, (x, middle));
        }
        x += shown.wide;
        before = Some(shown);
    }
}

/// The signs that choose how the files are shown, the `chosen`th of which is.
fn views(brush: &mut Brush<'_>, area: Area, chosen: usize) {
    let t = brush.tokens();
    let round = size::RADIUS_BAR_BUTTON.now();
    brush.fill(area, round, t.foreground.opacity(0.06));
    let on = Area::at((nearest_f32(chosen).mul_add(VIEW, area.x + 2.), area.y + 2.), 26., 24.);
    brush.fill(on, (round - px(1.)).max(px(0.)), t.primary.opacity(0.16));
    for (nth, sign) in VIEWS.into_iter().enumerate() {
        let color = if nth == chosen { t.primary } else { t.muted_foreground };
        let x = area.x + 15. + nearest_f32(nth) * VIEW;
        brush.sign(sign, (x, area.middle()), 14., color);
    }
}

fn button(brush: &mut Brush<'_>, shown: &Shown, (x, middle): (f32, f32)) {
    let (t, button) = (brush.tokens(), shown.button);
    // Those with a sign alone are for what is selected, and stand back.
    let color = if button.word.is_some() {
        t.foreground
    } else {
        t.muted_foreground
    };
    let at = if shown.word.is_some() || button.more { 18. } else { 16. };
    brush.sign(button.sign, (x + at, middle), 16., color);
    if let Some(word) = &shown.word {
        brush.say(word.clone(), (x + 34., middle), &Words::of(t.foreground));
    }
    if button.more {
        let quiet = t.foreground.opacity(0.7);
        brush.sign(IconName::ChevronDown, (x + shown.wide - 14., middle), 12., quiet);
    }
}

/// What the foot of the files says between `x` and `right`: what is there and selected at its start, and how fast it
/// was there at its end. Each has half of the room that is left beside what is so wide and `between` them, and says
/// less where that is little.
fn foot(brush: &mut Brush<'_>, look: &Look, (x, right): (f32, f32), between: f32, middle: f32) {
    let (t, world) = (brush.tokens(), World::now());
    let side = (right - x - between) / 2. - 24.;
    let quiet = Words::of(t.muted_foreground).sized(12.);
    let words = quiet.clone().within(side);
    let (x, right) = (x + 16., right - 16.);
    if side >= 240. {
        brush.say(world.counts.clone(), (x, middle), &words);
    } else if side >= 56. && brush.is_narrow() {
        brush.say(world.selected.clone(), (x, middle), &words);
    } else if side >= 56. {
        brush.say(world.selected.clone(), (x, middle - 8.), &words);
        brush.say(world.size.clone(), (x, middle + 8.), &words.sized(11.));
    }
    let wide = if look.is_timed && side >= 128. {
        brush.say(world.shown.clone(), (right, middle), &quiet.to(To::End)) + 4.
    } else {
        0.
    };
    brush.sign(IconName::Zap, (right - wide - 6., middle), 12., t.muted_foreground);
}
