//! A theme as the cover of a record: its art over all of it, and its name in its own letters. No one has to say what of
//! the art is seen: a drawing for a head is kept at its end as in a window, and a scene covers all of it.

mod stuck;

use super::brush::{Area, Brush, Words};
use super::head;
use super::window::{itself, stuck, stuck_of, stuck_on_head};
use super::{Files, Look, NAMED, shelf};
use crate::art::{self, Part};
use crate::components::pane_head::cover::region;
use crate::components::pane_head::draw::{Looks, cased};
use crate::kit::prelude::*;
use crate::theme::{self, Region};
use glint_model::num::{nearest_f32, saturating_i16, saturating_u16};
use glint_model::style::{HeadCover, HeadSize, Motif, SidebarAt, Spot, StickOn, Sticker, Stickers};
use stuck::{Clear, Stuck, clear_of, taken_on_stage};

/// The smallest a name is made before its end is left out.
const SMALLEST: f32 = 17.;
/// How high a line of it is for its letters.
const LINE: f32 = 1.08;
/// How much larger the letters have to be with a word to a line for the name to be broken, and how many words it can have.
const WORTH: f32 = 1.25;
const WORDS: usize = 3;

/// From how many times as wide as a cover on something goes along the head it is for.
const ALONG: f32 = 3.;
/// How high something on a head is at the least to be on a cover too, unless it goes along the head. What is smaller is
/// a note to something there, which has another place here.
const NOTED: u16 = 14;

/// How much of a cover the lines of a name take at the most.
const NAMES: f32 = 0.62;
/// How much of the room beside them there is under them.
const UNDER: f32 = 0.25;

/// From how plain on something is looked at, in percent. What is fainter lies under everything.
const PLAIN: u8 = 60;
/// How much of the room under the name what stands there takes at the least and at the most, and how much of its width what
/// lies there.
const STANDS: std::ops::RangeInclusive<f32> = 0.5..=0.9;
const LIES: f32 = 0.8;

/// How a cover is laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Format {
    /// The room round what is written on it.
    pad: f32,
    /// The largest letters of the name.
    largest: f32,
    /// Something else stands on it: the name keeps to one line in the room over that, and nothing else is on it.
    is_stage: bool,
}

impl Format {
    const POSTER: Self = Self {
        pad: 16.,
        largest: 58.,
        is_stage: false,
    };

    /// How `files` lays one out, where it is one.
    pub(super) fn of(files: Files) -> Option<Self> {
        match files {
            Files::Cover => Some(Self::POSTER),
            Files::Stage { far } => Some(Self {
                pad: f32::from(far),
                largest: 84.,
                is_stage: true,
            }),
            Files::List | Files::Tiles | Files::Behind => None,
        }
    }
}

/// What covers it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Art {
    /// The theme's drawing for a head.
    Head,
    /// The window's scene, or else the window's color with what is on it.
    Window,
    /// The color of the head.
    Block,
}

impl Art {
    fn of(cx: &App) -> Self {
        if art::has_head_drawing(cx) {
            Self::Head
        } else if theme::scene(cx).is_none()
            && matches!(theme::head_cover(cx), HeadCover::Block | HeadCover::Card)
            && theme::stands_apart(Region::Cover, cx)
        {
            Self::Block
        } else {
            Self::Window
        }
    }

    /// The part of the window whose colors it has.
    fn region(self, cx: &App) -> Region {
        match self {
            Self::Head => region(theme::head_cover(cx), true),
            Self::Window => Region::Window,
            Self::Block => Region::Cover,
        }
    }
}

/// How much of the end of a stage so `wide` a figure of the theme takes that is worn. `None` where it has none there.
pub fn figure_on_stage(wide: f32, cx: &App) -> Option<f32> {
    let is_there = Art::of(cx) == Art::Head && theme::head(cx).size != HeadSize::Hidden;
    let on_head = |sticker: &&Sticker| sticker.is_on(StickOn::Head);
    let all: Vec<Sticker> = theme::stickers(cx).iter().filter(on_head).cloned().collect();
    taken_on_stage(&all, wide, cx).filter(|_| is_there)
}

/// Draws it over all of the picture, whose corners are so `round`.
pub(super) fn cover(brush: &mut Brush<'_>, round: Pixels, look: &Look, format: Format) {
    let (all, round) = (brush.all(), Corners::all(round));
    let art = Art::of(brush.cx);
    let on = art.region(brush.cx);
    let mut on_head = on.within(|| on_its_head(brush, look, format));
    let hung = if art == Art::Head {
        on_head.take_hung()
    } else {
        Vec::new()
    };
    let title = on.within(|| {
        // A figure needs the room there is under it.
        let is_free = !format.is_stage && !on_head.has_figure();
        Title::beside(brush, all, look, format, if is_free { &hung } else { &[] })
    });
    let words = title.words_on(all, format);
    // What hangs over the drawing, and a figure before it, were drawn for its end.
    let part = if format.is_stage || on_head.has_figure() || !hung.is_empty() {
        Part::End
    } else {
        Part::Fullest
    };
    let poster = |brush: &mut Brush<'_>, t: &theme::Tokens| {
        let round = brush.turned(round);
        art::poster(part, words, t, theme::second(brush.cx), round, brush.cx)
    };
    match art {
        Art::Window => {
            itself(brush, look.style().sidebar == SidebarAt::Start, round, poster);
            if !format.is_stage {
                stuck(brush, all, StickOn::Window, round);
            }
        }
        Art::Head | Art::Block => on.within(|| {
            let ground = brush.tokens().ground;
            brush.fill(all, round, ground.paint());
            let t = theme::settled(brush.cx).clone();
            if let Some(poster) = poster(brush, &t) {
                brush.put(all, poster);
            }
        }),
    }
    let under = Area::new(all.x, title.foot, all.right, all.bottom);
    let below = Corners {
        top_left: px(0.),
        top_right: px(0.),
        ..round
    };
    on.within(|| {
        let lines = art::Lines::only(brush.place(title.place(all, format)), brush.place(all));
        stuck_on_head(brush, &hung, all, lines, round);
        // A figure has all the room there is, and beside the others there is none for more on a low one.
        let is_full = on_head.has_figure() || (!on_head.is_empty() && under.high() < under.wide() * 0.9);
        if !format.is_stage {
            if art != Art::Head {
                let lying = lying(theme::stickers(brush.cx), under, brush.cx);
                stuck_of(brush, &lying, under, StickOn::Files, below);
            }
            let on_head = on_head.under(under, brush.cx);
            stuck_of(brush, &on_head, under, StickOn::Head, below);
        }
        if art != Art::Head && !format.is_stage && !is_full {
            match standing(theme::stickers(brush.cx), under, format.pad, brush.cx) {
                Some(it) => stuck_of(brush, std::slice::from_ref(&it), under, it.on, below),
                None => folder(brush, under, format.pad),
            }
        }
        title.write(brush, all, format);
    });
}

/// What is stuck on the head of `look`, but for notes. All that hangs from the top hangs on a stage, where nothing else of it
/// is.
fn on_its_head(brush: &mut Brush<'_>, look: &Look, format: Format) -> Stuck {
    let has_head = look.style().head.size != HeadSize::Hidden;
    let stickers = if has_head {
        theme::stickers(brush.cx).clone()
    } else {
        Stickers::default()
    };
    let high = if format.is_stage {
        f32::INFINITY
    } else {
        head::tall(brush, look)
    };
    let wide = brush.wide;
    let on_head = stickers
        .iter()
        .filter(|sticker| sticker.is_on(StickOn::Head) && is_no_note(sticker, wide, brush.cx))
        .cloned();
    Stuck::on_head(on_head.collect(), high, brush.cx)
}

/// `sticker` in a `room` that is narrower than any head it was drawn for: a little smaller where some of it would be cut off.
/// One that goes along all of a head is meant to be.
fn fitted(sticker: &Sticker, room: Area, cx: &App) -> Sticker {
    let fits = if goes_along(sticker, room.wide(), cx) {
        1.
    } else {
        let high = measured(sticker, cx).1 + f32::from(sticker.y.max(0));
        (room.wide() / across(sticker, cx).max(1.))
            .min(room.high() / high.max(1.))
            .min(1.)
    };
    let near = |from: i16| saturating_i16(f32::from(from) * fits);
    scaled(sticker, fits, (near(sticker.x), near(sticker.y)))
}

/// Whether `sticker` goes along all of a head, which a cover so `wide` shows a part of.
fn goes_along(sticker: &Sticker, wide: f32, cx: &App) -> bool {
    across(sticker, cx) > wide * ALONG
}

/// Whether `sticker`, which is on a head, is on a cover so `wide` too.
fn is_no_note(sticker: &Sticker, wide: f32, cx: &App) -> bool {
    sticker.size >= NOTED || goes_along(sticker, wide, cx)
}

/// How far `sticker` reaches from the side it is at.
fn across(sticker: &Sticker, cx: &App) -> f32 {
    f32::from(art::sides_of(sticker, cx).width) + f32::from(sticker.x.max(0))
}

/// What of `stickers` lies faint under the files, as large as there is a `room` for. The folder would stand on the words.
fn lying(stickers: &Stickers, room: Area, cx: &App) -> Vec<Sticker> {
    let lies = |sticker: &&Sticker| {
        sticker.on == StickOn::Files && sticker.strength.get() < PLAIN && !matches!(sticker.draw, Motif::Words(_))
    };
    let lay = |sticker: &Sticker| {
        let (wide, high) = measured(sticker, cx);
        let times = (room.wide() * LIES / wide).min(room.high() / high).min(1.);
        let near = |from: i16| saturating_i16(f32::from(from) * times);
        scaled(sticker, times, (near(sticker.x), near(sticker.y)))
    };
    stickers.iter().filter(lies).map(lay).collect()
}

/// What of `stickers` stands in the folder's place, at the foot of a `room`: the largest drawing among the files, in the
/// sidebar or over all of the window, as large as there is room for. What hangs from the top there would hang from nothing
/// here.
fn standing(stickers: &Stickers, room: Area, pad: f32, cx: &App) -> Option<Sticker> {
    let stands = |sticker: &&Sticker| {
        matches!(sticker.on, StickOn::Files | StickOn::Sidebar | StickOn::Top)
            && sticker.at.at().1 != 0
            && sticker.strength.get() >= PLAIN
            && !matches!(sticker.draw, Motif::Words(_))
    };
    let sticker = stickers.iter().filter(stands).max_by_key(|sticker| sticker.size)?;
    let (wide, high) = measured(sticker, cx);
    let share = (wide / (room.wide() - pad * 2.).max(1.)).max(high / room.high().max(1.));
    let near = |from: i16| from.clamp(-saturating_i16(pad), saturating_i16(pad));
    Some(Sticker {
        at: Spot::of((sticker.at.at().0, 2)),
        ..scaled(
            sticker,
            share.clamp(*STANDS.start(), *STANDS.end()) / share,
            (near(sticker.x), near(sticker.y)),
        )
    })
}

/// How wide and how high `sticker` is, which is something.
fn measured(sticker: &Sticker, cx: &App) -> (f32, f32) {
    let sides = art::sides_of(sticker, cx);
    (f32::from(sides.width).max(1.), f32::from(sides.height).max(1.))
}

/// `sticker` so many `times` as large, and so far `from` its place.
fn scaled(sticker: &Sticker, times: f32, from: (i16, i16)) -> Sticker {
    Sticker {
        x: from.0,
        y: from.1,
        size: saturating_u16((f32::from(sticker.size) * times).floor()),
        // It was made to fit here.
        room: 0,
        ..sticker.clone()
    }
}

/// The folder, large, at the foot of its `room`.
fn folder(brush: &mut Brush<'_>, room: Area, pad: f32) {
    let across = (room.wide() * 0.42).min(room.high() * 0.56);
    if across < 24. {
        return;
    }
    let folder = art::folder(px(across), theme::folder_tone(brush.cx), None, brush.cx);
    let corner = (room.right - pad - across, room.bottom - pad * 0.75 - across);
    brush.put(Area::at(corner, across, across), folder);
}

/// The theme's name, at the top or under what hangs from there.
struct Title {
    lines: Vec<SharedString>,
    words: Words,
    /// How wide the longest line is, and how high each.
    wide: f32,
    high: f32,
    /// Where the first begins, and where what is under them does.
    top: f32,
    foot: f32,
}

impl Title {
    /// It in `area`, as large as there is room for: with a word to a line where that makes it much larger, if it has no more
    /// than so many `words`.
    fn of(brush: &Brush<'_>, area: Area, look: &Look, format: Format, words_at_most: usize) -> Self {
        /// What it is measured at.
        const AT: f32 = 40.;
        let name = cased(&look.name, look.style().head.case);
        let color = brush.tokens().foreground;
        let words = Words::of(color)
            .sized(AT)
            .heavy(Looks::of(HeadSize::Large, false).heft(brush.cx))
            .in_font(theme::head_font(brush.cx));
        if name.is_empty() {
            return Self {
                lines: Vec::new(),
                words,
                wide: 0.,
                high: 0.,
                top: area.y,
                foot: area.y,
            };
        }
        // Letters are a little wider at one size than at another.
        let room = area.wide() - format.pad * 2.;
        let room = if format.is_stage {
            // The name leaves the end to a figure there, or to what stands there else.
            let taken = figure_on_stage(area.wide(), brush.cx).map(|taken| taken.min(room / 2.));
            room - taken.unwrap_or_else(|| shelf(room))
        } else {
            room
        };
        let largest = |lines: usize| {
            let share = NAMES / (LINE * nearest_f32(lines.max(1)));
            format.largest.min(area.high() * share.min(0.3))
        };
        let widest = |lines: &[SharedString]| {
            let wide = |line: &SharedString| brush.measured(line.clone(), &words);
            lines.iter().map(wide).fold(1_f32, f32::max)
        };
        let fits = |lines: &[SharedString]| (room * 0.97 / widest(lines) * AT).min(largest(lines.len()));
        let broken: Vec<SharedString> = name.split_whitespace().map(|word| word.to_owned().into()).collect();
        let whole = vec![name];
        let (size, size_broken) = (fits(&whole), fits(&broken));
        let breaks = !format.is_stage && (2..=words_at_most).contains(&broken.len());
        let (lines, size) = if breaks && size_broken > size * WORTH {
            (broken, size_broken)
        } else {
            (whole, size)
        };
        // A whole one, as each size of letters is drawn and kept.
        let size = size.max(SMALLEST).floor();
        let (wide, high) = ((widest(&lines) * size / AT).min(room), size * LINE);
        // On a stage it is in the middle of the room it has, whatever size its letters have.
        let (top, foot) = if format.is_stage {
            (area.y + (NAMED - high) / 2., area.y + NAMED)
        } else {
            let top = area.y + format.pad;
            (top, top + high * nearest_f32(lines.len()) + format.pad * UNDER)
        };
        Self {
            lines,
            words: words.sized(size).within(room),
            wide,
            high,
            top,
            foot,
        }
    }

    /// [`Self::of`], where nothing of what is `hung` on `area` is behind it if there is room for it there: with all of the
    /// name on one line if that has some.
    fn beside(brush: &Brush<'_>, area: Area, look: &Look, format: Format, hung: &[Sticker]) -> Self {
        let title = Self::of(brush, area, look, format, WORDS);
        let clear = |title: &Self| clear_of(hung, title.place(area, format), area, brush.cx);
        match clear(&title) {
            Clear::Is => title,
            Clear::From(top) => title.moved(top, format),
            Clear::Nowhere => {
                let whole = Self::of(brush, area, look, format, 1);
                match clear(&whole) {
                    Clear::From(top) => whole.moved(top, format),
                    Clear::Is | Clear::Nowhere => title,
                }
            }
        }
    }

    /// It where it begins at `top`.
    fn moved(self, top: f32, format: Format) -> Self {
        let high = self.high * nearest_f32(self.lines.len());
        let foot = top + high + format.pad * UNDER;
        Self { top, foot, ..self }
    }

    /// Where its lines are on `area`.
    fn place(&self, area: Area, format: Format) -> Area {
        let high = self.high * nearest_f32(self.lines.len());
        Area::at((area.x + format.pad, self.top), self.wide, high)
    }

    /// The part of `area` where there are words, as shares of it.
    fn words_on(&self, area: Area, format: Format) -> Bounds<f32> {
        let (wide, high) = (area.wide().max(1.), area.high().max(1.));
        // What is over it is near it, unless something hangs there.
        let from = if self.top > area.y + format.pad && !format.is_stage {
            self.top / high
        } else {
            0.
        };
        let far = size((self.wide + format.pad) / wide, self.foot / high - from);
        Bounds::new(point(0., from), far)
    }

    fn write(self, brush: &mut Brush<'_>, area: Area, format: Format) {
        let mut middle = self.top + self.high / 2.;
        for line in self.lines {
            brush.say(line, (area.x + format.pad, middle), &self.words);
            middle += self.high;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::while_drawing;
    use super::super::{SHAPE, Settings, WIDE, within};
    use super::*;
    use crate::art::{Clock, Pictures, Small};
    use crate::testing;
    use glint_model::wallpaper::Percent;
    use gpui_kit::TestAppContext;

    /// The name `name` on a cover that is so `wide` and laid out as `format` says, and all of the cover.
    fn title(name: &'static str, wide: f32, format: Format, cx: &mut TestAppContext) -> (Title, Area) {
        while_drawing(cx, move |window, cx| {
            let look = Look::of_settings(&Settings::default(), name.into(), false, cx);
            let place = Bounds::new(Point::default(), size(px(wide), px(wide * SHAPE)));
            let small = Small {
                place,
                times: 1.,
                clock: Clock::default(),
            };
            within(&look, small, &mut Pictures::default(), window, cx, |window, cx| {
                let brush = Brush::new(look.outfit(), window, cx);
                (Title::of(&brush, brush.all(), &look, format, WORDS), brush.all())
            })
        })
    }

    #[gpui_kit::test]
    fn a_name_is_as_large_as_there_is_room_for(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let stage = Format::of(Files::Stage { far: 40 }).expect("it is one");
        for name in [
            "Sumi",
            "Air Mail",
            "Reading Room",
            "Donaudampfschifffahrtsgesellschaft",
            "The very long name of a theme that says all there is to say about it",
        ] {
            for (wide, format) in [
                (260., Format::POSTER),
                (420., Format::POSTER),
                (WIDE, stage),
                (360., stage),
            ] {
                let (title, all) = title(name, wide, format, cx);
                let size = title.words.size();
                assert!((SMALLEST..=format.largest).contains(&size), "{name} at {wide}: {size}");
                assert!(title.wide + format.pad * 2. <= all.wide() + 0.5, "{name} at {wide}");
                assert!(!format.is_stage || title.lines.len() == 1, "{name} at {wide}");
                // There is room for a drawing under it.
                let lines = title.high * nearest_f32(title.lines.len());
                assert!(
                    format.is_stage || lines <= all.high() * (NAMES + 0.02),
                    "{name} at {wide}"
                );
            }
        }
    }

    #[gpui_kit::test]
    fn a_name_is_broken_where_that_makes_it_much_larger(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let mut lines = |name| title(name, 260., Format::POSTER, cx).0.lines.len();
        assert_eq!((lines("Reading Room"), lines("Sumi")), (2, 1));
        assert_eq!(lines("One of a great many words"), 1, "it would be a list");
        assert_eq!(lines(""), 0);
    }

    #[test]
    fn a_cover_is_a_poster_or_a_stage_and_a_window_is_none() {
        assert_eq!(Format::of(Files::Cover), Some(Format::POSTER));
        let stage = Format::of(Files::Stage { far: 12 }).expect("it is one");
        assert!(stage.is_stage && (stage.pad - 12.).abs() < f32::EPSILON);
        for files in [Files::List, Files::Tiles, Files::Behind] {
            assert_eq!(Format::of(files), None);
        }
    }

    /// The room under a name, `wide` and `high`.
    fn room(wide: f32, high: f32) -> Area {
        Area::new(0., 100., wide, 100. + high)
    }

    #[gpui_kit::test]
    fn what_sits_among_the_files_stands_in_the_folders_place(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let cat = Sticker {
                size: 200,
                x: 300,
                y: 0,
                ..Sticker::new(Motif::parse("art:cat-sitting").expect("a drawing"))
            };
            let small = Sticker {
                size: 40,
                ..cat.clone()
            };
            let stands = |stickers: &[Sticker], (wide, high): (f32, f32)| {
                standing(&stickers.iter().cloned().collect(), room(wide, high), 16., cx)
            };
            let at = stands(&[small.clone(), cat.clone()], (230., 200.)).expect("it is plain enough");
            assert_eq!(
                (at.x, at.y, at.at),
                (16, 0, Spot::BottomEnd),
                "no farther in than the folder"
            );
            let (wide, high) = measured(&at, cx);
            assert!(wide <= 198. && (90. ..=180.).contains(&high), "{wide} by {high}");
            let (_, high) = measured(&stands(&[small], (230., 200.)).expect("there is no other"), cx);
            assert!(high > 80., "a small one is made larger: {high}");
            let hanging = Sticker {
                at: Spot::TopEnd,
                ..cat.clone()
            };
            let faint = Sticker {
                strength: Percent::new(24),
                ..cat.clone()
            };
            let behind = Sticker {
                on: StickOn::Window,
                ..cat.clone()
            };
            let words = Sticker {
                draw: Motif::Words("READY.".into()),
                ..cat.clone()
            };
            assert_eq!(
                stands(&[hanging, faint.clone(), behind, words.clone()], (230., 200.)),
                None
            );
            // What is faint lies under the folder, all of it.
            let faint_words = Sticker {
                strength: Percent::new(24),
                ..words
            };
            let lies = lying(&[cat, faint, faint_words].into_iter().collect(), room(120., 200.), cx);
            let [lies] = lies.as_slice() else {
                panic!("one is faint and no words: {lies:?}");
            };
            assert!(measured(lies, cx).0 <= 96.);
        });
    }

    #[gpui_kit::test]
    fn what_is_stuck_on_a_head_fits_a_cover(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let sticker = Sticker {
            size: 200,
            x: 0,
            y: 0,
            on: StickOn::Head,
            ..Sticker::new(Motif::Sign("cat".into()))
        };
        cx.update(|cx| {
            let across = f32::from(art::sides_of(&sticker, cx).width);
            let size = |wide: f32, high: f32| fitted(&sticker, room(wide, high), cx).size;
            assert_eq!(size(across + 1., 400.), 200, "there is room for it");
            let smaller = [size(across * 0.6, 400.), size(across + 1., 120.)];
            assert!(smaller.iter().all(|size| (118..=120).contains(size)), "{smaller:?}");
            assert_eq!(size(across / 4., 400.), 200, "it goes along all of a head");
            // One that stands off its corner is as much nearer to that as it is smaller, so that all of it is there.
            let off = Sticker {
                y: 40,
                ..sticker.clone()
            };
            let fits = fitted(&off, room(across + 1., 120.), cx);
            assert_eq!((fits.size, fits.y), (100, 20));
            // A line under a head is as low as a note is.
            let low = Sticker { size: 12, ..sticker };
            let across = f32::from(art::sides_of(&low, cx).width);
            assert!(!is_no_note(&low, across, cx) && is_no_note(&low, across / 4., cx));
            assert!(is_no_note(&Sticker { size: 17, ..low }, across, cx));
        });
    }
}
