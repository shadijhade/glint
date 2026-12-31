//! What is behind a head ([`HeadCover`]): the color of the place, a block or a card of the accent, or the scene. And what
//! whoever lays the pane out tells its head for it.

use super::PaneHead;
use super::head::Head;
use crate::art::{Lettering, Lines};
use crate::components::command_bar::beside::bar_at;
use crate::components::places::KnownPlace;
use crate::kit::joined::{TabLook, bar_fill, rows_fill, sheet_fill};
use crate::kit::prelude::*;
use crate::theme::glass::{OnPane, Pane, is_glass};
use crate::theme::{self, Region, Tokens};
use crate::{explorer, state};
use glint_model::mosaic::Side;
use glint_model::num::nearest_f32;
use glint_model::style::{BarAt, BarShape, HeadCover, HeadSize, SheetShape, StickOn, Style, TabsAt};
use gpui_kit::{Corners, linear_color_stop, linear_gradient};
use std::cell::Cell;

/// How much of the place's color there is at the top of a wash, at most.
const WASH: f64 = 0.34;
/// How well the name has to read on it, and the facts (WCAG's contrast).
const READS: f64 = 4.5;
const READS_QUIETLY: f64 = 3.;

/// What a head is told before it is drawn.
#[derive(Debug)]
pub struct Told {
    /// How wide it is in the frame that is being drawn, in pixels: below 0 until it was said.
    width: Cell<f32>,
    /// How round the pane is at its top corners, where those are corners of the sheet with nothing over them.
    round: Cell<Corners<Pixels>>,
}

impl Default for Told {
    fn default() -> Self {
        Self {
            width: Cell::new(-1.),
            round: Cell::default(),
        }
    }
}

impl Told {
    /// Tells the head that it is `width` pixels wide, in a pane whose top corners are `round`.
    pub fn say(&self, width: Pixels, round: Corners<Pixels>) {
        self.width.set(f32::from(width));
        self.round.set(round);
    }

    /// How wide the head is, once that was said.
    pub(super) fn width(&self) -> Option<f32> {
        Some(self.width.get()).filter(|width| *width >= 0.)
    }
}

/// What is at the head of the sheet over a pane, which a tab that is a part of the sheet goes on with. Where the tabs are in
/// the title bar it is what the address is on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SheetTop {
    /// The part of the window whose colors that has.
    pub(crate) region: Region,
    pub(crate) fill: Hsla,
    /// The line round it, which goes on round the tab.
    pub(crate) line: Hsla,
    /// What is over the fill: the top of a wash.
    pub(crate) wash: Option<Hsla>,
}

impl SheetTop {
    /// How a tab looks that is a part of it.
    pub(crate) fn as_tab(&self) -> TabLook {
        TabLook {
            fill: self.fill,
            wash: self.wash,
            line: self.line,
        }
    }

    /// What pane `pane` has at the head of the sheet. `place` finds the place its folder is in.
    pub(crate) fn of(pane: usize, place: &mut KnownPlace, cx: &App) -> Self {
        let (explorer, settings) = (explorer::explorer(cx).read(cx), state::settings(cx));
        let lies_over =
            explorer.is_split() && (settings.panes.paths || explorer.mosaic().along(pane) == Some(Side::Bottom));
        let is_headed = !lies_over && !settings.hides.head && super::is_headed(pane, cx);
        let tone = || {
            let tab = explorer.pane_tab(pane)?;
            place.light(&tab.location, explorer.known_folders(), cx)
        };
        Self::with(&settings.style, bar_at(cx), is_headed, tone, cx)
    }

    /// What a window with the parts of `style` has there, with the toolbar at `bar` and a head under it or without. `tone` is
    /// the color of the place that is open, where it has one.
    pub(crate) fn with(
        style: &Style,
        bar: Option<BarAt>,
        is_headed: bool,
        tone: impl FnOnce() -> Option<Hsla>,
        cx: &App,
    ) -> Self {
        if style.tabs == TabsAt::Title {
            return Self::under_title(style, bar, cx);
        }
        let sheet = Self {
            region: Region::Sheet,
            fill: Region::Sheet.within(|| sheet_fill(cx)),
            line: Region::Sheet.within(|| theme::tokens(cx).stroke),
            wash: None,
        };
        let filled = |region: Region, fill: fn(&Tokens) -> Hsla| Self {
            region,
            fill: region.within(|| fill(theme::tokens(cx))),
            ..sheet
        };
        // The toolbar can be there, over everything else on the sheet.
        if bar == Some(BarAt::OverFiles) && style.sheet != SheetShape::Islands {
            return match style.bar.shape {
                BarShape::Strip => Self {
                    region: Region::of_bar(style, cx),
                    fill: Region::of_bar(style, cx).within(|| bar_fill(cx).top()),
                    ..sheet
                },
                BarShape::Floating | BarShape::Flat => sheet,
            };
        }
        if !is_headed || style.head.size == HeadSize::Hidden {
            return sheet;
        }
        match theme::head_cover(cx) {
            HeadCover::Block => filled(Region::Cover, |t| t.ground.top()),
            // What color a picture has at its top isn't known: a theme can say one for the head.
            HeadCover::Scene if crate::art::has_banner(cx) && theme::stands_apart(Region::Cover, cx) => {
                filled(Region::Cover, |t| t.ground.top())
            }
            HeadCover::Scene if crate::art::has_banner(cx) => sheet,
            HeadCover::Wash | HeadCover::Scene => Region::Sheet.within(|| {
                let t = theme::tokens(cx);
                Self {
                    wash: Some(washed(tone().unwrap_or(t.primary), t)),
                    ..sheet
                }
            }),
            HeadCover::None | HeadCover::Card => sheet,
        }
    }

    /// What the rows under the title bar have where the tabs are in it: the one with the address, and that with the toolbar.
    fn under_title(style: &Style, bar: Option<BarAt>, cx: &App) -> Self {
        let region = rows_region(style, bar, cx);
        region.within(|| Self {
            region,
            fill: rows_fill(has_strip(style, bar), cx).top(),
            line: theme::tokens(cx).stroke,
            wash: None,
        })
    }
}

/// Whether a toolbar that is a strip is in the rows under a title bar with tabs in it, where the toolbar is at `bar`. Beside
/// the address it is where these rows are a part of the window: they are the strip then.
#[must_use]
pub fn has_strip(style: &Style, bar: Option<BarAt>) -> bool {
    let is_there = match bar {
        Some(BarAt::Rows) => true,
        Some(BarAt::BesideAddress) => style.tabs == TabsAt::Title && style.tabs_are_joined(),
        Some(BarAt::OverFiles | BarAt::UnderFiles) | None => false,
    };
    is_there && style.bar.shape == BarShape::Strip
}

/// The part of the window whose colors those rows have: the toolbar's, where that is a strip of them.
#[must_use]
pub fn rows_region(style: &Style, bar: Option<BarAt>, cx: &App) -> Region {
    if has_strip(style, bar) {
        Region::of_bar(style, cx)
    } else {
        Region::Sheet
    }
}

/// The part of the window whose colors a head with this `cover` has. On a picture, where the theme `has_banner`, they are those
/// that go with the head's own color, where it has one: what can be read there is for the theme to say.
pub(crate) const fn region(cover: HeadCover, has_banner: bool) -> Region {
    match cover {
        HeadCover::Block | HeadCover::Card => Region::Cover,
        HeadCover::Scene if has_banner => Region::Cover,
        HeadCover::None | HeadCover::Wash | HeadCover::Scene => Region::Sheet,
    }
}

/// `color` as it is at the top of a wash on the sheet: as much of it as leaves what is written there readable.
pub(crate) fn washed(color: Hsla, t: &Tokens) -> Hsla {
    let ground = theme::as_color(t.background);
    let share = [(t.foreground, READS), (t.muted_foreground, READS_QUIETLY)]
        .map(|(text, reads)| ground.most_light(theme::as_color(color), theme::as_color(text), reads, WASH));
    color.opacity(nearest_f32(share[0].min(share[1])))
}

/// Whether there is a picture behind the head, which its words are written on.
pub(super) fn is_over_picture(cx: &App) -> bool {
    theme::head_cover(cx) == HeadCover::Scene && crate::art::has_banner(cx)
}

/// Whether there is something behind the head that gives way to its words: a picture, or what is stuck there.
pub(super) fn gives_way(cx: &App) -> bool {
    is_over_picture(cx) || theme::stickers(cx).iter().any(|sticker| sticker.is_on(StickOn::Head))
}

/// `chip`, or anything else at the end of a head, on the sheet's own color where a picture is behind the head: there it is as
/// plain as it was drawn.
pub(super) fn grounded(chip: impl IntoElement, cx: &App) -> AnyElement {
    if !is_over_picture(cx) {
        return chip.into_any_element();
    }
    div()
        .flex_none()
        .rounded(theme::size::RADIUS_PILL)
        .bg(theme::tokens(cx).background)
        .child(chip)
        .into_any_element()
}

impl PaneHead {
    /// What is stuck on the head, behind the `lines` that are written there: it comes once it is known where those are. A head
    /// that is one `line` has no room for it.
    pub(super) fn stuck(&self, line: bool, lines: Option<Lines>, cx: &App) -> Option<AnyElement> {
        if line {
            crate::art::no_stickers_on_head();
            return None;
        }
        // What drifts there needs no word of where the lines are: it is faint enough under any of them.
        let specks = crate::art::emitters(theme::emitters(cx), StickOn::Head, cx);
        let stuck =
            lines.and_then(|lines| crate::art::stickers_on_head(theme::stickers(cx), lines, self.told.round.get(), cx));
        match (specks, stuck) {
            (Some(specks), Some(stuck)) => {
                Some(div().absolute().inset_0().child(specks).child(stuck).into_any_element())
            }
            (specks, stuck) => specks.or(stuck),
        }
    }

    /// The color of the place the head is of: its own, or else the accent.
    fn tone(&mut self, head: &Head, cx: &App) -> Hsla {
        let known = self.explorer.read(cx).known_folders().clone();
        let own = self.place.light(&head.location, &known, cx);
        own.unwrap_or_else(|| theme::tokens(cx).primary)
    }

    /// `front`, the box of the head, on its `cover`. What is behind it is its first child, so this comes before the others. A
    /// picture is there once it is known where its `words` are.
    pub(super) fn on_cover<E: Styled + ParentElement + OnPane>(
        &mut self,
        front: E,
        head: &Head,
        (cover, words): (HeadCover, Option<Lettering>),
        cx: &mut Context<Self>,
    ) -> E {
        let round = self.told.round.get();
        let layer = || {
            div()
                .absolute()
                .inset_0()
                .rounded_tl(round.top_left)
                .rounded_tr(round.top_right)
        };
        // A fill of many colors has all of them, and the frame that a theme has for a head is round whatever it is on.
        let ground = theme::tokens(cx).ground;
        let frame = crate::art::frame(crate::art::Frame::Head, cx);
        let front = match cover {
            HeadCover::None => front,
            HeadCover::Block => {
                let top = Corners {
                    top_left: round.top_left,
                    top_right: round.top_right,
                    ..Corners::default()
                };
                front.child(layer().ground(ground, top))
            }
            HeadCover::Card => {
                let all = Corners::all(theme::size::RADIUS_SHEET.now());
                // Of the material a theme says heads are made of.
                if is_glass(Pane::Head, cx) {
                    front
                        .rounded(theme::size::RADIUS_SHEET)
                        .pane(Pane::Head, ground.under_picture(), cx)
                } else {
                    front
                        .rounded(theme::size::RADIUS_SHEET)
                        .bg(ground.under_picture().paint())
                        .children(ground.picture(all))
                        .shadow(theme::elevation::raised(cx))
                }
            }
            HeadCover::Scene if crate::art::has_banner(cx) => {
                let (chosen, second) = (theme::scene(cx), theme::second(cx));
                let t = theme::settled(cx);
                front.children(words.and_then(|words| crate::art::banner(chosen, words, t, second, round, cx)))
            }
            HeadCover::Wash | HeadCover::Scene => {
                let top = washed(self.tone(head, cx), theme::tokens(cx));
                let down = linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(top.opacity(0.), 1.));
                front.child(layer().bg(down))
            }
        };
        front.children(frame)
    }
}

/// The room `head` stands in with its `cover`: a card has some of the sheet round it.
pub(super) fn placed(head: impl IntoElement, cover: HeadCover) -> AnyElement {
    match cover {
        HeadCover::Card => div()
            .w_full()
            .px(space(2.))
            .pt(space(2.))
            .pb(space(1.))
            .child(head)
            .into_any_element(),
        HeadCover::None | HeadCover::Wash | HeadCover::Block | HeadCover::Scene => head.into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn a_wash_of_any_color_leaves_the_name_and_the_facts_readable(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|_| {
            for t in [Tokens::dark(), Tokens::light()] {
                for hue in [0., 0.15, 0.33, 0.6, 0.85] {
                    let top = washed(hsla(hue, 0.9, 0.55, 1.), &t);
                    assert!(top.a > 0.05, "there is some of it: {top:?}");
                    let ground = theme::as_color(t.background).toward(theme::as_color(top), f64::from(top.a));
                    assert!(theme::as_color(t.foreground).contrast(ground) >= READS - 0.05);
                    assert!(theme::as_color(t.muted_foreground).contrast(ground) >= READS_QUIETLY - 0.05);
                }
            }
        });
    }
}
