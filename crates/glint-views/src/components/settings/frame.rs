//! What is round a page of Settings: the list of pages with the search box over it, the page's title, and what the search
//! found.

use super::pages::{self, Group, Page};
use super::{SettingsView, widgets};
use crate::kit::prelude::*;
use crate::theme::glass::{Pane, is_glass};
use crate::{i18n, t, theme};

/// How wide the list of pages is, in spacing units, and the strip of their signs that takes its place in a narrow window.
const LIST: f32 = 56.;
const STRIP: f32 = 13.;

impl SettingsView {
    /// The pages in groups, under the search box; in a `narrow` window only their signs.
    pub(super) fn side(&mut self, narrow: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let searching = !self.search.read(cx).value().is_empty();
        let updates = self.tools.read(cx).counts().updates;
        let mut items: Vec<AnyElement> = Vec::new();
        let mut shown = None;
        let mut last_group = None;
        for page in Page::ALL {
            let group = page.group();
            if last_group.replace(group) != Some(group) {
                items.extend(Self::group_start(group, narrow, t));
            }
            let chosen = page == self.page && !searching;
            if chosen && std::mem::take(&mut self.reveal_page) {
                shown = Some(items.len());
            }
            items.push(Self::page_row(page, (chosen, narrow), updates, t, cx));
        }
        // A page that was opened from elsewhere can be out of sight in the list. The one next to it comes into view with it,
        // so that it isn't at the very edge.
        if let Some(at) = shown {
            let above = |row: Bounds<Pixels>| row.top() < self.side_scroll.bounds().top();
            let next = if self.side_scroll.bounds_for_item(at).is_some_and(above) {
                at.saturating_sub(1)
            } else {
                (at + 1).min(items.len() - 1)
            };
            self.side_scroll.scroll_to_item(next);
        }
        let list = col()
            .id("settings-sections")
            .role(Role::Navigation)
            .aria_label(t!("Settings sections"))
            .test_support()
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
        side.child(
            div()
                .flex_none()
                .px(space(4.5))
                .pt(space(4.5))
                .pb(space(3.))
                .text_size(theme::size::SM)
                .font_weight(FontWeight::SEMIBOLD)
                .child(t!("Settings")),
        )
        .child(self.search_box(t).px(space(2.5)).pb(space(2.)))
        .child(list)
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
    fn page_row(
        page: Page,
        (chosen, narrow): (bool, bool),
        updates: usize,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = page.name();
        let (over, foreground, pressed, ring) = (t.accent, t.foreground, t.pressed, t.ring);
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
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_selected(chosen)
            .test_support()
            .tab_index(0)
            .w_full()
            .flex_none()
            .h(space(7.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .text_color(foreground)
            .when(chosen, |row| row.bg(t.current).font_weight(FontWeight::MEDIUM))
            .when(!chosen, |row| row.hover(move |style| style.bg(over)))
            .active(move |style| style.bg(pressed))
            .focus_visible(move |style| style.border_color(ring))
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

    /// The top of the page: its name and what it is for, or how the search went. It stays while the page scrolls under it,
    /// since the dialog's close button is over its end. In a `narrow` window it has the search box.
    pub(super) fn page_header(
        &self,
        found: Option<usize>,
        narrow: bool,
        t: &theme::Tokens,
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
        col()
            .id("settings-page-header")
            .role(Role::Heading)
            .aria_label(title.clone())
            .aria_description(about.clone())
            .test_support()
            .flex_none()
            .gap(space(3.))
            .px(space(8.))
            .pt(space(6.))
            .pb(space(4.))
            .border_b_1()
            .border_color(if scrolled { t.border } else { transparent_black() })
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
            .children(narrow.then(|| self.search_box(t)))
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
            .on_click(cx.listener(move |this, _, window, cx| this.open_found(entry, window, cx)))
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
