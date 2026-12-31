//! The head over the files in a picture of the window: the folder's picture and its name, what is in it, a chip for
//! each of the commonest kinds, and the line of them all.

use super::brush::{Area, Brush, To, Words};
use super::window::stuck_on_head;
use super::world::World;
use super::{Look, WIDE};
use crate::art::{HeadAt, Lettering, Lines};
use crate::components::pane_head::CHIPS;
use crate::components::pane_head::band::{shares, tone};
use crate::components::pane_head::cover::{region, washed};
use crate::components::pane_head::draw::{Looks, cased};
use crate::components::pane_head::title::ROUND;
use crate::components::status_bar::summary::Category;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{art, t};
use glint_model::format::format_count;
use glint_model::num::nearest_f32;
use glint_model::style::{Head as Style, HeadAlign, HeadCover, HeadEffect, HeadSize};
use gpui_kit::{linear_color_stop, linear_gradient};

/// The room at either end of it.
const PAD: f32 = 12.;
/// How high a chip is, and the one that stands for the others how wide.
const CHIP: f32 = 32.;
const REST: f32 = 40.;
/// The room between two chips.
const APART: f32 = 6.;
/// How thick the line of the kinds is, how far apart its parts are, and how plain.
const LINE: f32 = 2.;
const STRENGTH: f32 = 0.6;

/// How large its parts are, in the window's pixels.
struct Sizes {
    picture: f32,
    title: f32,
    line: f32,
    facts: f32,
    over: f32,
    under: f32,
    gap: f32,
}

impl Sizes {
    fn of(looks: Looks, rem: f32) -> Self {
        // The room round its rows is in quarters of a rem.
        let space = |many: f32| many * rem / 4.;
        Self {
            picture: looks.picture * rem,
            title: looks.title * rem,
            line: looks.line * rem,
            facts: looks.facts.0 * rem,
            over: space(looks.over),
            under: space(looks.under),
            gap: space(looks.gap),
        }
    }
}

/// The head, and what it is drawn with.
struct Head {
    style: Style,
    cover: HeadCover,
    one_line: bool,
    sizes: Sizes,
    heft: FontWeight,
    name: SharedString,
    t: Tokens,
}

/// Draws the head at the top of `room`, whose corners there are `round`. Gives where it ends.
pub(super) fn head(brush: &mut Brush<'_>, room: Area, round: Corners<Pixels>, look: &Look) -> f32 {
    if look.hides.head || look.style().head.size == HeadSize::Hidden {
        return room.y;
    }
    let cover = theme::head_cover(brush.cx);
    region(cover, art::has_banner(brush.cx)).within(|| Head::of(brush, look, room.wide()).draw(brush, room, round))
}

/// How high the head is in a window with room for all of its name.
pub(super) fn tall(brush: &mut Brush<'_>, look: &Look) -> f32 {
    if look.style().head.size == HeadSize::Hidden {
        return 0.;
    }
    Head::of(brush, look, WIDE).tall()
}

impl Head {
    /// The head of `look` in a window that has so much room for it from side to side.
    fn of(brush: &mut Brush<'_>, look: &Look, wide: f32) -> Self {
        let style = look.style().head;
        let looks = Looks::of(style.size, style.size == HeadSize::Small);
        let looks = looks.with_room_for(&look.folder(), wide, brush.window, brush.cx);
        Self {
            style,
            cover: theme::head_cover(brush.cx),
            one_line: looks.one_line,
            sizes: Sizes::of(looks, theme::rem_size(brush.cx).into()),
            heft: looks.heft(brush.cx),
            name: cased(&look.folder(), style.case),
            t: brush.tokens(),
        }
    }

    /// How high it is, without what is round a card.
    fn tall(&self) -> f32 {
        self.sizes.over + self.high() + self.band() + self.sizes.under
    }

    /// How much of that the line of the kinds takes.
    fn band(&self) -> f32 {
        if self.style.band { self.sizes.gap + LINE } else { 0. }
    }

    /// Whether everything in it is in the middle, one under the other. One line stays one.
    fn is_stacked(&self) -> bool {
        self.style.align == HeadAlign::Center && !self.one_line
    }

    /// How high the name is with the facts under it.
    const fn block(&self) -> f32 {
        if self.one_line {
            self.sizes.line
        } else {
            self.sizes.line + self.sizes.facts + 4.
        }
    }

    /// How high its rows are together.
    fn high(&self) -> f32 {
        let of = |there: bool, high: f32| if there { high } else { 0. };
        let (picture, block) = (self.sizes.picture, self.block());
        if self.is_stacked() {
            of(self.style.picture, picture + 8.) + block + of(self.style.chips, CHIP + 8.)
        } else {
            of(self.style.picture, picture + 4.).max(block).max(CHIP)
        }
    }

    fn draw(&self, brush: &mut Brush<'_>, room: Area, round: Corners<Pixels>) -> f32 {
        // A card has some of the sheet round it.
        let (aside, above, below, round) = if self.cover == HeadCover::Card {
            (8., 8., 4., Corners::all(theme::size::RADIUS_SHEET.now()))
        } else {
            (0., 0., 0., round)
        };
        let from = room.y + above;
        let top = from + self.sizes.over;
        let area = Area::new(room.x + aside, from, room.right - aside, from + self.tall());
        let world = World::now();
        self.behind(brush, area, round, world.facts.clone());
        // One line has no room for what is stuck on it.
        if !self.one_line {
            let lines = self.lines(brush, area, top, world.facts.clone());
            let stickers = theme::stickers(brush.cx).clone();
            stuck_on_head(brush, &stickers, area, lines, round);
            if let Some(out) = art::out_of_head(&stickers, HeadAt::Here, brush.cx) {
                brush.put(area, out);
            }
        }
        let (from, to) = (area.x + PAD, area.right - PAD);
        if self.is_stacked() {
            self.stacked(brush, (from, to), top, &world);
        } else {
            self.in_a_row(brush, (from, to), top + self.high() / 2., &world);
        }
        if self.style.band {
            line_of(brush, (from, to), top + self.high() + self.sizes.gap, &world.kinds);
        }
        area.bottom + below
    }

    /// How wide its name is and the `facts` under it, and what stands before them.
    fn taken(&self, brush: &Brush<'_>, facts: SharedString) -> (f32, f32) {
        let before = if self.style.picture {
            self.sizes.picture + 27.
        } else {
            0.
        };
        let name = brush.measured(self.name.clone(), &self.title(brush));
        (before, name.max(brush.measured(facts, &self.facts())))
    }

    /// Where its words are in an `area`, with the `facts` under its name.
    fn lettering(&self, brush: &Brush<'_>, area: Area, facts: SharedString) -> Lettering {
        if self.one_line {
            return Lettering::EVERYWHERE;
        }
        let (before, words) = self.taken(brush, facts);
        let far = match self.style.align {
            HeadAlign::Start => PAD + before + words,
            HeadAlign::Center => words / 2.,
        };
        Lettering::over(self.style.align, far / area.wide().max(1.))
    }

    /// Where its name is on it and the `facts` under that. It is all of `area`, and what is written there begins at `top`.
    fn lines(&self, brush: &Brush<'_>, area: Area, top: f32, facts: SharedString) -> Lines {
        let (before, words) = self.taken(brush, facts);
        let from = match self.style.align {
            HeadAlign::Start => area.x + PAD + before,
            HeadAlign::Center => f32::midpoint(area.x, area.right) - words / 2.,
        };
        let block = self.block();
        let down = match (self.is_stacked(), self.style.picture) {
            (true, true) => top + self.sizes.picture + 8.,
            (true, false) => top,
            (false, _) => top + (self.high() - block) / 2.,
        };
        let block = brush.place(Area::at((from, down), words, block));
        Lines::of(block, brush.place(area), (px(self.sizes.title), px(self.sizes.line)))
    }

    /// What is behind it and the `facts` under its name, over all of its `area`.
    fn behind(&self, brush: &mut Brush<'_>, area: Area, round: Corners<Pixels>, facts: SharedString) {
        let ground = self.t.ground;
        match self.cover {
            HeadCover::None => {}
            HeadCover::Block => brush.ground(area, round, ground),
            HeadCover::Card => {
                brush.shadow(area, round.top_left);
                brush.ground(area, round, ground);
            }
            HeadCover::Scene if art::has_banner(brush.cx) => {
                let (chosen, second) = (theme::scene(brush.cx), theme::second(brush.cx));
                let words = self.lettering(brush, area, facts);
                let settled = theme::settled(brush.cx).clone();
                let corners = brush.turned(round);
                if let Some(banner) = art::banner(chosen, words, &settled, second, corners, brush.cx) {
                    brush.inside(area, |brush| brush.put(area, banner));
                }
            }
            HeadCover::Wash | HeadCover::Scene => {
                let top = washed(self.t.primary, &self.t);
                let down = linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(top.opacity(0.), 1.));
                brush.fill(area, round, down);
            }
        }
        brush.frame(area, art::Frame::Head);
    }

    fn title(&self, brush: &Brush<'_>) -> Words {
        Words::of(self.t.foreground)
            .sized(self.sizes.title)
            .heavy(self.heft)
            .in_font(theme::head_font(brush.cx))
            .spaced(theme::head_tracking(&self.name, brush.cx))
    }

    /// The folder's name at `at`, written as `title` says, with what the theme has under and round the letters of a
    /// head. Colors that run along a name are for the window itself: in a picture of it the name has one.
    fn say_name(&self, brush: &mut Brush<'_>, at: (f32, f32), title: &Words) {
        let (color, far, ways): (Hsla, f32, &[(f32, f32)]) = match theme::head(brush.cx).effect {
            HeadEffect::None | HeadEffect::Gradient => (self.t.foreground, 0., &[]),
            HeadEffect::Shadow => (black().opacity(0.4), 2., &[(0.4, 1.)]),
            HeadEffect::Glow => (self.t.primary.opacity(0.2), 2., &ROUND),
            HeadEffect::Outline => (self.t.background.opacity(1.), 1., &ROUND),
        };
        let copy = title.clone().colored(color);
        for (across, down) in ways {
            // What is read from the right has what is at its right at its left here.
            let across = if brush.mirrored { -across } else { *across };
            brush.say(self.name.clone(), (at.0 + across * far, at.1 + down * far), &copy);
        }
        brush.say(self.name.clone(), at, title);
    }

    fn facts(&self) -> Words {
        Words::of(self.t.muted_foreground).sized(self.sizes.facts)
    }

    /// The folder's picture with the arrow that opens the places, from `x` on.
    fn picture(&self, brush: &mut Brush<'_>, x: f32, middle: f32) {
        let across = self.sizes.picture;
        let folder = art::folder(px(across), theme::folder_tone(brush.cx), None, brush.cx);
        brush.put(Area::at((x, middle - across / 2.), across, across), folder);
        let quiet = self.t.muted_foreground.opacity(0.7);
        brush.sign(IconName::ChevronDown, (x + across + 8., middle), 12., quiet);
    }

    /// All of it in the middle, one under the other.
    fn stacked(&self, brush: &mut Brush<'_>, (from, to): (f32, f32), top: f32, world: &World) {
        let (middle, mut y) = (f32::midpoint(from, to), top);
        let Sizes {
            picture, line, facts, ..
        } = self.sizes;
        if self.style.picture {
            self.picture(brush, middle - picture / 2., y + picture / 2. + 2.);
            y += picture + 8.;
        }
        let title = self.title(brush).to(To::Middle).within(to - from);
        self.say_name(brush, (middle, y + line / 2.), &title);
        let words = self.facts().to(To::Middle).within(to - from);
        brush.say(world.facts.clone(), (middle, y + line + facts / 2. + 2.), &words);
        if self.style.chips {
            self.chips(brush, (from, to), y + self.block() + 8. + CHIP / 2., &world.kinds);
        }
    }

    /// The picture, the name with the facts, and the chips beside each other.
    fn in_a_row(&self, brush: &mut Brush<'_>, (from, to): (f32, f32), middle: f32, world: &World) {
        let Sizes {
            picture, line, facts, ..
        } = self.sizes;
        let (title, quiet) = (self.title(brush), self.facts());
        let before = if self.style.picture { picture + 27. } else { 0. };
        let name_wide = brush.measured(self.name.clone(), &title);
        let facts_wide = brush.measured(world.facts.clone(), &quiet);
        let words = if self.one_line {
            name_wide + 10. + facts_wide
        } else {
            name_wide.max(facts_wide)
        };
        // As much room before the name as after it.
        let start = if self.style.align == HeadAlign::Center {
            from + ((to - from - before - words) / 2. - PAD).max(0.)
        } else {
            from
        };
        if self.style.picture {
            self.picture(brush, start, middle);
        }
        let x = start + before;
        let title = title.within(to - x);
        if self.one_line {
            self.say_name(brush, (x, middle), &title);
            let (at, room) = (x + name_wide + 10., to - x - name_wide - 10.);
            if room > 60. {
                brush.say(world.facts.clone(), (at, middle + 1.5), &quiet.within(room));
            }
        } else {
            let top = middle - self.block() / 2.;
            self.say_name(brush, (x, top + line / 2.), &title);
            brush.say(
                world.facts.clone(),
                (x, top + line + facts / 2. + 2.),
                &quiet.within(to - x),
            );
        }
        if self.style.chips {
            self.chips(brush, (x + words + PAD, to), middle, &world.kinds);
        }
    }

    /// As many chips as there is room for, and one for the others: at the end of it, or in the middle where everything is.
    fn chips(&self, brush: &mut Brush<'_>, (from, to): (f32, f32), middle: f32, kinds: &[Category]) {
        let name = Words::of(self.t.muted_foreground).sized(12.);
        let count = Words::of(self.t.muted_foreground.opacity(0.75)).sized(12.).to(To::End);
        let widths: Vec<f32> = kinds
            .iter()
            .take(CHIPS)
            .map(|kind| {
                let said = [t!(kind.group.name), format_count(kind.count).into()];
                46. + said.map(|said| brush.measured(said, &name)).iter().sum::<f32>()
            })
            .collect();
        let all = |shown: usize| {
            let of_kinds = widths[..shown].iter().map(|wide| wide + APART).sum::<f32>();
            of_kinds + if shown < kinds.len() { REST } else { -APART }
        };
        let Some(shown) = (1..=widths.len()).rev().find(|shown| all(*shown) <= to - from) else {
            return;
        };
        let mut x = if self.is_stacked() {
            f32::midpoint(from, to) - all(shown) / 2.
        } else {
            to - all(shown)
        };
        for (kind, wide) in kinds.iter().zip(&widths).take(shown) {
            let chip = Area::round((x + wide / 2., middle), *wide, CHIP);
            self.chip(brush, chip);
            brush.fill(Area::round((x + 16., middle), 8., 8.), px(4.), tone(kind));
            brush.say(t!(kind.group.name), (x + 26., middle), &name);
            brush.say(format_count(kind.count), (chip.right - PAD, middle), &count);
            x += wide + APART;
        }
        if shown < kinds.len() {
            let middle_of_it = (x + REST / 2., middle);
            self.chip(brush, Area::round(middle_of_it, REST, CHIP));
            let left = t!("+{n}", n = kinds.len() - shown);
            brush.say(left, middle_of_it, &name.to(To::Middle));
        }
    }

    /// The box of a chip. Over a picture it has the ground of the files under it.
    fn chip(&self, brush: &mut Brush<'_>, chip: Area) {
        let round = theme::size::RADIUS_PILL.now();
        if self.cover == HeadCover::Scene && art::has_banner(brush.cx) {
            brush.fill(chip, round, self.t.background);
        }
        brush.lined(chip, round, self.t.accent.opacity(0.6), self.t.stroke);
    }
}

/// The line under the head: how much there is of each kind.
fn line_of(brush: &mut Brush<'_>, (from, to): (f32, f32), y: f32, kinds: &[Category]) {
    let round = theme::size::RADIUS_PILL.now();
    let room = to - from - LINE * nearest_f32(kinds.len().saturating_sub(1));
    let mut x = from;
    for (kind, share) in kinds.iter().zip(shares(kinds)) {
        let wide = room * share;
        let color = tone(kind).opacity(STRENGTH);
        brush.fill(Area::at((x, y), wide, LINE), round, color);
        x += wide + LINE;
    }
}
