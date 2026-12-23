//! A theme's card: Glint's window dressed in it, its name, who made it and how many have it. A press puts it on.

use super::{Source, ThemesPanel};
use crate::components::settings::{picture, widgets};
use crate::components::studio::keep::{self, title};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::plural;
use glint_model::store::Settings;
use glint_model::style::{Listed, ThemeFile};

/// How wide the frame is, at both sides together, that says that a theme is on.
const FRAME: f32 = 8.;
/// How wide a card is at least, and at most.
pub(super) const LEAST: f32 = 224.;
const MOST: f32 = 360.;

/// What a card is drawn from.
pub(super) struct Card<'a> {
    pub(super) from: Source,
    pub(super) theme: &'a ThemeFile,
    /// What the community's list says of it.
    pub(super) listed: Option<&'a Listed>,
    /// How wide it is.
    pub(super) wide: f32,
}

impl Card<'_> {
    /// Who made it, and how many downloaded it.
    fn facts(&self) -> Vec<SharedString> {
        let author = &self.theme.author;
        let made_by = (!author.is_empty()).then(|| t!("by {author}", author = isolate(author.clone())));
        let count = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
        let downloads = self.listed.filter(|listed| listed.downloads > 0).map(|listed| {
            let all = plural(count(listed.downloads), "download");
            if listed.week > 0 {
                t!("{downloads}, {n} this week", downloads = all, n = listed.week)
            } else {
                all.into()
            }
        });
        made_by.into_iter().chain(downloads).collect()
    }

    /// The card, the `nth` of its gallery, with `action` beside its name.
    pub(super) fn draw(
        &self,
        nth: usize,
        s: &Settings,
        action: Option<AnyElement>,
        t: &theme::Tokens,
        cx: &mut Context<ThemesPanel>,
    ) -> AnyElement {
        let theme = self.theme;
        let wide = self.wide.min(MOST);
        let on = theme.is_on(s);
        let facts = self.facts();
        let said: Vec<String> = std::iter::once(theme.name.clone())
            .chain(facts.iter().map(|fact| crate::kit::spoken(fact).to_string()))
            .collect();
        let (ring, stroke) = (t.ring, t.stroke);
        let outline = if on { t.primary } else { transparent_black() };
        let (put, partial) = (theme.clone(), self.listed.filter(|listed| listed.partial).cloned());
        let frame = div()
            .id(widgets::id(&["settings-theme", self.from.slot(), &nth.to_string()]))
            .role(Role::RadioButton)
            .aria_label(SharedString::from(said.join(", ")))
            .when(!theme.about.is_empty(), |card| {
                card.aria_description(theme.about.clone())
            })
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .test_support()
            .tab_index(0)
            .p(px(2.))
            .rounded(px(12.))
            .border_2()
            .border_color(outline)
            .cursor_pointer()
            .when(!on, |frame| frame.hover(move |style| style.border_color(stroke)))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(cx.listener(move |this, _, window, cx| match &partial {
                // Its drawings are in its file alone.
                Some(listed) => this.get(listed.clone(), false, window, cx),
                None => keep::put_on(&put, cx),
            }))
            .when(!theme.about.is_empty(), |card| {
                let about = isolate(theme.about.clone());
                card.tooltip(move |window, cx| tooltip(about.clone(), window, cx))
            })
            .child(picture::of_theme(theme, picture::times_in(wide - FRAME), cx));
        let name = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(theme::size::SM)
            .text_start()
            .when(on, |name| name.font_weight(FontWeight::MEDIUM))
            .child(title(theme));
        let emblem = theme.style.emblem.as_ref().and_then(|emblem| {
            let high = space(4.).to_pixels(theme::rem_size(cx));
            Some(crate::art::motif(emblem, high, crate::art::Pose::UPRIGHT, t.foreground, cx)?.0)
        });
        let facts = facts.into_iter().map(|fact| div().truncate().child(fact));
        col()
            .flex_none()
            .w(px(wide))
            .gap(space(1.))
            .child(frame)
            .child(
                col()
                    .w_full()
                    .px(px(6.))
                    .child(
                        row_start()
                            .w_full()
                            .gap(space(1.5))
                            .children(emblem)
                            .child(name)
                            .children(action),
                    )
                    .child(
                        col()
                            .text_size(theme::size::XS)
                            .text_start()
                            .text_color(t.muted_foreground)
                            .children(facts),
                    ),
            )
            .into_any_element()
    }
}

/// The place of the next theme, `wide`: a press asks for the name to save the look under that Glint has now.
pub(super) fn next(wide: f32, asking: bool, t: &theme::Tokens, cx: &mut Context<ThemesPanel>) -> AnyElement {
    let wide = wide.min(MOST);
    let (ring, over) = (t.ring, t.accent);
    let hint = t!("Colors, layout, toolbar and fonts, as Glint has them now. No folders and no shortcuts.");
    let place = col()
        .id("settings-button-theme-name")
        .role(Role::Button)
        .aria_label(t!("Save this look"))
        .aria_description(hint.clone())
        .aria_expanded(asking)
        .test_support()
        .tab_index(0)
        .flex_none()
        .items_center()
        .justify_center()
        .gap(space(1.))
        .w(px(wide))
        .h(px(picture::high_in(wide - FRAME) + FRAME))
        .px(space(6.))
        .rounded(px(12.))
        .border_1()
        .border_dashed()
        .border_color(t.stroke)
        .cursor_pointer()
        .when(asking, |place| place.bg(over))
        .hover(move |style| style.bg(over))
        .focus_visible(move |style| style.border_color(ring))
        .on_click(cx.listener(|this, _, window, cx| this.open_saving(window, cx)))
        .child(icon(IconName::Plus).size_5().text_color(t.muted_foreground))
        .child(
            div()
                .text_size(theme::size::SM)
                .font_weight(FontWeight::MEDIUM)
                .child(t!("Save this look")),
        )
        .child(
            div()
                .text_center()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(hint),
        );
    widgets::with_mark(place, &t!("Save this look"), t).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_says_who_made_it_and_how_many_have_it() {
        let theme = ThemeFile {
            name: "Harbor".to_owned(),
            author: "Ada".to_owned(),
            ..ThemeFile::default()
        };
        let mut listed = Listed {
            theme: theme.clone(),
            downloads: 1204,
            week: 37,
            ..Listed::default()
        };
        let said = |listed: &Listed| {
            let card = Card {
                from: Source::Community,
                theme: &theme,
                listed: Some(listed),
                wide: LEAST,
            };
            card.facts()
                .iter()
                .map(|fact| crate::kit::spoken(fact).to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(said(&listed), ["by Ada", "1,204 downloads, 37 this week"]);
        listed.week = 0;
        listed.downloads = 1;
        assert_eq!(said(&listed), ["by Ada", "1 download"]);
        listed.downloads = 0;
        assert_eq!(said(&listed), ["by Ada"]);
    }
}
