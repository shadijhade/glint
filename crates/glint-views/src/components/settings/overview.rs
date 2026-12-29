//! Settings → Overview, the page Settings opens on: how Glint is set up at a glance, and what would make it better.
//!
//! A line for each thing worth setting up, with how it stands and the one thing to do about it: Instant search (on, with
//! how many files it knows, or Index all drives), Quick search (its key), Tools (how many are ready, Update all) and
//! Windows (which program folders open in). A line opens its page. The language and the theme are chosen right there.

use super::appearance::themes;
use super::backend::IndexState;
use super::pages::Page;
use super::{SettingsView, language, widgets};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::format::format_count;

/// What a line shows: its page, how that stands, and its button if it has one.
struct Line {
    page: Page,
    value: SharedString,
    tone: Tone,
    action: Option<AnyElement>,
}

/// How that reads: fine, wanting something, or plain.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Good,
    Wants,
    Plain,
}

impl SettingsView {
    /// The Overview page's body.
    pub(super) fn overview(&mut self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mut lines = vec![self.instant_line(cx), self.quick_line(cx), self.tools_line(cx)];
        lines.extend(self.windows_line(cx));
        // With the language after them.
        let count = lines.len() + 1;
        let lines = lines.into_iter().enumerate();
        let lines = lines.map(|(at, line)| Self::line(line, widgets::pressed_row(at, count), t, cx));
        let mut lines: Vec<AnyElement> = lines.collect();
        lines.push(self.language_line(t));
        let theme = themes("overview-theme", state::settings(cx).theme, cx);
        col()
            .id("settings-overview")
            .role(Role::Group)
            .aria_label(t!("Overview"))
            .test_support()
            .w_full()
            .gap(space(7.))
            .child(widgets::card(lines, t))
            .child(col().child(widgets::title_row(t!("Theme"), None, None, t)).child(theme))
            .into_any_element()
    }

    fn instant_line(&self, cx: &mut Context<Self>) -> Line {
        let instant = self.instant.read(cx);
        let working = instant.working(cx);
        // A portable copy can't turn on an installed Glint's, so it asks for nothing.
        let can_change = glint_core::index::can_change();
        let wants = if can_change { Tone::Wants } else { Tone::Plain };
        let (value, tone, offer) = match instant.info() {
            None => (t!("Looking…"), Tone::Plain, false),
            Some(info) => match info.state {
                IndexState::On => {
                    let files: u64 = info.volumes.iter().map(|v| v.files).sum();
                    let drives = info.volumes.len();
                    let value = if files > 0 {
                        t!(
                            "On · {files} files on {drives}",
                            files = format_count(glint_model::num::usize_from_u64(files)),
                            drives = glint_model::format::plural(drives, "drive")
                        )
                    } else {
                        t!("On")
                    };
                    (value, Tone::Good, false)
                }
                IndexState::Off => (t!("Off: names are searched drive by drive"), wants, can_change),
                IndexState::Stopped => (t!("Stopped"), wants, can_change),
                // To a portable copy it is off, as it can't allow this account either.
                IndexState::NoAccess if !can_change => {
                    (t!("Off: names are searched drive by drive"), Tone::Plain, false)
                }
                IndexState::NoAccess | IndexState::Untrusted => (t!("Needs your attention"), Tone::Wants, false),
            },
        };
        let action = offer.then(|| {
            widgets::primary_button("overview-index", t!("Index all drives"), Some(IconName::ShieldCheck))
                .tooltip(t!("Windows asks for administrator approval"))
                .loading(working)
                .disabled(working)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.instant.update(cx, |instant, cx| instant.turn_on(window, cx));
                }))
                .into_any_element()
        });
        Line {
            page: Page::Instant,
            value,
            tone,
            action,
        }
    }

    fn tools_line(&self, cx: &mut Context<Self>) -> Line {
        let tools = self.tools.read(cx);
        let counts = tools.counts();
        let (value, tone) = if !tools.loaded() {
            (t!("Looking…"), Tone::Plain)
        } else if counts.updates > 0 {
            (
                t!(
                    "{ready} ready · {updates} with an update",
                    ready = counts.ready,
                    updates = counts.updates
                ),
                Tone::Wants,
            )
        } else {
            (t!("{ready} ready, all up to date", ready = counts.ready), Tone::Good)
        };
        let action = (counts.updates > 0).then(|| {
            widgets::primary_button("overview-update-tools", t!("Update all"), Some(IconName::Download))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.tools.update(cx, |tools, cx| tools.update_all(window, cx));
                }))
                .into_any_element()
        });
        Line {
            page: Page::Tools,
            value,
            tone,
            action,
        }
    }

    /// Quick search: the key it is on, that another app holds that key (its page says so), or that it is off.
    fn quick_line(&self, cx: &App) -> Line {
        let s = state::settings(cx);
        let (value, tone) = match &s.quick_shortcut {
            taken @ Some(_) if *taken == self.quick_taken => (t!("Needs your attention"), Tone::Wants),
            // Closing the window ends Glint then, and the shortcut with it.
            Some(keys) if !s.startup.keep_in_tray => (
                t!("On {keys}, while Glint is running", keys = keys.as_str()),
                Tone::Good,
            ),
            Some(keys) => (t!("On {keys}, from any app", keys = keys.as_str()), Tone::Good),
            None => (t!("Off"), Tone::Plain),
        };
        Line {
            page: Page::Quick,
            value,
            tone,
            action: None,
        }
    }

    /// Which program Windows opens folders in; nothing for a copy of Glint that can't change it.
    fn windows_line(&self, cx: &App) -> Option<Line> {
        let (available, on_menu, by_default, _) = self.integration.read(cx).flags();
        let (value, tone) = if self.is_main_explorer(state::settings(cx), cx) {
            (t!("Glint is the main file explorer"), Tone::Good)
        } else if by_default {
            (t!("Folders open in Glint"), Tone::Good)
        } else if on_menu {
            (t!("Glint is on File Explorer's menu"), Tone::Good)
        } else {
            (t!("Folders open in File Explorer"), Tone::Plain)
        };
        available.then_some(Line {
            page: Page::Windows,
            value,
            tone,
            action: None,
        })
    }

    /// The line of the language, with the list to choose it from.
    fn language_line(&self, t: &theme::Tokens) -> AnyElement {
        let name = language::label();
        row_start()
            .id("settings-tile-language")
            .role(Role::Group)
            .aria_label(name.clone())
            .test_support()
            .gap(space(3.5))
            .px(space(4.))
            .py(space(3.))
            // As wide as the edge that the other lines have for the keyboard.
            .border_1()
            .border_color(transparent_black())
            .child(sign(IconName::Languages, t))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .child(self.language.draw("overview-language"))
            .into_any_element()
    }

    /// One line, in its row of the card: its page's sign and name, how that stands, and its button. A press anywhere
    /// else on it opens the page.
    fn line(line: Line, row_of_card: Div, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let page = line.page;
        let dot = match line.tone {
            Tone::Good => Some(t.success),
            Tone::Wants => Some(t.warning),
            Tone::Plain => None,
        };
        let (over, ring) = (t.accent, t.ring);
        let words = col()
            .flex_1()
            .min_w_0()
            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(page.name()))
            .child(
                row_start()
                    .min_w_0()
                    .gap(space(1.5))
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .children(dot.map(|color| div().size(space(1.5)).flex_none().rounded_full().bg(color)))
                    .child(div().min_w_0().truncate().child(line.value.clone())),
            );
        // The button's press is its own.
        let action = line.action.map(|action| {
            div()
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(action)
        });
        row_of_card
            .id(widgets::id(&["settings-tile", page.slot()]))
            .role(Role::Link)
            .aria_label(page.name())
            .aria_description(line.value)
            .test_support()
            .tab_index(0)
            .gap(space(3.5))
            .px(space(4.))
            .py(space(3.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(move |style| style.bg(over))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.show_page(page, window, cx);
                // The card goes, so the keyboard goes on into the page.
                window.focus(&this.focus, cx);
            }))
            .child(sign(page.icon(), t))
            .child(words)
            .children(action)
            .child(widgets::leads_on(t))
            .into_any_element()
    }
}

/// The sign a line begins with, in its box.
fn sign(name: IconName, t: &theme::Tokens) -> Div {
    row()
        .size(space(9.))
        .flex_none()
        .justify_center()
        .rounded(theme::size::RADIUS_LG)
        .bg(t.muted)
        .child(icon(name).size(space(4.5)).text_color(t.foreground))
}
