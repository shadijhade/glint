//! What is round a page of Settings: the list of pages with the search box over it, the page's title, and what the search
//! found.

use super::pages::{self, Group, Page};
use super::{SettingsView, widgets};
use crate::components::moved::drags_by;
use crate::kit::prelude::*;
use crate::theme::glass::{Pane, is_glass};
use crate::{i18n, t, theme};

/// How wide the list of pages is, in spacing units, and the strip of their signs that takes its place in a narrow window.
const LIST: f32 = 56.;
const STRIP: f32 = 13.;
/// What is free on each side of what is on a page.
pub(super) const PAGE_PAD: f32 = 8.;

/// How much room there is for what is on a page, from side to side, in Settings that are so `wide`.
pub(super) fn room_of_page(wide: Pixels, narrow: bool, cx: &App) -> Pixels {
    let list = if narrow { STRIP } else { LIST };
    wide - space(list + PAGE_PAD * 2.).to_pixels(theme::rem_size(cx))
}

/// How a page's row in the list looks.
#[derive(Clone, Copy)]
struct Look {
    /// Its place in the list.
    at: usize,
    /// It is the page shown.
    chosen: bool,
    /// The keyboard is on it.
    lit: bool,
    /// The window has room for its sign alone.
    narrow: bool,
}

impl SettingsView {
    /// The pages in groups, under the search box; in a `narrow` window only their signs.
    pub(super) fn side(
        &mut self,
        narrow: bool,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let searching = !self.search.read(cx).value().is_empty();
        let by_keyboard = self.pages.is_focused(window) && window.last_input_was_keyboard();
        let updates = self.tools.read(cx).counts().updates;
        let can_scroll = self.can_scroll(window, cx);
        let mut items: Vec<AnyElement> = Vec::new();
        let mut shown = None;
        let mut last_group = None;
        for (at, page) in Page::ALL.into_iter().enumerate() {
            let group = page.group();
            if last_group.replace(group) != Some(group) {
                items.extend(Self::group_start(group, narrow, t));
            }
            let chosen = page == self.page && !searching;
            if chosen && can_scroll && std::mem::take(&mut self.reveal_page) {
                shown = Some(items.len());
            }
            let look = Look {
                at,
                chosen,
                lit: page == self.page && by_keyboard,
                narrow,
            };
            items.push(Self::page_row(page, look, updates, t, cx));
        }
        if let Some(at) = shown {
            self.reveal_item(at, items.len());
        }
        let list = col()
            .id("settings-sections")
            .role(Role::TabList)
            .aria_label(t!("Settings sections"))
            .test_support()
            .aria_size_of_set(Page::ALL.len())
            .track_focus(&self.pages)
            .on_key_down(cx.listener(Self::page_key))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.side_scroll)
            .gap(space(0.25))
            .px(space(2.5))
            .pb(space(3.))
            .children(items);
        // It fades out at its foot while there is more of it below than the air under its last page.
        let below = self.side_scroll.max_offset().y + self.side_scroll.offset().y;
        // On glass there is no color to fade out in.
        let more = below > theme::rem_size(cx) * 0.8 && !is_glass(Pane::Floating, cx);
        // As round as the dialog inside its border, whose corners it has.
        let corner = theme::size::RADIUS_XL - px(1.);
        let list = div()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(list)
            .children(more.then(|| {
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(space(8.))
                    .map(|fade| {
                        if i18n::is_rtl() {
                            fade.rounded_br(corner)
                        } else {
                            fade.rounded_bl(corner)
                        }
                    })
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(t.chrome.opacity(0.), 0.),
                        linear_color_stop(t.chrome, 1.),
                    ))
            }));
        let side = col()
            .flex_none()
            .h_full()
            .w(space(if narrow { STRIP } else { LIST }))
            .bg(theme::glass::side(t.chrome, cx))
            .text_color(t.foreground)
            .border_color(t.border);
        let side = if i18n::is_rtl() {
            side.border_l_1().rounded_tr(corner).rounded_br(corner)
        } else {
            side.border_r_1().rounded_tl(corner).rounded_bl(corner)
        };
        if narrow {
            return side.pt(space(3.)).child(list);
        }
        let top = div()
            .flex_none()
            .px(space(4.5))
            .pt(space(4.5))
            .pb(space(3.))
            .text_size(theme::size::SM)
            .font_weight(FontWeight::SEMIBOLD)
            .child(t!("Settings"));
        side.child(drags_by(top, "settings-side-top", cx))
            .child(self.search_box(t).px(space(2.5)).pb(space(2.)))
            .child(list)
    }

    /// Whether the list can scroll to a page. The first time it is drawn it doesn't know yet where its pages are, and
    /// scrolls to nothing: then it is drawn once more.
    fn can_scroll(&self, window: &Window, cx: &mut Context<Self>) -> bool {
        let was_drawn = self.side_scroll.children_count() > 0;
        if !was_drawn {
            let id = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(id));
        }
        was_drawn
    }

    /// Scrolls to the list's item `at` of `count`: a page that was opened from elsewhere can be out of sight. The one next
    /// to it comes into view with it, so that it isn't at the very edge.
    fn reveal_item(&self, at: usize, count: usize) {
        // Where the rows are is told as if nothing were scrolled.
        let scrolled = self.side_scroll.offset().y;
        let above = |row: Bounds<Pixels>| row.top() + scrolled < self.side_scroll.bounds().top();
        let next = if self.side_scroll.bounds_for_item(at).is_some_and(above) {
            at.saturating_sub(1)
        } else {
            (at + 1).min(count - 1)
        };
        self.side_scroll.scroll_to_item(next);
    }

    /// The box that searches every page.
    fn search_box(&self, t: &theme::Tokens) -> Stateful<Div> {
        div().id("settings-search").flex_none().child(
            Input::new(&self.search)
                .small()
                .prefix(icon(IconName::Search).size_3p5().text_color(t.muted_foreground))
                .cleanable(true)
                .aria_label(t!("Search settings")),
        )
    }

    /// What is over a group of pages: its heading, or a line in a `narrow` window. Nothing is over the first.
    fn group_start(group: Group, narrow: bool, t: &theme::Tokens) -> Option<AnyElement> {
        let heading = group.heading()?;
        if narrow {
            let line = div().flex_none().h(px(1.)).mx(space(1.5)).my(space(1.5)).bg(t.border);
            return Some(line.into_any_element());
        }
        let heading = div()
            .flex_none()
            .px(space(2.))
            .pt(space(3.5))
            .pb(space(1.))
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.muted_foreground)
            .child(heading);
        Some(heading.into_any_element())
    }

    /// A page in the side list, with the count of updates waiting on the Tools page.
    fn page_row(page: Page, look: Look, updates: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Look {
            at,
            chosen,
            lit,
            narrow,
        } = look;
        let name = page.name();
        let (over, foreground, pressed) = (t.accent, t.foreground, t.pressed);
        let badge = (page == Page::Tools && updates > 0).then(|| {
            div()
                .flex_none()
                .px(space(1.5))
                .rounded_full()
                .bg(t.primary)
                .text_size(theme::size::XXS)
                .text_color(t.primary_foreground)
                .child(updates.to_string())
        });
        let sign =
            icon(page.icon())
                .size_4()
                .flex_none()
                .text_color(if chosen { t.primary } else { t.muted_foreground });
        // A row of its own rather than the kit's button, which centres its label: a list of names reads from the
        // start edge, each behind its sign.
        let row = row_start()
            .id(widgets::id(&["settings-nav", page.slot()]))
            .role(Role::Tab)
            .aria_label(name.clone())
            .aria_selected(chosen)
            .aria_position_in_set(at)
            .when(lit, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .w_full()
            .flex_none()
            .h(space(7.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(if lit { t.ring } else { transparent_black() })
            .cursor_pointer()
            .text_color(foreground)
            .when(chosen, |row| row.bg(t.current).font_weight(FontWeight::MEDIUM))
            .when(!chosen, |row| row.hover(move |style| style.bg(over)))
            .active(move |style| style.bg(pressed))
            .on_click(cx.listener(move |this, _, window, cx| this.show_page(page, window, cx)));
        if narrow {
            return row
                .justify_center()
                .tooltip(move |window, cx| tooltip(name.clone(), window, cx))
                .child(sign)
                .into_any_element();
        }
        row.gap(space(2.5))
            .px(space(2.))
            .child(sign)
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(badge)
            .into_any_element()
    }

    /// The top of the page: its name and what it is for, or how the search went, and a `picture` under that where the page
    /// has one. It stays while the page scrolls under it, since the dialog's close button is over its end. In a `narrow`
    /// window it has the search box. Settings are dragged by it, as by what is over the list of pages.
    pub(super) fn page_header(
        &self,
        found: Option<usize>,
        narrow: bool,
        picture: Option<Div>,
        t: &theme::Tokens,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let page = self.page;
        let (title, about) = match found {
            None => (page.name(), page.about()),
            Some(0) => (t!("Search settings"), t!("Nothing found")),
            Some(count) => (
                t!("Search settings"),
                glint_model::format::plural_sentence(count, "{n} setting found", "{n} settings found", &[]).into(),
            ),
        };
        let scrolled = self.scroll.offset().y < px(-1.);
        let words = col()
            .id("settings-page-header")
            .role(Role::Heading)
            .aria_label(title.clone())
            .aria_description(about.clone())
            .test_support()
            .gap(space(3.))
            .px(space(PAGE_PAD))
            .pt(space(6.))
            .pb(space(4.))
            .child(
                col()
                    // Clear of the close button.
                    .map(|words| {
                        if i18n::is_rtl() {
                            words.pl(space(8.))
                        } else {
                            words.pr(space(8.))
                        }
                    })
                    .min_w_0()
                    .gap(space(0.5))
                    .child(
                        div()
                            .text_size(rems(1.375))
                            .line_height(rems(1.75))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_color(t.muted_foreground).child(about)),
            )
            .children(narrow.then(|| {
                // What is pressed in it is its own.
                self.search_box(t)
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            }));
        let top = col()
            .flex_none()
            .border_b_1()
            .border_color(if scrolled { t.border } else { transparent_black() })
            .child(words)
            .children(picture.map(|picture| picture.px(space(PAGE_PAD)).pb(space(4.))));
        drags_by(top, "settings-page-top", cx)
    }

    /// What the search found: a row for each, which opens its page.
    pub(super) fn results(
        found: &[&'static pages::Entry],
        query: &str,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if found.is_empty() {
            let nothing = t!("No setting matches “{words}”", words = query);
            return div()
                .id("settings-nothing-found")
                .role(Role::Status)
                .aria_label(nothing.clone())
                .test_support()
                .py(space(10.))
                .text_center()
                .text_color(t.muted_foreground)
                .child(nothing)
                .into_any_element();
        }
        let rows = found.iter().enumerate();
        let rows = rows.map(|(i, entry)| Self::result((i, found.len()), entry, t, cx));
        widgets::card(rows.collect(), t).into_any_element()
    }

    /// The `i`th of the `count` settings that were found: its page's sign, its name and its page.
    fn result(
        (i, count): (usize, usize),
        entry: &'static pages::Entry,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (over, ring) = (t.accent, t.ring);
        let (page, label) = (entry.page.name(), i18n::translate(entry.label));
        widgets::pressed_row(i, count)
            .id(widgets::id(&["settings-found", &i.to_string()]))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{page} › {label}")))
            .test_support()
            .tab_index(0)
            .w_full()
            .gap(space(3.))
            .px(space(4.))
            .py(space(2.5))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(move |style| style.bg(over))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_found(entry, window, cx);
                // The row goes, so the keyboard goes on into the page.
                window.focus(&this.focus, cx);
            }))
            .child(
                icon(entry.page.icon())
                    .size_4()
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(div().flex_1().min_w_0().child(label))
            .child(
                div()
                    .flex_none()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(page),
            )
            .child(widgets::leads_on(t))
            .into_any_element()
    }
}
