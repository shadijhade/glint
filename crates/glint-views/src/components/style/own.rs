//! Drawings of one's own: SVG files that are read into the theme, so that they go with it wherever it goes.
//!
//! What is taken of a file is its shapes alone ([`Drawing::read`]): nothing in a theme can load, run or follow anything. The
//! colors in it can be made the theme's, and then change with it.

use crate::components::settings::widgets::{self, setting_row, stacked_row};
use crate::kit::prelude::*;
use crate::platform::pickers::{self, Filter, Options};
use crate::theme;
use crate::{art, core_bridge, state, t};
use glint_model::store::Settings;
use glint_model::style::{Color, Drawing, DrawingError, Drawings, Ink, Role};
use gpui_kit::AsyncWindowContext;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// More of a file than this is no drawing for a theme.
const MOST_READ: u64 = 2 * 1024 * 1024;
/// How many of a drawing's colors can be given to the theme by hand.
const MOST_COLORS: usize = 10;

/// Why a file couldn't be taken for a drawing.
#[derive(Debug, thiserror::Error)]
enum ReadError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Drawing(#[from] DrawingError),
}

/// Reads the drawing in the file at `path`.
///
/// # Errors
///
/// When the file can't be read, or isn't a drawing.
fn read(path: &Path) -> Result<Drawing, ReadError> {
    let mut text = Vec::new();
    std::fs::File::open(path)?.take(MOST_READ).read_to_end(&mut text)?;
    let text = String::from_utf8(text).map_err(|_| DrawingError::NotSvg)?;
    Ok(Drawing::read(&text)?)
}

/// The name of a drawing that `drawings` has no use for yet. `None` when there is no room for another.
pub(super) fn free_name(drawings: &Drawings) -> Option<String> {
    let names = (1..=Drawings::MOST).map(|nth| format!("drawing-{nth}"));
    names.into_iter().find(|name| drawings.get(name).is_none())
}

/// The names the drawing `name` is looked for under: that of one mode, then that of both.
pub(super) fn names_of(name: &str) -> impl Iterator<Item = &str> {
    let of_both = Some(Drawings::of_both(name)).filter(|both| *both != name);
    std::iter::once(name).chain(of_both)
}

/// Asks for an SVG file and puts the drawing in it in the theme as `name`. `then` changes the settings with it.
pub(super) fn ask(
    name: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Settings) + 'static,
) {
    ask_and(name, window, cx, then, |_| {});
}

/// [`ask`], with `after` once it is in the theme.
pub(super) fn ask_and(
    name: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Settings) + 'static,
    after: impl FnOnce(&mut App) + 'static,
) {
    let name = name.into();
    pick(window, cx, move |drawing, _, cx| {
        state::update(cx, |s| {
            s.style.drawings = s.style.drawings.with(&name, Some(drawing));
            then(s);
        });
        after(cx);
    });
}

/// Asks for an SVG file, and has `then` take the drawing in it.
pub(crate) fn pick(window: &mut Window, cx: &mut App, then: impl FnOnce(Drawing, &mut Window, &mut App) + 'static) {
    let options = Options::new()
        .title(t!("Choose a drawing"))
        // For translators: the kind of file that is asked for, a picture made of shapes.
        .filter(Filter::new(t!("SVG drawing").to_string(), &["svg"]))
        .owner(core_bridge::hwnd_of(window));
    let picked = pickers::open_file(options);
    window
        .spawn(cx, async move |cx| {
            if let Some(path) = pickers::chosen(picked, cx).await {
                takes(path.into(), then, cx).await;
            }
        })
        .detach();
}

/// Reads the SVG file at `path`, and has `then` take the drawing in it.
pub(crate) fn open(
    path: PathBuf,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(Drawing, &mut Window, &mut App) + 'static,
) {
    window.spawn(cx, async move |cx| takes(path, then, cx).await).detach();
}

/// Has `then` take the drawing in the file at `path`. Where there is none, the person is told why.
async fn takes(path: PathBuf, then: impl FnOnce(Drawing, &mut Window, &mut App), cx: &mut AsyncWindowContext) {
    let drawing = cx.background_spawn(async move { read(&path) }).await;
    cx.update(|window, cx| match drawing {
        Ok(drawing) => then(drawing, window, cx),
        Err(error) => widgets::bad(window, cx, t!("Couldn't use the drawing"), error.to_string()),
    })
    .ok();
}

/// What there is to choose about the drawing that is used as `name`: another file for it, none where that `can_go`, and which
/// of its colors are the theme's.
pub(super) fn row(name: &str, can_go: bool, s: &Settings, t: &theme::Tokens, cx: &App) -> AnyElement {
    let drawings = &s.style.drawings;
    let held = names_of(name).find_map(|name| Some((SharedString::from(name.to_owned()), drawings.get(name)?)));
    let asks = SharedString::from(name.to_owned());
    let choose = widgets::button(&format!("{name}-file"), t!("Choose a file"), Some(IconName::Upload))
        .on_click(move |_, window, cx| ask(asks.clone(), window, cx, |_| {}))
        .into_any_element();
    let Some((held, drawing)) = held else {
        return setting_row(t!("Your drawing"), None, vec![choose], t);
    };
    let small = art::fitted(drawing, px(40.), t.primary, None, cx).map(IntoElement::into_any_element);
    let gone = can_go.then(|| {
        let held = held.clone();
        widgets::button(&format!("{name}-remove"), t!("Remove"), Some(IconName::X))
            .on_click(move |_, _, cx| state::update(cx, |s| s.style.drawings = s.style.drawings.with(&held, None)))
            .into_any_element()
    });
    let row = setting_row(
        t!("Your drawing"),
        None,
        small.into_iter().chain([choose]).chain(gone).collect(),
        t,
    );
    col()
        .child(row)
        .children(recolored(&held, drawing, t, cx))
        .into_any_element()
}

/// The colors a drawing has, each with the theme's to put in its place.
pub(super) fn recolored(name: &SharedString, drawing: &Drawing, t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
    let name = name.clone();
    let give = move |color: Color, role: Role, cx: &mut App| {
        state::update(cx, |s| {
            let drawings = &s.style.drawings;
            if let Some(drawing) = drawings.get(&name) {
                let recolored = drawing.with(color, Ink::Of(role));
                s.style.drawings = drawings.with(&name, Some(recolored));
            }
        });
    };
    given(drawing.colors(), give, t, cx)
}

/// `colors` of a drawing, each with the theme's to `give` it to.
pub(crate) fn given(
    colors: Vec<Color>,
    give: impl Fn(Color, Role, &mut App) + 'static,
    t: &theme::Tokens,
    cx: &App,
) -> Option<AnyElement> {
    if colors.is_empty() {
        return None;
    }
    let give: Give = Rc::new(give);
    let rows = colors.into_iter().take(MOST_COLORS).enumerate().map(|(nth, color)| {
        row_start()
            .flex_wrap()
            .gap(space(2.))
            .child(swatch(color, t).size(space(5.)))
            .child(
                icon(if crate::i18n::is_rtl() {
                    IconName::ArrowLeft
                } else {
                    IconName::ArrowRight
                })
                .size(space(3.5))
                .text_color(t.muted_foreground),
            )
            .child(roles(&give, nth, color, t, cx))
    });
    Some(stacked_row(
        t!("Colors of the drawing"),
        Some(t!("Give one to the theme, and it changes with the theme")),
        col().gap(space(2.)).children(rows).into_any_element(),
        t,
    ))
}

/// Puts one of the theme's colors in the place of a drawing's.
type Give = Rc<dyn Fn(Color, Role, &mut App)>;

/// The theme's colors, to put in the place of the drawing's `color`.
fn roles(give: &Give, nth: usize, color: Color, t: &theme::Tokens, cx: &App) -> Div {
    let ring = t.ring;
    row_start()
        .flex_wrap()
        .gap(px(2.))
        .children(Role::ALL.iter().map(|&role| {
            let label = crate::i18n::translate(role.name());
            let (tip, give) = (label.clone(), give.clone());
            div()
                .id(widgets::id(&["look-role", &nth.to_string(), role.slot()]))
                .role(gpui_kit::Role::Button)
                .aria_label(label)
                .test_support()
                .tab_index(0)
                .p(px(1.))
                .rounded_full()
                .border_1()
                .border_color(transparent_black())
                .cursor_pointer()
                .hover(move |style| style.border_color(ring))
                .focus_visible(move |style| style.border_color(ring))
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .on_click(move |_, _, cx| give(color, role, cx))
                .child(swatch(theme::as_color(theme::ink(Ink::Of(role), cx)), t).size(space(3.5)))
        }))
}

fn swatch(color: Color, t: &theme::Tokens) -> Div {
    div()
        .flex_none()
        .rounded_full()
        .bg(theme::of_color(color))
        .border_1()
        .border_color(t.foreground.opacity(0.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_of_one_mode_falls_back_to_that_of_both() {
        let names = |name| names_of(name).collect::<Vec<_>>();
        assert_eq!(names("scene-dark"), ["scene-dark", "scene"]);
        assert_eq!(names("pattern-light"), ["pattern-light", "pattern"]);
        assert_eq!(names("moon"), ["moon"]);
    }
}
