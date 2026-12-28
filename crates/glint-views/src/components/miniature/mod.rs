//! A picture of all of Glint's window in a theme, as large or as small as it is wanted. What draws the window's parts draws
//! them here too, so all that a theme says is seen in it. It is only looked at: nothing in it answers the pointer, and it
//! isn't read out. What stands beside it says what it shows.

mod brush;
mod cover;
mod files;
mod head;
mod rail;
#[cfg(test)]
mod tests;
mod toolbar;
mod window;
mod world;

use crate::art::{self, Clock, Pictures, Small};
use crate::components::style::keep;
use crate::kit::prelude::*;
use crate::state;
use crate::theme::{self, Outfit};
use brush::{Brush, Stroke};
pub use cover::figure_on_stage;
use glint_model::store::{HiddenSettings, Settings};
use glint_model::style::{BarAt, Style, ThemeFile};
use std::cell::RefCell;
use std::rc::Rc;

/// How wide the window is that a picture is of, until something else is asked for, in its own pixels.
pub const WIDE: f32 = 840.;
/// How high such a window is for its width.
pub const SHAPE: f32 = 0.625;
/// How high the name of a theme has it over what stands on its stage ([`Files::Stage`]).
pub const NAMED: f32 = 148.;

/// How many pages stand beside the folder at the end of a stage that is so `wide`, in its own pixels. `None` where
/// there is only room for the name.
#[must_use]
pub const fn pages_on_shelf(wide: f32) -> Option<usize> {
    if wide >= 860. {
        Some(3)
    } else if wide >= 620. {
        Some(1)
    } else if wide >= 420. {
        Some(0)
    } else {
        None
    }
}

/// How much of a stage that is so `wide` they take.
const fn shelf(wide: f32) -> f32 {
    match pages_on_shelf(wide) {
        Some(3) => 390.,
        Some(1) => 230.,
        Some(_) => 150.,
        None => 0.,
    }
}

/// A theme as a picture shows it: in the dark or in the light, with what its folder is called.
#[derive(Clone)]
pub struct Look {
    outfit: Rc<Outfit>,
    name: SharedString,
    /// Whether every other line of a list has a ground.
    stripes: bool,
    /// What of the window isn't shown.
    hides: HiddenSettings,
    /// Whether the foot of the files says how fast they were there.
    is_timed: bool,
}

impl Look {
    /// `theme` on a Glint that nobody has changed anything in. Its folder has its name.
    #[must_use]
    pub fn of(theme: &ThemeFile, dark: bool, cx: &mut App) -> Self {
        Self::on(Settings::default(), theme, dark, cx)
    }

    /// [`Self::of`], where `theme` is what Glint looks like now: with the accent color that is chosen, which is no part
    /// of a theme.
    #[must_use]
    pub fn worn(theme: &ThemeFile, dark: bool, cx: &mut App) -> Self {
        let settings = Settings {
            accent: state::settings(cx).accent,
            ..Settings::default()
        };
        Self::on(settings, theme, dark, cx)
    }

    fn on(mut settings: Settings, theme: &ThemeFile, dark: bool, cx: &mut App) -> Self {
        theme.put_on(&mut settings);
        Self::of_settings(&settings, keep::title(theme), dark, cx)
    }

    /// Glint as `settings` have it, with a folder that is called `name`.
    #[must_use]
    pub fn of_settings(settings: &Settings, name: SharedString, dark: bool, cx: &mut App) -> Self {
        Self {
            outfit: Outfit::new(settings, dark, cx),
            name,
            stripes: settings.list.stripes,
            hides: settings.hides,
            is_timed: !settings.status.hide_times,
        }
    }

    /// The same without what `settings` hide of the window.
    #[must_use]
    pub fn hiding(&self, settings: &Settings) -> Self {
        Self {
            hides: settings.hides,
            is_timed: !settings.status.hide_times,
            ..self.clone()
        }
    }

    /// The same with this `name`.
    #[must_use]
    pub fn named(&self, name: SharedString) -> Self {
        Self { name, ..self.clone() }
    }

    /// The same with no name, for a stage that is too low for one.
    #[must_use]
    pub fn nameless(&self) -> Self {
        self.named(SharedString::default())
    }

    /// What the folder is called that is open in it: as the theme, and as Glint where that has no name.
    fn folder(&self) -> SharedString {
        if self.name.is_empty() {
            "Glint".into()
        } else {
            self.name.clone()
        }
    }

    /// What is made in the theme.
    #[must_use]
    pub const fn outfit(&self) -> &Rc<Outfit> {
        &self.outfit
    }

    fn style(&self) -> &Style {
        self.outfit.style()
    }

    /// Where the toolbar is in it, or `None` while that is hidden.
    fn bar_at(&self) -> Option<BarAt> {
        (!self.hides.toolbar).then(|| self.style().bar_at())
    }
}

/// How the files are shown in a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Files {
    /// One to a line.
    #[default]
    List,
    /// As tiles, with a picture each.
    Tiles,
    /// None of the window: only what the theme has over its files.
    Cover,
    /// The same as a ground for other things to stand on: its name over them, so `far` from the sides, and no folder.
    Stage { far: u16 },
    /// Only what is behind the window's parts.
    Behind,
}

/// The pictures one is made of, which stay for as long as this does.
pub type Held = Rc<RefCell<Pictures>>;

/// A picture of the window, over all of what it is put in.
#[derive(IntoElement)]
pub struct Miniature {
    look: Look,
    files: Files,
    wide: f32,
    round: Option<Pixels>,
    clock: Clock,
    held: Option<Held>,
}

impl Miniature {
    /// The window as `look` has it, in the quiet: nothing moves in it.
    #[must_use]
    pub fn new(look: &Look) -> Self {
        Self {
            look: look.clone(),
            files: Files::default(),
            wide: WIDE,
            round: None,
            clock: Clock::default(),
            held: None,
        }
    }

    /// With its files shown so.
    #[must_use]
    pub fn files(self, files: Files) -> Self {
        Self { files, ..self }
    }

    /// Of a window that is so `wide`, in its own pixels: the wider it is, the smaller is everything in the picture.
    #[must_use]
    pub fn of_width(self, wide: f32) -> Self {
        Self { wide, ..self }
    }

    /// With corners that are so round where they are seen. They are the window's own, else, in small.
    #[must_use]
    pub fn round(self, round: Pixels) -> Self {
        Self {
            round: Some(round),
            ..self
        }
    }

    /// At this time in its weather.
    #[must_use]
    pub fn clock(self, clock: Clock) -> Self {
        Self { clock, ..self }
    }

    /// Keeps the pictures it is made of in `held`: for a view that is shown again without being drawn, and for what is soon
    /// to be there again.
    #[must_use]
    pub fn held(self, held: &Held) -> Self {
        Self {
            held: Some(held.clone()),
            ..self
        }
    }
}

impl RenderOnce for Miniature {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self {
            look,
            files,
            wide,
            round,
            clock,
            held,
        } = self;
        let made = move |place: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let small = Small {
                place,
                times: in_steps(place.size.width / px(wide)),
                clock,
            };
            let mut pictures = Pictures::default();
            let strokes = within(&look, small, &mut pictures, window, cx, |window, cx| {
                let round = round.map_or_else(corner, |round| round / small.times);
                drawn(&look, files, round, window, cx)
            });
            (look, small, pictures, strokes)
        };
        canvas(made, move |_, (look, small, mut pictures, strokes), window, cx| {
            within(&look, small, &mut pictures, window, cx, |window, cx| {
                for stroke in strokes {
                    stroke.paint(window, cx);
                }
            });
            if let Some(held) = held {
                held.replace(pictures);
            }
        })
        .size_full()
    }
}

/// `times` as large in steps of about two in a hundred. Letters are drawn anew at each size they are seen in, and all of those
/// are kept for as long as Glint's window is there: without steps a side of it that is dragged would make another with each
/// move.
#[must_use]
pub fn in_steps(times: f32) -> f32 {
    /// How many there are until something is twice as large.
    const STEPS: f32 = 32.;
    ((times.max(0.01).log2() * STEPS).round() / STEPS).exp2()
}

/// How round the window is in the theme that is on. Windows gives it the corners the sheet has, but none rounder than
/// its own.
fn corner() -> Pixels {
    (theme::size::RADIUS_SHEET.now() * 0.8).min(px(8.))
}

/// Runs `draw` in the window that `small` is a picture of, with the theme on. The pictures it draws are added to `held`.
fn within<R>(
    look: &Look,
    small: Small,
    held: &mut Pictures,
    window: &mut Window,
    cx: &mut App,
    draw: impl FnOnce(&mut Window, &mut App) -> R,
) -> R {
    art::holding(held, || {
        look.outfit.wear(cx, |cx| {
            small.draw(window, |window| {
                let rem = theme::rem_size(cx);
                window.with_rem_size(Some(rem), |window| draw(window, cx))
            })
        })
    })
}

/// All that is in the window, in the order it is painted in.
fn drawn(look: &Look, files: Files, round: Pixels, window: &mut Window, cx: &mut App) -> Vec<Stroke> {
    let mut brush = Brush::new(&look.outfit, window, cx);
    let plan = window::Plan::of(look.style(), look.bar_at(), &brush, round);
    if let Some(format) = cover::Format::of(files) {
        cover::cover(&mut brush, round, look, format);
        return brush.strokes();
    }
    window::behind(&mut brush, &plan);
    if files == Files::Behind {
        return brush.strokes();
    }
    window::title_bar(&mut brush, &plan, look);
    window::rows(&mut brush, &plan, look);
    rail::rail(&mut brush, &plan, look);
    window::sheet(&mut brush, &plan);
    let mut room = plan.files;
    let round = window::top_corners(&brush, &plan);
    room.y = head::head(&mut brush, room, round, look);
    match files {
        Files::List => files::list(&mut brush, room, look),
        Files::Tiles | Files::Cover | Files::Stage { .. } | Files::Behind => files::tiles(&mut brush, room),
    }
    toolbar::toolbar(&mut brush, &plan, look, files);
    window::sheet_line(&mut brush, &plan, look);
    window::over(&mut brush, &plan, look);
    brush.strokes()
}
