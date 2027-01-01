//! Choosing how an icon looks that Glint draws: its color, and the sign on it. The icons of plugins and those of folders are
//! chosen so.

use super::settings::widgets;
use crate::dialogs::hint;
use crate::kit::prelude::*;
use crate::{art, t, theme};

/// What the person has chosen, given to the view that asks.
type Take<V, T> = fn(&mut V, T, &mut Context<V>);

/// The colors to choose from, `all` with their names, and which of them is `chosen`. What their IDs are called begins with
/// `id`.
pub(crate) fn colors<V: 'static>(
    id: &str,
    all: impl IntoIterator<Item = (SharedString, Background)>,
    chosen: Option<usize>,
    take: Take<V, usize>,
    t: &theme::Tokens,
    cx: &Context<V>,
) -> AnyElement {
    let ring = t.ring;
    let each = SharedString::from(format!("{id}-ground"));
    let colors = all.into_iter().enumerate().map(|(nth, (name, color))| {
        let tip = name.clone();
        let is_chosen = chosen == Some(nth);
        div()
            .id((each.clone(), nth))
            .role(Role::RadioButton)
            .aria_label(name)
            .aria_toggled(toggled(is_chosen))
            .test_support()
            .tab_index(0)
            .flex_none()
            .size(space(7.))
            .p(px(2.))
            .rounded_full()
            .border_2()
            .border_color(if is_chosen { t.primary } else { transparent_black() })
            .focus_visible(move |style| style.border_color(ring))
            .cursor_pointer()
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                take(this, nth, cx);
                cx.notify();
            }))
            .child(div().size_full().rounded_full().bg(color))
    });
    row_start()
        .id(widgets::id(&[id, "grounds"]))
        .role(Role::RadioGroup)
        .aria_label(t!("Color"))
        .test_support()
        .flex_wrap()
        .gap(space(1.))
        .children(colors)
        .into_any_element()
}

/// The signs to choose from: some that go with the icon, and every other one by its name.
pub(crate) struct Signs {
    /// What the names of their IDs begin with.
    id: &'static str,
    /// Those that are offered while nobody looks for another. There are more than a thousand.
    offered: &'static [IconName],
    /// Whether there can be no sign, which is the first to choose then.
    can_be_none: bool,
    looked_for: Entity<InputState>,
    _heard: [Subscription; 2],
}

impl Signs {
    pub(crate) fn new<V: 'static>(
        id: &'static str,
        offered: &'static [IconName],
        can_be_none: bool,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let looked_for = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Look for a sign")));
        let heard = [
            cx.subscribe(&looked_for, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            escape_clears(&looked_for, cx),
        ];
        Self {
            id,
            offered,
            can_be_none,
            looked_for,
            _heard: heard,
        }
    }

    /// The box in which another one is looked for.
    pub(crate) fn search(&self, t: &theme::Tokens) -> Div {
        let search = Input::new(&self.looked_for)
            .small()
            .prefix(icon(IconName::Search).size_3p5().text_color(t.muted_foreground))
            .cleanable(true)
            .aria_label(t!("Look for a sign"));
        div().w(space(48.)).flex_none().child(search)
    }

    /// Those that are offered, or go with what is looked for, and which one is `chosen`. They take `rows` rows, so that
    /// nothing moves while another is looked for.
    pub(crate) fn to_choose<V: 'static>(
        &self,
        chosen: Option<IconName>,
        rows: f32,
        take: Take<V, Option<IconName>>,
        t: &theme::Tokens,
        cx: &Context<V>,
    ) -> AnyElement {
        let looked_for = self.looked_for.read(cx).value();
        let is_looked_for = !looked_for.trim().is_empty();
        let offered = if is_looked_for {
            art::signs_like(&looked_for, self.offered.len())
        } else {
            let named = |sign: &IconName| (art::name_of_sign(*sign), *sign);
            self.offered.iter().map(named).collect()
        };
        let nothing = offered
            .is_empty()
            .then(|| hint(t!("No sign is called that. Their names are in English."), t));
        let none = (self.can_be_none && !is_looked_for).then(|| {
            let id = widgets::id(&[self.id, "no-sign"]);
            let is_chosen = chosen.is_none();
            let sign = as_written(IconName::Ban).size_4().text_color(t.muted_foreground);
            to_choose(
                id,
                // For translators: the icon of a folder without a small picture (a sign) on it.
                t!("No sign"),
                is_chosen,
                sign,
                move |this, cx| take(this, None, cx),
                t,
                cx,
            )
        });
        let signs = offered.into_iter().map(|(name, sign)| {
            let id = widgets::id(&[self.id, "sign", &name]);
            // Its name is one of Lucide's, of several words at times.
            let called = SharedString::from(name.replace('-', " "));
            let is_chosen = chosen == Some(sign);
            let shown = as_written(sign).size_4().text_color(t.foreground);
            to_choose(
                id,
                called,
                is_chosen,
                shown,
                move |this, cx| take(this, Some(sign), cx),
                t,
                cx,
            )
        });
        row_start()
            .id(widgets::id(&[self.id, "signs"]))
            .role(Role::RadioGroup)
            .aria_label(t!("Sign"))
            .test_support()
            .flex_wrap()
            .min_h(space(8. * rows + 0.75 * (rows - 1.)))
            .items_start()
            .content_start()
            .gap(space(0.75))
            .children(none)
            .children(signs)
            .children(nothing)
            .into_any_element()
    }
}

/// A sign that can be chosen, as `shown`.
fn to_choose<V: 'static>(
    id: SharedString,
    called: SharedString,
    is_chosen: bool,
    shown: Svg,
    take: impl Fn(&mut V, &mut Context<V>) + 'static,
    t: &theme::Tokens,
    cx: &Context<V>,
) -> AnyElement {
    let (over, ring) = (t.accent, t.ring);
    let tip = called.clone();
    div()
        .id(id)
        .role(Role::RadioButton)
        .aria_label(called)
        .aria_toggled(toggled(is_chosen))
        .test_support()
        .tab_index(0)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(space(8.))
        .rounded(theme::size::RADIUS)
        .border_1()
        .border_color(if is_chosen { t.primary } else { transparent_black() })
        .when(is_chosen, |sign| sign.bg(t.primary.opacity(0.08)))
        .hover(move |style| style.bg(over))
        .focus_visible(move |style| style.border_color(ring))
        .cursor_pointer()
        .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
        .on_click(cx.listener(move |this, _, _, cx| {
            take(this, cx);
            cx.notify();
        }))
        .child(shown)
        .into_any_element()
}

pub(crate) fn toggled(is_chosen: bool) -> Toggled {
    if is_chosen { Toggled::True } else { Toggled::False }
}

/// `sign` with the lines that it is written with into an icon, whichever were chosen for Glint's own signs.
pub(crate) fn as_written(sign: IconName) -> Svg {
    svg().flex_none().path(sign.path())
}
