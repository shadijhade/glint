//! Settings → Themes: the look there is now and the ways on from it: into the gallery, where all themes hang
//! ([`crate::components::theme_gallery`]), into the Theme Studio, the plugin that makes one, and to the look as a file. And how
//! a theme of one's own comes to be among the community's.

use super::backend::Backend;
use super::widgets;
use crate::actions;
use crate::components::miniature::SHAPE;
use crate::components::style::live::Live;
use crate::components::style::{has_studio, keep};
use crate::components::theme_gallery::{Door, way_back};
use crate::dialogs::hand_over;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::themes;
use glint_model::format::format_count;
use glint_model::paths::into_text;
use glint_model::style::make;
use std::sync::Arc;

/// The page.
pub(crate) struct ThemesPanel {
    door: Entity<Door>,
    /// How much room the page has from side to side. Settings say so each time they are drawn.
    pub(super) room: Pixels,
    _drawn: Subscription,
}

impl ThemesPanel {
    /// The page.
    pub(super) fn new(backend: &Arc<dyn Backend>, cx: &mut Context<Self>) -> Self {
        let door = cx.new(|cx| Door::new(backend, cx));
        let drawn = cx.observe(&door, |_, _, cx| cx.notify());
        Self {
            door,
            room: px(0.),
            _drawn: drawn,
        }
    }

    /// The window as it looks now, in small and so `wide`, for the page that says where its parts are.
    pub(super) fn small(&self, wide: Length, cx: &mut App) -> impl IntoElement + use<> {
        let small = self.door.update(cx, Door::small);
        div()
            .id("settings-picture")
            .test_support()
            .w(wide)
            .max_w_full()
            .aspect_ratio(1. / SHAPE)
            .child(small)
    }

    /// A button that opens the gallery.
    fn opens(slot: &str, label: SharedString, sign: Option<IconName>) -> AnyElement {
        widgets::button(slot, label, sign)
            .on_click(|_, window, cx| hand_over(Box::new(actions::OpenThemes), window, cx))
            .into_any_element()
    }

    /// The look there is now.
    fn now(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = vec![self.door.update(cx, |door, cx| door.now(t, self.room, cx))];
        rows.extend(way_back(t, cx));
        widgets::section("themes", t!("Themes"), None, rows, t)
    }

    /// Some of the community's themes, or what they are where none is known here yet.
    fn community(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (some, is_reading) = self
            .door
            .update(cx, |door, cx| (door.community(t, self.room, cx), door.is_reading()));
        let all = some
            .as_ref()
            .map(|(_, many)| Self::opens("themes-all", see_all(*many), None));
        let row = some.map_or_else(
            || {
                if is_reading {
                    return Door::room();
                }
                widgets::setting_row(
                    t!("Themes people made"),
                    Some(t!(
                        "The list comes from GitHub when you ask for it. A theme changes only how Glint looks."
                    )),
                    vec![Self::opens(
                        "themes-ask",
                        t!("Show the themes"),
                        Some(IconName::Download),
                    )],
                    t,
                )
            },
            |(posters, _)| posters,
        );
        widgets::section("community-themes", t!("Community themes"), all, vec![row], t)
    }

    /// The themes that are saved here, and the way to save the look there is now.
    fn mine(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let saved = self.door.update(cx, |door, cx| door.saved(t, self.room, cx));
        let all = saved.as_ref().and_then(|(_, more)| *more).map(|many| {
            widgets::button("themes-own", see_all(many), None)
                .on_click(|_, window, cx| Door::shows_own(window, cx))
                .into_any_element()
        });
        let save = widgets::button("theme-save", t!("Save or share"), Some(IconName::Bookmark))
            .on_click(|_, window, cx| Door::saves(window, cx))
            .into_any_element();
        let save = widgets::setting_row(
            t!("Save this look"),
            Some(t!("Give it a name, and it hangs in the gallery with the others")),
            vec![save],
            t,
        );
        let import = widgets::button("theme-import", t!("Import"), Some(IconName::Upload))
            .on_click(|_, window, cx| keep::import(window, cx));
        let pasted = widgets::button("theme-paste", t!("Paste"), Some(IconName::ClipboardPaste))
            .on_click(|_, window, cx| keep::paste(window, cx));
        let brought = widgets::setting_row(
            t!("Somebody's theme"),
            Some(t!(
                "Its file, or its text on the clipboard. Color themes of VS Code and Windows Terminal work too."
            )),
            vec![import.into_any_element(), pasted.into_any_element()],
            t,
        );
        let rows = saved.into_iter().map(|(posters, _)| posters);
        let rows = rows.chain([save, brought]).collect();
        widgets::section("your-themes", t!("Your themes"), all, rows, t)
    }

    /// The ways to a theme of one's own.
    fn maker(t: &theme::Tokens, cx: &App) -> AnyElement {
        let (label, sign) = if has_studio(cx) {
            (t!("Open the Studio"), IconName::Paintbrush)
        } else {
            (t!("Get the Studio"), IconName::Download)
        };
        let studio = widgets::primary_button("theme-studio", label, Some(sign))
            .on_click(|_, window, cx| hand_over(Box::new(actions::OpenStudio), window, cx))
            .into_any_element();
        let surprise = widgets::button("theme-surprise", t!("Surprise me"), Some(IconName::Dices))
            .tooltip(t!("Glint makes up a theme"))
            .on_click(|_, _, cx| keep::put_on(&make::surprise(keep::seed()), cx))
            .into_any_element();
        let mut rows = vec![widgets::setting_row(
            t!("Theme Studio"),
            Some(t!(
                "Point at any part of the window and change it, stick a cat on it, or start from a picture or a word. You see it as you go."
            )),
            vec![surprise, studio],
            t,
        )];
        rows.extend(Self::as_file(t, cx));
        widgets::section("theme-maker", t!("Make a theme"), None, rows, t)
    }

    /// The look as a file that is changed in an editor.
    fn as_file(t: &theme::Tokens, cx: &App) -> Vec<AnyElement> {
        let live = Live::now(cx);
        let (label, sign, hint) = if live.is_some() {
            (
                t!("Stop"),
                IconName::Square,
                t!("The window changes each time you save the file in your editor"),
            )
        } else {
            (
                t!("Edit the file"),
                IconName::FilePenLine,
                t!("Opens the look in your editor. Each time you save it there, the window changes."),
            )
        };
        let edit = widgets::button("theme-edit", label, Some(sign))
            .on_click(|_, window, cx| Live::toggle(window, cx))
            .into_any_element();
        let mut rows = vec![widgets::setting_row(t!("As a file"), Some(hint), vec![edit], t)];
        if let Some(live) = live {
            let place = SharedString::from(into_text(live.path.as_os_str()));
            rows.push(widgets::note(crate::kit::ltr_unit(place), t).into_any_element());
            if let Some(error) = &live.error {
                let refusal = widgets::refusal(&["theme-live-failed"], error.clone(), t);
                rows.push(div().px(space(4.)).py(space(3.)).child(refusal).into_any_element());
            }
        }
        rows
    }

    /// How a theme of one's own comes to be among them.
    fn sharing(t: &theme::Tokens, cx: &App) -> AnyElement {
        let send = if has_studio(cx) {
            (
                t!("Press Submit"),
                t!("Glint sends it to the gallery. You need no account for that."),
            )
        } else {
            (
                t!("Press Share"),
                t!(
                    "The theme is copied and GitHub opens with an empty file. Paste it there, then press Commit changes and Propose changes."
                ),
            )
        };
        let steps = [
            (t!("Make it yours"), t!("In the Studio, or with any option in Settings")),
            (
                t!("Save it with a name"),
                t!("A line about it and a few tags help others find it"),
            ),
            send,
            (
                t!("See who gets it"),
                t!("Once it's accepted it hangs in the gallery for everyone, with your name and its downloads"),
            ),
        ];
        let step = |(nth, (name, hint)): (usize, (SharedString, SharedString))| {
            let number = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(space(6.))
                .rounded_full()
                .bg(t.selected)
                .text_size(theme::size::XS)
                .text_color(t.primary)
                .font_weight(FontWeight::SEMIBOLD)
                .child((nth + 1).to_string());
            let words = col()
                .min_w_0()
                .flex_1()
                .text_start()
                .child(div().text_size(theme::size::SM).child(name))
                .child(
                    div()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(hint),
                );
            row_start().items_start().gap(space(3.)).child(number).child(words)
        };
        let steps = col()
            .w_full()
            .gap(space(3.))
            .px(space(4.))
            .py(space(4.))
            .children(steps.into_iter().enumerate().map(step))
            .into_any_element();
        let how = widgets::quiet_button("themes-how", t!("How it works"))
            .on_click(|_, _, cx| cx.open_url(themes::GUIDE))
            .into_any_element();
        widgets::section("theme-sharing", t!("Share a theme of yours"), Some(how), vec![steps], t)
    }
}

/// What a button says that opens all the themes there are, so `many`.
fn see_all(many: usize) -> SharedString {
    // For translators: a button that opens all the themes there are, {n} of them.
    t!("See all {n}", n = format_count(many))
}

impl Render for ThemesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        col()
            .w_full()
            .gap(space(5.))
            .child(self.now(&t, cx))
            .child(self.community(&t, cx))
            .child(self.mine(&t, cx))
            .child(Self::maker(&t, cx))
            .child(Self::sharing(&t, cx))
    }
}
