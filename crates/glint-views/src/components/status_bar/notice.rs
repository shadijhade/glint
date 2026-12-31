//! The notices on the bar, for whoever chose to have them there and not over the files (Settings → Layout, #193).
//!
//! The newest stands in the place of what the bar's end says, with its button (Undo, Stop) and one that closes it. Where
//! there are more, or its words are cut, a button shows all of them over the files. There they are anyway while the bar has
//! no room for one, while a dialog lies over the bar, and where a notice is more than words: nothing that went wrong is
//! out of sight for being on the bar.

use super::StatusBar;
use crate::components::command_bar::beside::bar_at;
use crate::components::shortened::width_at;
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use glint_model::format::format_count;
use glint_model::num::usize_from_u64;
use glint_model::style::BarAt;
use gpui_kit::WeakEntity;
use gpui_kit::accesskit::Live;

/// The least room the bar's end has for a notice, in rems: some words, Undo and a button at its end. The second is where the
/// bar is one line high.
const LEAST: [f32; 2] = [10., 14.];
/// Under this much room, in rems, a notice's words are its title alone on two lines, and one button is at its end: what
/// shows all of it over the files, where it closes too, or if there is no more to it what closes it.
const TIGHT: f32 = 15.;
/// What a notice has beside its words, in rems: its icon, its button, those at its end, and what sets them apart. The
/// second is where the room is tight.
const BESIDE_WORDS: [f32; 2] = [9., 6.5];

/// What the bar shows of the notices.
pub(super) struct Notices {
    /// The one that stands on the bar.
    front: Option<WeakEntity<Notification>>,
    /// The pointer is on it: its time stands still, and no newer one takes its place.
    under_pointer: bool,
    /// All of them are over the files, until they are gone or were put back.
    unfolded: bool,
    /// Around its buttons: with the keyboard on one it is as under the pointer.
    focus: FocusHandle,
}

impl Notices {
    pub(super) fn new(cx: &App) -> Self {
        Self {
            front: None,
            under_pointer: false,
            unfolded: false,
            focus: cx.focus_handle(),
        }
    }
}

impl StatusBar {
    /// What the bar's end shows of the notices, where there is room for one: `beside` the commands' island, in pixels, or in
    /// half of the window where that is 0. `None` leaves them over the files.
    pub(super) fn notice(&mut self, beside: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let room = if beside > 0. {
            beside
        } else {
            f32::from(window.viewport_size().width) / 2.
        };
        let shown = self.notice_in(room, window, cx);
        if shown.is_none() {
            self.notices.front = None;
            self.notices.under_pointer = false;
        }
        shown
    }

    fn notice_in(&mut self, room: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let rem = f32::from(window.rem_size());
        let settings = state::settings(cx);
        let least = LEAST[usize::from(bar_at(cx) != Some(BarAt::UnderFiles))];
        if !settings.status.notices || room < least * rem || window.has_active_dialog(cx) {
            return None;
        }
        let mut here = window.notifications(cx).to_vec();
        here.retain(|note| !note.read(cx).has_content());
        if here.is_empty() {
            self.notices.unfolded = false;
            return None;
        }
        if self.notices.unfolded {
            return Some(Self::fold_button(cx));
        }
        let held = self.notices.under_pointer || self.notices.focus.contains_focused(window, cx);
        window.show_notifications_elsewhere(held, cx);
        here.retain(|note| !note.read(cx).is_leaving());
        let kept = self.notices.front.as_ref().and_then(WeakEntity::upgrade);
        let front = kept
            .filter(|front| held && here.contains(front))
            .or_else(|| here.last().cloned())?;
        self.notices.front = Some(front.downgrade());
        here.retain(|note| *note != front);
        Some(self.notice_line(&front, &here, room, window, cx))
    }

    /// The notice `front` on the bar, with `behind` it the others. Its words have about `room`.
    fn notice_line(
        &self,
        front: &Entity<Notification>,
        behind: &[Entity<Notification>],
        room: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let rem = f32::from(window.rem_size());
        let (sign, button) = front.update(cx, |note, cx| (note.drawn_icon(cx), note.action_button(window, cx)));
        let note = front.read(cx);
        let (title, message) = (note.title_words().cloned(), note.message_words().cloned());
        let (said, goes_on) = (note.words(), note.is_under_way());
        let parts: Vec<&SharedString> = title.iter().chain(&message).collect();
        let line: SharedString = i18n::join(&parts, i18n::Separator::Dot).into();
        // The dock is as high as two lines where the toolbar is in it.
        let is_tall = bar_at(cx) == Some(BarAt::UnderFiles);
        let wide = |words: &SharedString| f32::from(width_at(theme::size::XS, words, window));
        let is_tight = is_tall && room < TIGHT * rem;
        let room = room - rem * BESIDE_WORDS[usize::from(is_tight)];
        let is_cut = match (&title, &message) {
            _ if !is_tall => wide(&line) > room,
            (Some(_), Some(_)) if is_tight => true,
            (Some(title), Some(message)) => wide(title).max(wide(message)) > room,
            // Two lines of words, which break where a word ends.
            _ => wide(&line) > room * 1.8,
        };
        let words = div().min_w_0().line_height(rems(1.)).text_color(t.foreground);
        let words = match (title, message) {
            (Some(title), Some(_)) if is_tight => words
                .font_weight(FontWeight::SEMIBOLD)
                .line_clamp(2)
                .text_ellipsis()
                .child(title),
            (Some(title), Some(message)) if is_tall => words
                .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(title))
                .child(div().truncate().child(message)),
            _ if is_tall => words.line_clamp(2).text_ellipsis().child(line.clone()),
            _ => words.truncate().child(line.clone()),
        };
        let failed = behind.iter().any(|note| note.read(cx).is_failure());
        let more = (is_cut || !behind.is_empty()).then(|| Self::unfold_button(behind.len(), failed, &t, cx));
        let closes_here = !is_tight || more.is_none();
        let closes = front.downgrade();
        let close = Button::new("status-notice-close")
            .ghost()
            .xsmall()
            .icon(IconName::X)
            .accessibility_label(t!("Close"))
            // Only what is said and what can be done about it are read out.
            .aria_live(Live::Off)
            .on_click(move |_, window, cx| {
                // It has gone by itself meanwhile, or this closes it.
                _ = closes.update(cx, |note, cx| note.dismiss(window, cx));
            });
        let row = row_start()
            .min_w_0()
            .items_center()
            .gap(space(2.))
            .children(sign.map(|sign| div().flex_none().child(sign.size_4())))
            .child(words)
            .children(button.map(|button| div().flex_none().child(button.small())))
            .children(more)
            .children(closes_here.then(|| div().flex_none().child(close)));
        let row = if cx.reduce_motion() {
            row.into_any_element()
        } else {
            let one = usize_from_u64(front.entity_id().as_u64());
            arrives(
                ("status-notice-in", one),
                row,
                Arrival::fade().over(theme::motion::BASE),
            )
        };
        div()
            .id("status-notice")
            .role(Role::Alert)
            .aria_label(said)
            // What goes on says a new percent many times a second.
            .read_out(!goes_on)
            .test_support()
            .track_focus(&self.notices.focus)
            // A press on its words leaves the keyboard in the files.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                this.notices.under_pointer = *over;
                cx.notify();
            }))
            .tooltip(move |window, cx| tooltip(line.clone(), window, cx))
            .flex()
            .min_w_0()
            .child(row)
            .into_any_element()
    }

    /// The button that shows all the notices over the files, with how many wait behind the one on the bar. It is a warning
    /// while one of them says what `failed`.
    fn unfold_button(behind: usize, failed: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let button = Button::new("status-notices-unfold")
            .ghost()
            .xsmall()
            .icon(if failed {
                icon(IconName::TriangleAlert).text_color(t.destructive)
            } else {
                icon(IconName::ChevronUp)
            })
            .tooltip(t!("Show all notices over the files"))
            .accessibility_label(t!("Show all notices over the files"))
            .aria_live(Live::Off)
            .on_click(cx.listener(|this, _, _, cx| {
                this.notices.unfolded = true;
                cx.notify();
            }));
        let count = (behind > 0).then(|| crate::kit::ltr_unit(format!("+{}", format_count(behind))));
        div()
            .flex_none()
            .child(match count {
                Some(count) => button.label(count),
                None => button,
            })
            .into_any_element()
    }

    /// The button that puts the notices back on the bar.
    fn fold_button(cx: &mut Context<Self>) -> AnyElement {
        Button::new("status-notices-fold")
            .ghost()
            .xsmall()
            .icon(IconName::ChevronDown)
            .label(t!("Notices"))
            .tooltip(t!("Show the notices in the status bar"))
            .accessibility_label(t!("Show the notices in the status bar"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.notices.unfolded = false;
                cx.notify();
            }))
            .into_any_element()
    }
}
