//! What a look is made with by hand, on a page of a plugin that may change looks ([`look::Surface`]): Glint draws these
//! itself, and what the person drags on them is in the look with the next frame. The plugin's code hears of it
//! afterwards, and no faster than it answers.

use super::PluginPage;
use super::looks::{Known, seen_now};
use crate::components::style::keep;
use crate::components::style::paint::Paint;
use crate::kit::prelude::*;
use crate::{state, theme};
use glint_model::plugins::form::Scale;
use glint_model::plugins::look;
use glint_model::style::craft::Sight;
use glint_model::style::{Fill, Style};
use std::cell::Cell;
use std::rc::Rc;

mod blocks;
mod contrast;
mod day;
mod fill;
mod places;
mod specks;
mod wheel;

use super::slider::{Moved, Shape, Slider};
use blocks::Composer;
use contrast::Readings;
use day::Day;
use fill::Blend;
use places::Places;
use specks::Specks;
use wheel::Wheel;

/// The eye that the colors on a page's surfaces are seen with. One of them chooses it, for all.
#[derive(Default)]
pub(super) struct Eye(pub(super) Sight);

/// What the surfaces of a page have together.
#[derive(Clone)]
pub(super) struct Bench {
    pub(super) eye: Entity<Eye>,
    /// The look that the page's code knows of.
    pub(super) known: Known,
    /// Whether the look is remembered that was there before the page changed it.
    pub(super) is_kept: Rc<Cell<bool>>,
}

impl Bench {
    /// The eye that the colors are seen with.
    fn sight(&self, cx: &App) -> Sight {
        self.eye.read(cx).0
    }

    /// Something on the page changes the look: the one from before can be brought back, as after the first change
    /// that its code makes.
    fn begins(&self, cx: &mut App) {
        if !self.is_kept.replace(true) {
            keep::begins(cx);
        }
    }

    /// Makes `change` to the look.
    fn changes(&self, change: impl FnOnce(&mut Style), cx: &mut App) {
        self.begins(cx);
        state::update(cx, |settings| change(&mut settings.style));
    }

    /// Has each of these colors of the look be the fill beside it, on the side that Glint is seen in. Where the
    /// surface tells the page's code of it `itself`, that has nothing to hear of a look that changed.
    fn paints(&self, fills: &[(Paint, Fill)], itself: bool, cx: &mut App) {
        let dark = theme::is_dark(cx);
        let palette = state::settings(cx).style.palette(dark);
        if fills.iter().all(|(paint, fill)| paint.chosen(palette) == Some(*fill)) {
            return;
        }
        self.begins(cx);
        state::update(cx, |settings| {
            let palette = settings.style.palette_mut(dark);
            for (paint, fill) in fills {
                paint.choose(palette, Some(*fill));
            }
        });
        if itself {
            *self.known.borrow_mut() = Some(seen_now(cx));
        }
    }
}

/// A surface on a page.
pub(super) enum Made {
    Wheel {
        wheel: Entity<Wheel>,
        /// The page hears what is moved on it.
        _heard: Subscription,
    },
    Fill(Entity<Blend>),
    Contrast(Entity<Readings>),
    Blocks(Entity<Composer>),
    Specks(Entity<Specks>),
    Day(Entity<Day>),
    Places(Entity<Places>),
}

impl Made {
    /// What draws `surface`. `None` for one that this Glint doesn't know.
    pub(super) fn new(
        surface: &look::Surface,
        bench: Bench,
        window: &mut Window,
        cx: &mut Context<PluginPage>,
    ) -> Option<Self> {
        Some(match surface {
            look::Surface::Wheel(of) => {
                let wheel = cx.new(|cx| Wheel::new(of.clone(), bench, cx));
                let heard = cx.subscribe_in(&wheel, window, PluginPage::moves);
                Self::Wheel { wheel, _heard: heard }
            }
            look::Surface::Fill { of } => {
                let paint = Paint::named(of)?;
                Self::Fill(cx.new(|cx| Blend::new(paint, bench, window, cx)))
            }
            look::Surface::Contrast => Self::Contrast(cx.new(|cx| Readings::new(bench, window, cx))),
            look::Surface::Blocks => Self::Blocks(cx.new(|cx| Composer::new(bench, window, cx))),
            look::Surface::Specks => Self::Specks(cx.new(|cx| Specks::new(bench, window, cx))),
            look::Surface::Day => Self::Day(cx.new(|cx| Day::new(bench, window, cx))),
            look::Surface::Places => Self::Places(cx.new(|cx| Places::new(bench, window, cx))),
            look::Surface::Later => return None,
        })
    }

    /// Takes what the page says of it now, if `surface` is what this draws. Whether it is.
    pub(super) fn takes(&self, surface: &look::Surface, cx: &mut App) -> bool {
        match (self, surface) {
            (Self::Wheel { wheel, .. }, look::Surface::Wheel(of)) => {
                wheel.update(cx, |wheel, cx| wheel.take(of, cx));
                true
            }
            (Self::Fill(blend), look::Surface::Fill { of }) => blend.read(cx).is_of(of),
            (Self::Contrast(_), look::Surface::Contrast)
            | (Self::Blocks(_), look::Surface::Blocks)
            | (Self::Specks(_), look::Surface::Specks)
            | (Self::Day(_), look::Surface::Day)
            | (Self::Places(_), look::Surface::Places) => true,
            _ => false,
        }
    }

    pub(super) fn draw(&self) -> AnyElement {
        match self {
            Self::Wheel { wheel, .. } => wheel.clone().into_any_element(),
            Self::Fill(blend) => blend.clone().into_any_element(),
            Self::Contrast(readings) => readings.clone().into_any_element(),
            Self::Blocks(composer) => composer.clone().into_any_element(),
            Self::Specks(specks) => specks.clone().into_any_element(),
            Self::Day(day) => day.clone().into_any_element(),
            Self::Places(places) => places.clone().into_any_element(),
        }
    }

    /// Nothing runs any more that the person's hand would be ahead of: what is on it is where the code has it.
    pub(super) fn rests(&self, cx: &mut App) {
        if let Self::Wheel { wheel, .. } = self {
            wheel.update(cx, Wheel::rests);
        }
    }
}

/// A few things of which one is `chosen`, each a small button with its name: a row of them that goes on in the next
/// where it is full. `name` is what the choice is called for a screen reader, and the buttons are found by `slot` and
/// their places.
fn pills<T: Copy + PartialEq + 'static>(
    slot: &'static str,
    name: SharedString,
    chosen: T,
    all: impl IntoIterator<Item = (T, SharedString)>,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let t = theme::tokens(cx);
    let choose = Rc::new(choose);
    let (ground, text, line, ring, over) = (t.selected, t.primary, t.stroke, t.ring, t.accent);
    let each = all.into_iter().enumerate().map(move |(nth, (value, label))| {
        let (is_on, choose) = (value == chosen, choose.clone());
        div()
            .id((slot, nth))
            .role(Role::RadioButton)
            .aria_label(label.clone())
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .test_support()
            .tab_index(0)
            .flex()
            .items_center()
            .h(space(6.))
            .px(space(2.))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(if is_on { text } else { line })
            .text_size(theme::size::XS)
            .cursor_pointer()
            .when(is_on, |pill| pill.bg(ground).text_color(text))
            .when(!is_on, |pill| pill.hover(move |style| style.bg(over)))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(move |_, window, cx| choose(value, window, cx))
            .child(label)
    });
    row_start()
        .id(slot)
        .role(Role::RadioGroup)
        .aria_label(name)
        .flex_wrap()
        .gap(space(1.))
        .children(each)
}

/// How many of a few can be chosen.
#[derive(Clone, Copy, PartialEq)]
enum Takes {
    One,
    Several,
}

/// Colors, each a dot that is called what it is, of which those that `is_on` says are chosen: a row of them that goes on
/// in the next where it is full. `name` is what the choice is called for a screen reader, and the dots are found by `slot`
/// and their places.
fn dots<T: Copy + 'static>(
    slot: &'static str,
    name: SharedString,
    takes: Takes,
    is_on: impl Fn(T) -> bool,
    all: impl IntoIterator<Item = (T, SharedString, Hsla)>,
    choose: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let t = theme::tokens(cx);
    let choose = Rc::new(choose);
    let (on, off, ring, edge) = (t.primary, transparent_black(), t.ring, t.foreground.opacity(0.2));
    let (one, together) = match takes {
        Takes::One => (Role::RadioButton, Role::RadioGroup),
        Takes::Several => (Role::CheckBox, Role::Group),
    };
    let each = all.into_iter().enumerate().map(|(nth, (value, label, color))| {
        let (is_on, choose, tip) = (is_on(value), choose.clone(), label.clone());
        let dot = div()
            .size(space(5.))
            .rounded_full()
            .bg(color)
            .border_1()
            .border_color(edge);
        div()
            .id((slot, nth))
            .role(one)
            .aria_label(label)
            .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            .test_support()
            .tab_index(0)
            .p(px(2.))
            .rounded_full()
            .border_2()
            .border_color(if is_on { on } else { off })
            .cursor_pointer()
            .hover(move |style| style.border_color(ring))
            .focus_visible(move |style| style.border_color(ring))
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .on_click(move |_, window, cx| choose(value, window, cx))
            .child(dot)
    });
    let each: Vec<_> = each.collect();
    row_start()
        .id(slot)
        .role(together)
        .aria_label(name)
        .flex_wrap()
        .gap(space(0.5))
        .children(each)
}

/// A slider from `least` to `most` in whole numbers, which stands at `at`, with `unit` after its number, and what it does
/// to the view that has it when the person moves it.
fn slider<V: 'static>(
    id: impl Into<ElementId>,
    name: SharedString,
    (least, at, most): (i32, i32, i32),
    unit: &str,
    moved: impl Fn(&mut V, i32, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Dial {
    let shape = Shape {
        id: id.into(),
        name: name.clone(),
        scale: Scale {
            min: f64::from(least),
            max: f64::from(most),
            step: 1.,
        },
        unit: Some(unit.to_owned()).filter(|unit| !unit.is_empty()),
        is_off: false,
    };
    let slider = cx.new(|cx| Slider::new(shape, f64::from(at), cx));
    let heard = cx.subscribe(&slider, move |this, slider, _: &Moved, cx| {
        let at = glint_model::num::saturating_i32(slider.read(cx).at().round());
        moved(this, at, cx);
    });
    Dial {
        name,
        slider,
        _heard: heard,
    }
}

/// A slider with its name, as long as what it is about is shown.
struct Dial {
    name: SharedString,
    slider: Entity<Slider>,
    _heard: Subscription,
}

impl Dial {
    /// It stands at `at` now, which nobody moved it to.
    fn stands(&self, at: i32, cx: &mut App) {
        let at = f64::from(at);
        if self.slider.read(cx).at().total_cmp(&at).is_ne() {
            self.slider.update(cx, |slider, cx| slider.set(at, cx));
        }
    }

    /// It under its name.
    fn draw(&self, cx: &App) -> AnyElement {
        under(self.name.clone(), self.slider.clone(), cx).into_any_element()
    }
}

/// `controls` under what they are for.
fn under(title: SharedString, controls: impl IntoElement, cx: &App) -> Div {
    let title = div()
        .text_size(theme::size::XS)
        .text_color(theme::tokens(cx).muted_foreground)
        .child(title);
    col().w_full().items_start().gap(space(1.)).child(title).child(controls)
}
