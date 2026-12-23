//! The bar over the gallery: the way back, which wall is seen, what finds a theme, and the window's own buttons.

use super::{Gallery, Section, TITLE_HIGH};
use crate::components::segments::{self, Segment};
use crate::kit::prelude::*;
use crate::t;
use crate::theme::{self, Tokens};

/// How wide the window is that has room for the gallery's name too, in rems.
const NAMED: f32 = 54.;
/// How wide the box that finds a theme is, and the narrowest it gets.
const FINDS: f32 = 80.;
const FINDS_LEAST: f32 = 19.;

impl Gallery {
    /// The bar.
    pub(super) fn title(&self, t: &Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let back = Button::new("gallery-back")
            .ghost()
            .small()
            .icon(back_icon())
            .tooltip(t!("Back"))
            .accessibility_label(t!("Back"))
            .on_click(cx.listener(|this, _, window, cx| {
                // It leads away from what waits, too.
                this.doing = None;
                this.back(window, cx);
            }));
        let named = window.viewport_size().width >= rems(NAMED).to_pixels(window.rem_size());
        let name = named.then(|| {
            div()
                .flex_none()
                .pe(2.)
                .text_size(rems(1.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t!("Themes"))
        });
        let search = Input::new(&self.search)
            .small()
            .cleanable(true)
            .prefix(icon(IconName::Search).size_3p5().text_color(t.muted_foreground))
            .aria_label(t!("Search the themes"));
        // Only what answers takes the pointer: the window is moved by all the rest.
        let part = |id: &'static str| div().id(id).test_support().occlude();
        let row = row_start()
            .absolute()
            .inset_0()
            .gap(space(2.))
            .child(part("gallery-way").flex_none().child(back))
            .children(name)
            .child(part("gallery-sections").flex_none().child(self.sections(cx)))
            .child(div().flex_1())
            .children(self.waits(named, t))
            // The narrowest window has no room for both of them.
            .children(
                self.stale(cx)
                    .filter(|_| self.doing.is_none())
                    .map(|stale| part("gallery-old").flex_none().child(stale)),
            )
            .child(
                part("gallery-find")
                    .flex_shrink_1()
                    .w(space(FINDS))
                    .min_w(space(FINDS_LEAST))
                    .pe(2.)
                    .child(search),
            );
        TitleBar::new()
            .h(TITLE_HIGH)
            .bg(theme::Ground::plain(transparent_black()))
            .border_b_0()
            .text_color(t.foreground)
            .child(row)
            .into_any_element()
    }

    /// The sign that the themes there are those from the last time, as no others can be had now. A press asks again.
    fn stale(&self, cx: &mut Context<Self>) -> Option<Button> {
        let hangs = self.section == Section::Community && !self.shelf.themes().is_empty();
        let why = self.failed.clone().filter(|_| hangs)?;
        let name = t!("The community's themes can't be reached: these are from the last time. Press to try again.");
        Some(
            Button::new("gallery-stale")
                .ghost()
                .small()
                .icon(IconName::CloudOff)
                .tooltip(SharedString::from(format!("{name}\n{why}")))
                .accessibility_label(name)
                .on_click(cx.listener(|this, _, window, cx| this.ask(window, cx))),
        )
    }

    /// Which of the walls is seen, with how much hangs on each.
    fn sections(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let own = self.own_count(cx);
        let known = !self.shelf.themes().is_empty();
        let sections = vec![
            Segment::new(Section::Community, t!("Community")).counted(known.then_some(self.found.len())),
            // For translators: themes that Glint makes up by itself, of the words that were typed or by chance.
            Segment::new(Section::Ideas, t!("Ideas")),
            Segment::new(Section::Yours, t!("Yours")).counted((own > 0).then_some(own)),
        ];
        segments::segmented(
            "gallery-section",
            t!("Themes"),
            &self.section,
            sections,
            move |section, window, cx| {
                this.update(cx, |this, cx| {
                    this.show(section, window, cx);
                    this.focus.focus(window, cx);
                })
                .ok();
            },
            cx,
        )
    }
}
