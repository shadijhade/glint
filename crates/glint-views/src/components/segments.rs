//! A few options in a row, of which one is chosen: a trough with the chosen one raised out of it, wherever one of two to
//! seven things is picked (Settings, the span of a history, the parts of a tool).

use crate::kit::prelude::*;
use crate::theme;
use glint_model::format::format_count;
use std::rc::Rc;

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

/// The row of `options`, found by `id` and each option by `id`, a dash and its place. `name` is what the choice is called
/// for a screen reader; each option is a radio button that says whether it is the chosen one.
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
    // What stands out of the trough: white in the light, lighter than the card in the dark.
    let raised = if t.dark {
        t.foreground.opacity(0.16)
    } else {
        t.background
    };
    let (over, ring) = (t.foreground, t.ring);
    row_start()
        .id(SharedString::from(id.to_owned()))
        .role(Role::RadioGroup)
        .aria_label(name)
        .test_support()
        // Many choices take a second line where one has no room for them.
        .flex_wrap()
        .p(px(2.))
        .gap(px(2.))
        .rounded(theme::size::RADIUS_LG)
        .bg(t.foreground.opacity(0.06))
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
            let chosen = &value == current;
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
                        option
                            .bg(raised)
                            .text_color(over)
                            .font_weight(FontWeight::MEDIUM)
                            .shadow(theme::elevation::raised(cx))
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
                .on_click(move |_, window, cx| on_change(value.clone(), window, cx))
                .children(color.map(|color| div().flex_none().size(space(2.5)).rounded_full().bg(color)))
                .child(label)
                .children(count.map(|count| div().text_color(t.muted_foreground).child(count)))
        }))
        .into_any_element()
}
