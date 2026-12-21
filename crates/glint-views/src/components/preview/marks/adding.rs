//! The box that adds a tag. It is out while it is in use: it has the keyboard, or holds a tag that wasn't added. While
//! one is typed, a list beside it suggests those in use.

use super::marks_id;
use crate::components::preview::cover::Cover;
use crate::dialogs::tags::suggest::{MOST_SUGGESTED, Suggesting, step};
use crate::dialogs::tags::{is_comma, parse_typed, tag_color};
use crate::explorer::tags::{self, has_tag};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::kit::{Z_POPUP, one_line};
use crate::{core_bridge, i18n, state, t, theme};
use glint_model::marks::label_of;
use glint_model::num::nearest_f32;
use gpui_kit::accesskit::Live;
use gpui_kit::{Task, actions};
use std::cell::Cell;
use std::rc::Rc;

actions!(
    glint_add_tag,
    [
        /// Down in the box: the next suggestion. With no list yet, it opens one.
        NextSuggested,
        /// Up in the box: the suggestion before.
        PreviousSuggested
    ]
);

/// The key context of the box and its list.
pub(super) const CONTEXT: &str = "AddTag";

/// The height of one suggestion, in spacing units.
const ROW: f32 = 6.;
/// What is around the suggestions, in spacing units.
const PADDING: f32 = 1.;
/// The list is as wide as the box, and at least this, in spacing units.
const LEAST_WIDE: f32 = 40.;
/// Between the box and the list.
const GAP: Pixels = px(4.);
/// Between the list and the window's edges.
const MARGIN: Pixels = px(4.);

/// The person adds these tags. The items have none of them, as far as is known.
pub(super) struct Add(pub(super) Vec<String>);

/// Which side of the box the list is on, and how tall it can be there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    above: bool,
    room: Pixels,
}

impl Place {
    /// Below `field` when a list `tall` fits there, or else where there is more room.
    fn beside(field: Bounds<Pixels>, window: Size<Pixels>, tall: Pixels) -> Self {
        let below = window.height - MARGIN - field.bottom() - GAP;
        let above = field.top() - GAP - MARGIN;
        if tall <= below || below >= above {
            Self {
                above: false,
                room: below,
            }
        } else {
            Self {
                above: true,
                room: above,
            }
        }
    }
}

/// The suggestions on screen.
struct List {
    tags: Vec<String>,
    /// The one the arrows are on, which Enter adds.
    picked: Option<usize>,
    place: Place,
    /// Above the box is the preview, which may be one that Windows draws over everything.
    _cover: Option<Cover>,
}

/// The box that adds a tag.
pub(super) struct AddTag {
    prefix: SharedString,
    input: Entity<InputState>,
    /// The tags every item has: neither suggested nor added again.
    have: Vec<String>,
    suggesting: Suggesting,
    list: Option<List>,
    scroll: ScrollHandle,
    /// Where the box was drawn last, in the window.
    field: Rc<Cell<Bounds<Pixels>>>,
    asking: Keep<Task<()>>,
    _heard: Subscription,
}

impl EventEmitter<Add> for AddTag {}

impl AddTag {
    pub(super) fn new(prefix: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Add a tag")));
        let heard = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Focus => this.look_for_tags(window, cx),
            InputEvent::Change => this.typed(window, cx),
            InputEvent::PressEnter { .. } => this.enter(window, cx),
            InputEvent::Blur => this.close(cx),
        });
        Self {
            prefix,
            input,
            have: Vec::new(),
            suggesting: Suggesting::default(),
            list: None,
            scroll: ScrollHandle::new(),
            field: Rc::default(),
            asking: Keep::default(),
            _heard: heard,
        }
    }

    #[cfg(test)]
    pub(super) fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    /// Takes the tags every item has.
    pub(super) fn set_have(&mut self, have: Vec<String>) {
        self.have = have;
    }

    pub(super) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// Whether there is something in the box for Enter to add.
    pub(super) fn has_text(&self, cx: &App) -> bool {
        !self.input.read(cx).value().trim().is_empty()
    }

    /// Whether the box is drawn: it is in use.
    pub(super) fn is_out(&self, window: &Window, cx: &App) -> bool {
        self.has_keyboard(window, cx) || self.has_text(cx)
    }

    /// Brings the box out: it is drawn while it has the keyboard.
    pub(super) fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Empties the box and closes its list.
    pub(super) fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.close(cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.list = None;
        cx.notify();
    }

    /// The box has the keyboard: finds out which tags there are to suggest.
    fn look_for_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        self.suggesting.look_here(cx);
        let in_use = tags::hub(cx).read(cx).backend().tags_in_use();
        self.asking.hold(cx.spawn_in(window, async move |this, cx| {
            // Where they can't be told, the tags used lately are still there to suggest.
            let Ok(in_use) = core_bridge::call(in_use).await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                this.suggesting.learn(in_use);
                if this.has_keyboard(window, cx) && this.has_text(cx) {
                    let picked = this.picked();
                    this.suggest(picked.as_deref(), window, cx);
                }
            })
            .ok();
        }));
    }

    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).value().contains(is_comma) {
            self.add_typed(window, cx);
        } else {
            self.suggest(None, window, cx);
        }
    }

    /// The suggestion the arrows are on.
    fn picked(&self) -> Option<String> {
        let list = self.list.as_ref()?;
        list.tags.get(list.picked?).cloned()
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.picked() {
            Some(tag) => self.add(vec![tag], window, cx),
            None => self.add_typed(window, cx),
        }
    }

    fn add_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = parse_typed(&self.input.read(cx).value());
        self.add(typed, window, cx);
    }

    /// Asks for those of `tags` that the items don't have, and empties the box for the next one.
    fn add(&mut self, tags: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.clear(window, cx);
        let mut new: Vec<String> = Vec::new();
        for tag in tags {
            if !has_tag(&self.have, &tag) && !has_tag(&new, &tag) {
                new.push(tag);
            }
        }
        if !new.is_empty() {
            cx.emit(Add(new));
        }
    }

    /// The tags for what is typed. With nothing typed, those used lately and then the others in use.
    fn matching(&self, cx: &mut App) -> Vec<String> {
        let hub = tags::hub(cx);
        let recent = hub.read(cx).recent();
        let labels = &state::settings(cx).labels;
        if self.has_text(cx) {
            let typed = self.input.read(cx).value();
            self.suggesting.matching(&typed, recent, |tag| {
                has_tag(&self.have, tag) || label_of(labels, tag).is_some()
            })
        } else {
            let mut offer = self.suggesting.offered(recent, labels, usize::MAX);
            offer.retain(|tag| !has_tag(&self.have, tag));
            offer.truncate(MOST_SUGGESTED);
            offer
        }
    }

    /// Suggests tags for what is typed, if there is anything, with the arrows on `picked`.
    fn suggest(&mut self, picked: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let tags = if self.has_text(cx) {
            self.matching(cx)
        } else {
            Vec::new()
        };
        let picked = picked.and_then(|picked| tags.iter().position(|tag| tag == picked));
        self.show(tags, picked, window, cx);
    }

    /// Opens the list on `tags` with `picked` chosen, or closes it when there are none.
    fn show(&mut self, tags: Vec<String>, picked: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll.scroll_to_item(picked.unwrap_or(0));
        self.list = (!tags.is_empty()).then(|| {
            let rows = space(ROW * nearest_f32(tags.len()) + 2. * PADDING).to_pixels(window.rem_size());
            let place = Place::beside(self.field.get(), window.viewport_size(), rows + px(2.));
            List {
                _cover: place.above.then(|| Cover::new(cx)),
                tags,
                picked,
                place,
            }
        });
        cx.notify();
    }

    /// Up and Down: the suggestion before or after. Down opens the list where there is none.
    fn step(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(list) = &mut self.list {
            list.picked = step(list.picked, list.tags.len(), down);
            if let Some(at) = list.picked {
                self.scroll.scroll_to_item(at);
            }
            cx.notify();
            return;
        }
        let tags = if down { self.matching(cx) } else { Vec::new() };
        if tags.is_empty() {
            cx.propagate();
        } else {
            self.show(tags, Some(0), window, cx);
        }
    }
}

impl AddTag {
    fn row(&self, at: usize, tag: &str, picked: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let name = SharedString::from(tag.to_string());
        let chosen = tag.to_string();
        align_row(2.)
            .id((marks_id(&self.prefix, "suggestion"), at))
            .role(Role::ListBoxOption)
            .aria_label(name.clone())
            .aria_selected(picked)
            // The keyboard stays in the box, so a screen reader has to be told.
            .when(picked, |row| row.aria_live(Live::Polite))
            .test_support()
            .flex_none()
            .h(space(ROW))
            .px(space(2.))
            .items_center()
            .rounded(theme::size::RADIUS_SM)
            .cursor_pointer()
            .when(picked, |row| row.bg(t.accent))
            .hover(|row| row.bg(t.accent))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, window, cx| this.add(vec![chosen.clone()], window, cx)))
            .child(div().flex_none().size(space(2.)).rounded_full().bg(tag_color(tag)))
            .child(one_line((marks_id(&self.prefix, "suggestion-name"), at), isolate(name)))
            .into_any_element()
    }

    fn list(&self, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let List {
            tags, picked, place, ..
        } = self.list.as_ref()?;
        let rows: Vec<AnyElement> = tags
            .iter()
            .enumerate()
            .map(|(at, tag)| self.row(at, tag, *picked == Some(at), t, cx))
            .collect();
        let field = self.field.get();
        let wide = field.size.width.max(space(LEAST_WIDE).to_pixels(window.rem_size()));
        let panel = col()
            .id(marks_id(&self.prefix, "suggestions"))
            .role(Role::ListBox)
            .aria_label(t!("Suggested tags"))
            .test_support()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close(cx)))
            .w(wide)
            .max_h(place.room)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(space(PADDING))
            .rounded(theme::size::RADIUS_SHEET)
            .border_1()
            .border_color(t.stroke)
            .bg(t.popover)
            .text_color(t.popover_foreground)
            .text_size(theme::size::XS)
            .text_start()
            .shadow(theme::elevation::floating(cx))
            .children(rows);
        // The corner of the list that is at the box's corner on that side, where lines begin.
        let (corner, at) = match (place.above, i18n::is_rtl()) {
            (false, false) => (Anchor::TopLeft, field.bottom_left() + point(px(0.), GAP)),
            (false, true) => (Anchor::TopRight, field.bottom_right() + point(px(0.), GAP)),
            (true, false) => (Anchor::BottomLeft, field.origin - point(px(0.), GAP)),
            (true, true) => (Anchor::BottomRight, field.top_right() - point(px(0.), GAP)),
        };
        Some(
            deferred(
                anchored()
                    .position(at)
                    .anchor(corner)
                    .snap_to_window_with_margin(MARGIN)
                    .child(leaves(
                        marks_id(&self.prefix, "suggestions"),
                        arrives(marks_id(&self.prefix, "suggestions-in"), panel, Arrival::pop()),
                    )),
            )
            .with_priority(Z_POPUP),
        )
    }
}

impl Render for AddTag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let field = self.field.clone();
        div()
            .key_context(CONTEXT)
            .relative()
            .w_full()
            .on_action(cx.listener(|this, _: &NextSuggested, window, cx| this.step(true, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousSuggested, window, cx| this.step(false, window, cx)))
            .child(
                Input::new(&self.input)
                    .small()
                    .role(Role::EditableComboBox)
                    .aria_label(t!("Add a tag"))
                    .aria_expanded(self.list.is_some()),
            )
            .child(
                canvas(move |bounds, _, _| field.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .children(self.list(&t, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(top: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(20.), px(top)), size(px(200.), px(24.)))
    }

    #[test]
    fn the_list_is_below_the_box_unless_it_only_fits_above() {
        let window = size(px(600.), px(500.));
        let below = Place::beside(field(100.), window, px(200.));
        assert_eq!((below.above, below.room), (false, px(500. - 4. - 124. - 4.)));
        let above = Place::beside(field(400.), window, px(200.));
        assert_eq!((above.above, above.room), (true, px(400. - 4. - 4.)));
    }

    #[test]
    fn a_list_that_fits_on_neither_side_is_where_there_is_more_room() {
        let window = size(px(600.), px(300.));
        assert!(!Place::beside(field(100.), window, px(200.)).above);
        assert!(Place::beside(field(180.), window, px(200.)).above);
    }
}
