//! A few options in a row, of which one is chosen: a trough with the chosen one raised out of it, wherever one of two to
//! seven things is picked (Settings, the span of a history, the parts of a tool).

use crate::kit::prelude::*;
use crate::theme;
use glint_model::format::format_count;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// What choosing an option does, in the window and app it is chosen in.
type OnChoose<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// One of the options.
pub struct Segment<T> {
    value: T,
    label: SharedString,
    /// What it is called where `label` is an abbreviation ("24h"): its tooltip, and its name for a screen reader.
    title: Option<SharedString>,
    /// What its tooltip says of it.
    hint: Option<SharedString>,
    /// A color it stands for, shown as a dot before the label.
    color: Option<Hsla>,
    /// How many there are of it, after the label.
    count: Option<usize>,
}

impl<T> Segment<T> {
    /// The option `value`, which says `label`.
    pub fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
            title: None,
            hint: None,
            color: None,
            count: None,
        }
    }

    /// Called `title` in full.
    #[must_use]
    pub fn titled(mut self, title: SharedString) -> Self {
        self.title = Some(title);
        self
    }

    /// With `hint` for its tooltip.
    #[must_use]
    pub fn hinted(mut self, hint: SharedString) -> Self {
        self.hint = Some(hint);
        self
    }

    /// With how many there are, once that is known.
    #[must_use]
    pub fn counted(mut self, count: Option<usize>) -> Self {
        self.count = count;
        self
    }

    /// With a dot of `color`, if there is one.
    #[must_use]
    pub fn colored(mut self, color: Option<Hsla>) -> Self {
        self.color = color;
        self
    }
}

/// How tall the options are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size {
    Usual,
    /// Among small text: over a preview.
    Small,
}

/// What is raised out of the trough, under the chosen option: where it is drawn in the trough, and its way to the
/// option chosen next.
#[derive(Debug, Default)]
struct Marker {
    chosen: Option<usize>,
    /// Where it was drawn when another option was chosen, and when that was.
    from: Option<(Bounds<Pixels>, Instant)>,
    drawn: Option<Bounds<Pixels>>,
}

impl Marker {
    /// Told at `now` which option is chosen and where in the trough that one is: where the raised part is drawn,
    /// and whether it is still on its way. It glides to the option chosen next from where it is drawn; under the
    /// first one chosen it is simply there, as it is under each when `still` (motion reduced).
    fn told(
        &mut self,
        chosen: Option<usize>,
        to: Option<Bounds<Pixels>>,
        now: Instant,
        still: bool,
    ) -> (Option<Bounds<Pixels>>, bool) {
        if chosen != self.chosen {
            let began = now.checked_sub(theme::motion::HEAD_START).unwrap_or(now);
            self.from = self.drawn.filter(|_| self.chosen.is_some()).map(|drawn| (drawn, began));
            self.chosen = chosen;
        }
        if still {
            self.from = None;
        }
        let Some(to) = to.filter(|_| chosen.is_some()) else {
            (self.from, self.drawn) = (None, None);
            return (None, false);
        };
        let over = theme::motion::BASE.mul_f32(theme::motion::slowed());
        let at = match self.from {
            Some((from, began)) => {
                let part = now.saturating_duration_since(began).as_secs_f32() / over.as_secs_f32();
                if part < 1. {
                    between(from, to, theme::motion::glide(part))
                } else {
                    self.from = None;
                    to
                }
            }
            None => to,
        };
        self.drawn = Some(at);
        (Some(at), self.from.is_some())
    }
}

/// The box `part` of the way from one box to another.
fn between(from: Bounds<Pixels>, to: Bounds<Pixels>, part: f32) -> Bounds<Pixels> {
    let mix = |from: Pixels, to: Pixels| from + (to - from) * part;
    Bounds::new(
        point(mix(from.origin.x, to.origin.x), mix(from.origin.y, to.origin.y)),
        size(
            mix(from.size.width, to.size.width),
            mix(from.size.height, to.size.height),
        ),
    )
}

/// The raised part, the first thing in the trough and drawn over all of it: `place` is where in the trough the
/// chosen option is in the frame being drawn. See [`Marker`].
fn raised(chosen: Option<usize>, place: Rc<Cell<Option<Bounds<Pixels>>>>, cx: &App) -> impl IntoElement + use<> {
    let t = theme::tokens(cx);
    // White in the light, lighter than the card in the dark.
    let color = if t.dark {
        t.foreground.opacity(0.16)
    } else {
        t.background
    };
    let (shadows, still) = (theme::elevation::raised(cx), cx.reduce_motion());
    canvas(
        |_, _, _| {},
        move |trough, (), window, cx| {
            let now = cx.background_executor().now();
            let (at, moving) = window.with_global_id("raised".into(), |id, window| {
                window.with_element_state(id, |marker: Option<Marker>, _| {
                    let mut marker = marker.unwrap_or_default();
                    (marker.told(chosen, place.get(), now, still), marker)
                })
            });
            if let Some(at) = at {
                let at = Bounds::new(trough.origin + at.origin, at.size);
                window.paint_drop_shadows(at, Corners::all(theme::size::RADIUS), &shadows);
                window.paint_quad(fill(at, color).corner_radii(theme::size::RADIUS));
            }
            if moving {
                window.request_animation_frame();
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The row of `options`, found by `id` and each option by `id`, a dash and its place. `name` is what the choice is called
/// for a screen reader; each option is a radio button that says whether it is the chosen one. What is raised is drawn
/// where the chosen option is in the frame being drawn, and glides to the option chosen next.
pub fn segmented<T: PartialEq + Clone + 'static>(
    id: &str,
    name: SharedString,
    current: &T,
    options: Vec<Segment<T>>,
    on_change: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    row_of((id, Size::Usual), name, current, options, on_change, cx)
}

/// [`segmented`], smaller.
pub fn segmented_small<T: PartialEq + Clone + 'static>(
    id: &str,
    name: SharedString,
    current: &T,
    options: Vec<Segment<T>>,
    on_change: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    row_of((id, Size::Small), name, current, options, on_change, cx)
}

fn row_of<T: PartialEq + Clone + 'static>(
    (id, size): (&str, Size),
    name: SharedString,
    current: &T,
    options: Vec<Segment<T>>,
    on_change: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let (tall, pad, text) = match size {
        Size::Usual => (6., 2.5, theme::size::XS),
        Size::Small => (5., 2., theme::size::XXS),
    };
    let t = theme::tokens(cx);
    let on_change: OnChoose<T> = Rc::new(on_change);
    let (over, ring) = (t.foreground, t.ring);
    let chosen = options.iter().position(|option| &option.value == current);
    // Where the chosen option is in the trough, told as the frame is laid out and read as it is painted.
    let place: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
    let told = place.clone();
    row_start()
        .on_children_prepainted(move |drawn, _, _| {
            // The first is the raised part's own, as large as the trough.
            let at = chosen.and_then(|chosen| Some((drawn.first()?, drawn.get(chosen + 1)?)));
            told.set(at.map(|(trough, option)| Bounds::new(option.origin - trough.origin, option.size)));
        })
        .id(SharedString::from(id.to_owned()))
        .role(Role::RadioGroup)
        .aria_label(name)
        .test_support()
        .relative()
        // Many choices take a second line where one has no room for them.
        .flex_wrap()
        .p(px(2.))
        .gap(px(2.))
        .rounded(theme::size::RADIUS_LG)
        .bg(t.foreground.opacity(0.06))
        .child(raised(chosen, place, cx))
        .children(options.into_iter().enumerate().map(|(i, option)| {
            let Segment {
                value,
                label,
                title,
                hint,
                color,
                count,
            } = option;
            let count = count.map(format_count);
            let said = title.clone().unwrap_or_else(|| label.clone());
            let said = match &count {
                Some(count) => SharedString::from(format!("{said} ({count})")),
                None => said,
            };
            let chosen = chosen == Some(i);
            let on_change = on_change.clone();
            row_start()
                .id(SharedString::from(format!("{id}-{i}")))
                .role(Role::RadioButton)
                .aria_label(said)
                .aria_toggled(if chosen { Toggled::True } else { Toggled::False })
                .test_support()
                .tab_index(0)
                .flex_none()
                .justify_center()
                .gap(space(1.5))
                .h(space(tall))
                .px(space(pad))
                .rounded(theme::size::RADIUS)
                .border_1()
                .border_color(transparent_black())
                .text_size(text)
                .cursor_pointer()
                .map(|option| {
                    if chosen {
                        option.text_color(over).font_weight(FontWeight::MEDIUM)
                    } else {
                        option
                            .text_color(t.muted_foreground)
                            .hover(move |style| style.text_color(over))
                    }
                })
                .focus_visible(move |style| style.border_color(ring))
                .when_some(hint.or(title), |option, tip| {
                    option.tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                })
                // A press leaves the keyboard where it is, as a button's does.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(move |_, window, cx| on_change(value.clone(), window, cx))
                .children(color.map(|color| div().flex_none().size(space(2.5)).rounded_full().bg(color)))
                .child(label)
                .children(count.map(|count| div().text_color(t.muted_foreground).child(count)))
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::Marker;
    use crate::kit::prelude::{Bounds, point, px, size};
    use crate::theme::motion::BASE;

    /// What is raised under the chosen option glides to the one chosen next, from where it is drawn. Under the
    /// first one chosen it is simply there, as it is under each with motion reduced, and nothing is raised while
    /// none is chosen.
    #[test]
    fn the_raised_part_glides_to_the_option_chosen_next() {
        let option = |left: f32, wide: f32| Bounds::new(point(px(left), px(2.)), size(px(wide), px(20.)));
        let (first, second, third) = (option(2., 40.), option(44., 60.), option(106., 50.));
        let start = std::time::Instant::now();
        let mut marker = Marker::default();
        assert_eq!(marker.told(Some(0), Some(first), start, false), (Some(first), false));
        // Another is chosen: a frame of the way already, and no further than that.
        let (at, moving) = marker.told(Some(1), Some(second), start, false);
        let at = at.expect("marked");
        assert!(moving && at.left() > first.left() && at.left() < px(12.), "{at:?}");
        let half = start + BASE / 2;
        let (midway, moving) = marker.told(Some(1), Some(second), half, false);
        let midway = midway.expect("marked");
        assert!(
            moving && midway.left() > at.left() && midway.left() < second.left(),
            "{midway:?}"
        );
        assert!(
            midway.size.width > first.size.width && midway.size.width < second.size.width,
            "{midway:?}"
        );
        // One more on the way: it goes on from where it is drawn.
        let (turned, moving) = marker.told(Some(2), Some(third), half, false);
        let turned = turned.expect("marked");
        assert!(
            moving && turned.left() >= midway.left() && turned.left() < midway.left() + px(12.),
            "{turned:?}"
        );
        assert_eq!(
            marker.told(Some(2), Some(third), half + BASE, false),
            (Some(third), false)
        );
        assert_eq!(
            marker.told(Some(0), Some(first), half + BASE, true),
            (Some(first), false),
            "motion reduced"
        );
        assert_eq!(
            marker.told(None, Some(first), half + BASE, false),
            (None, false),
            "none is chosen"
        );
        assert_eq!(
            marker.told(Some(1), Some(second), half + BASE, false),
            (Some(second), false)
        );
    }
}
