//! How a plugin's page looks: its blocks from the top down, and the line under them.

use super::{Code, PageEvent, Part, PluginPage, Room};
use crate::clipboard::CopyButton;
use crate::components::menus::plugins::icon_named;
use crate::kit::prelude::*;
use crate::kit::{label_and_value, spoken};
use crate::plugins::draw::{color_of, on_a_line};
use crate::{t, theme};
use glint_model::format::format_decimal;
use glint_model::num::nearest_f32;
use glint_model::plugins::page::{self, Bar, Block, ButtonKind, Progress, What};
use glint_model::plugins::value::{Tone, Value};

/// What a dialog needs beside what is on the page, in rems: its title, its last line and the room around them.
const OTHER_REMS: f32 = 13.;

/// How wide what is read or filled in can be in a part of the window, in rems. Longer lines are hard to read.
const WIDEST: f32 = 48.;

/// How much of the window's height rows or tiles have in a dialog: at least, where others need the room, and at most.
const IN_A_DIALOG: (f32, f32) = (0.3, 0.5);

impl PluginPage {
    fn blocks(&self, blocks: &[Block], t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let draw = |block: &Block| {
            let drawn = self.block(block, t, window, cx);
            let takes_all = matches!(
                block.what,
                What::Table(_) | What::Tiles(_) | What::Picture(..) | What::Compare(..) | What::Columns(_)
            );
            if takes_all || self.room.is_dialog() {
                return drawn;
            }
            let narrow = div().w_full().max_w(rems(WIDEST)).child(drawn);
            row_start().w_full().flex_none().child(narrow).into_any_element()
        };
        blocks.iter().map(draw).collect()
    }

    /// How tall the rows or tiles are that need the first of `heights` at least and the second for all of them. They take
    /// what the others leave of a part of the window. In a dialog, which is as tall as what is in it, they give way if
    /// they are the only ones: one thing scrolls then, and not the page too.
    fn tall(&self, around: Stateful<Div>, heights: (Pixels, Pixels), window: &Window, cx: &App) -> Stateful<Div> {
        let (least, all) = heights;
        if !self.room.is_dialog() {
            return around.flex_grow(1.).flex_basis(least).min_h(least).max_h(all);
        }
        let part = |part: f32| all.min(least.max(window.viewport_size().height * part));
        let most = part(IN_A_DIALOG.1);
        let others = self.parts.values().filter(|part| part.heights(cx).is_some());
        if others.count() > 1 {
            return around.flex_none().h(most);
        }
        let least = part(IN_A_DIALOG.0);
        around.flex_shrink(1.).flex_basis(most).min_h(least).max_h(most)
    }

    fn block(&self, block: &Block, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match &block.what {
            What::Note(tone, words) => note(&block.id, *tone, words.clone().into(), t).into_any_element(),
            What::Facts(facts) => {
                let each = facts.iter().enumerate();
                col()
                    .flex_none()
                    .gap(space(1.5))
                    .children(each.map(|(at, (name, value))| fact(&block.id, at, name, value, t, cx)))
                    .into_any_element()
            }
            What::Bars(each) => bars(&block.id, each, t, cx).into_any_element(),
            What::Progress(progress) => how_far(&block.id, Some(progress), t).into_any_element(),
            What::Columns(columns) => row_start()
                .flex_none()
                .flex_wrap()
                .items_start()
                .gap(space(4.))
                .children(columns.iter().map(|column| {
                    col()
                        .flex_1()
                        .min_w(space(60.))
                        .gap(space(3.))
                        .children(self.blocks(column, t, window, cx))
                }))
                .into_any_element(),
            What::Buttons(buttons) => row_start()
                .flex_none()
                .flex_wrap()
                .gap(space(2.))
                .capture_any_mouse_down(cx.listener(Self::hold))
                .children(self.buttons(&block.id, buttons.iter().enumerate(), cx))
                .into_any_element(),
            What::Later => later(t).into_any_element(),
            What::Text(_) | What::Table(_) | What::Tiles(_) | What::Form(_) | What::Picture(..) | What::Compare(..) => {
                let part = self.parts.get(&block.id);
                let around = col()
                    .id(SharedString::from(format!("plugin-block-{}", block.id)))
                    .w_full();
                let around = match part.and_then(|part| part.heights(cx)) {
                    Some(heights) => self.tall(around, heights, window, cx),
                    None => around.flex_none(),
                };
                around.test_support().children(part.map(Part::draw)).into_any_element()
            }
        }
    }

    /// The `buttons` of a `block`, each with its number there.
    fn buttons<'a>(
        &self,
        block: &str,
        buttons: impl IntoIterator<Item = (usize, &'a page::Button)>,
        cx: &mut Context<Self>,
    ) -> Vec<Button> {
        let is_long = self.is_long();
        let draw = |(at, button): (usize, &page::Button)| {
            let pressed = button.clone();
            let keys = self.keys.get(&(block.to_owned(), at));
            Button::new(SharedString::from(format!("plugin-button-{block}-{at}")))
                .label(isolate(button.label.clone()))
                .accessibility_label(spoken(button.label.clone()))
                .map(|drawn| match button.kind {
                    ButtonKind::Plain => drawn,
                    ButtonKind::Main => drawn.primary(),
                    ButtonKind::Danger => drawn.danger(),
                })
                .when_some(button.icon.as_deref().and_then(icon_named), Button::icon)
                .when_some(keys, Button::track_focus)
                .disabled(is_long || self.is_off(button))
                .on_click(cx.listener(move |page, _, window, cx| page.press_button(&pressed, window, cx)))
        };
        let each = buttons.into_iter().filter(|(_, button)| self.has_button(button));
        each.map(draw).collect()
    }

    /// The line under the page: how far what was pressed is, with a button that stops it, and at its end the `buttons` that
    /// the page has at its own. Once the code has broken off or is another, there is one that has it begin again.
    fn last_line(&self, buttons: Vec<Button>, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<Div> {
        let is_over = self.code == Code::Over;
        let is_long = self.is_long() || self.lasts || self.is_carrying_out();
        // Until something is shown, stopping is what closing the dialog does.
        let can_stop = is_long || self.page.is_none() && self.room.is_dialog() && !is_over;
        let is_told = (self.page.is_some() || self.trouble.is_some()) && (is_long || self.progress.is_some());
        let can_begin = self.can_begin && (is_over || self.is_old());
        if buttons.is_empty() && !can_stop && !is_told && !can_begin {
            return None;
        }
        let stop = Button::new("plugin-stop")
            .ghost()
            .label(t!("Stop"))
            .on_click(cx.listener(|page, _, window, cx| page.press_stop(window, cx)));
        let again = Button::new("plugin-again")
            .label(if is_over { t!("Try again") } else { t!("Run again") })
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::Again)));
        let line = row_start()
            .flex_none()
            .flex_wrap()
            .gap(space(2.))
            .pt(space(1.))
            .capture_any_mouse_down(cx.listener(Self::hold))
            .child(
                row_start()
                    .flex_1()
                    .min_w(space(20.))
                    .children(is_told.then(|| self.under_way(t))),
            )
            .children(can_stop.then_some(stop))
            .children(buttons)
            .children(can_begin.then_some(again));
        Some(line)
    }

    /// How far what runs is: first of all what Glint does for the code.
    fn progress_now(&self) -> Option<Progress> {
        self.plan_progress().or_else(|| self.progress.clone())
    }

    /// How far what runs is, on a line.
    fn under_way(&self, t: &theme::Tokens) -> impl IntoElement + use<> {
        let (words, part) = words_of(self.progress_now().as_ref());
        align_row(2.)
            .id("plugin-under-way")
            .role(Role::ProgressIndicator)
            .aria_label(words.clone())
            .test_support()
            .w_full()
            .min_w_0()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(Spinner::new().small())
            .child(div().min_w_0().truncate().child(isolate(words)))
            .children(part.map(|part| div().flex_none().w(space(20.)).child(filled(part, t))))
    }

    /// Whether the files of its code are others by now.
    const fn is_old(&self) -> bool {
        matches!(self.code, Code::Anew { is_old: true } | Code::There { is_old: true })
    }

    /// What there is to say under the page, for whoever should mind it: what went wrong, with the way there for who makes
    /// the plugin, and that its code is another by now.
    fn notes(&self, t: &theme::Tokens, cx: &App) -> Vec<AnyElement> {
        let trouble = self.trouble.as_ref().map(|fault| {
            let words = note("trouble", Tone::Bad, fault.why.clone(), t);
            align_row(3.)
                .items_start()
                .child(div().flex_1().min_w_0().child(words))
                .children(fault.button("plugin-edit", &self.plugin.id, cx))
                .into_any_element()
        });
        let old = self.is_old().then(|| {
            let words = t!("The plugin has changed since this began.");
            note("old", Tone::Info, words, t).into_any_element()
        });
        trouble.into_iter().chain(old).collect()
    }

    /// The blocks, and the buttons of the last of them, which stay in sight under the others.
    fn body(&self, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, Vec<Button>) {
        let Some(page) = &self.page else {
            // What went wrong is all there is to see.
            let begins = self.trouble.is_none();
            let begins = begins.then(|| how_far("first", self.progress_now().as_ref(), t).into_any_element());
            return (begins.into_iter().collect(), Vec::new());
        };
        match page.blocks.split_last() {
            Some((
                Block {
                    id,
                    what: What::Buttons(buttons),
                },
                blocks,
            )) => {
                let mut buttons: Vec<(usize, &page::Button)> = buttons.iter().enumerate().collect();
                // The main one is the last, as in every dialog.
                buttons.sort_by_key(|(_, button)| button.kind);
                (self.blocks(blocks, t, window, cx), self.buttons(id, buttons, cx))
            }
            _ => (self.blocks(&page.blocks, t, window, cx), Vec::new()),
        }
    }

    /// The page's title, where no dialog has it. All of a tab has one like the head over a folder's files.
    fn heading(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let title = self.page.as_ref()?.title.clone();
        let title = SharedString::from(title.filter(|_| !self.room.is_dialog())?);
        let heading = div()
            .id("plugin-page-title")
            .role(Role::Heading)
            .aria_label(title.clone())
            .flex_none()
            .font_weight(FontWeight::SEMIBOLD)
            .when(matches!(self.room, Room::Tab(_)), |heading| {
                heading
                    .font_family(theme::head_font(cx))
                    .text_size(rems(1.375))
                    .line_height(rems(1.75))
            });
        Some(heading.test_support().child(isolate(title)))
    }
}

impl Render for PluginPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        self.settles.comes_into_sight(window, cx);
        let (body, buttons) = self.body(&t, window, cx);
        let is_picture = self.page.as_ref().is_some_and(|page| {
            let is_picture = |block: &Block| matches!(block.what, What::Picture(..) | What::Compare(..));
            page.blocks.iter().all(is_picture)
        });
        let notes = self.notes(&t, cx);
        let last_line = self.last_line(buttons, &t, cx);
        let is_dialog = self.room.is_dialog();
        let rem = window.rem_size();
        let tallest = (window.viewport_size().height * 0.88 - rem * OTHER_REMS).max(rem * 8.);
        // Room for the ring around a box at the edge.
        let ring = px(3.);
        col()
            .id("plugin-page")
            .role(Role::Group)
            .aria_label(self.title())
            .aria_description(self.plugin.title().to_owned())
            .test_support()
            .track_focus(&self.body)
            .on_key_down(cx.listener(Self::key))
            .when(!is_dialog, Styled::size_full)
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .child(
                col()
                    .relative()
                    .map(|page| {
                        if is_dialog {
                            page.max_h(tallest)
                        } else {
                            page.flex_1().min_h_0()
                        }
                    })
                    .mx(-ring)
                    .child(keeps_wheel(&self.scrolled))
                    .child(
                        col()
                            .id("plugin-page-scrolled")
                            .min_h_0()
                            .when(!is_dialog, Styled::h_full)
                            .when(!is_dialog && is_picture, Styled::justify_center)
                            .gap(space(3.))
                            .p(ring)
                            .overflow_y_scroll()
                            .track_scroll(&self.scrolled)
                            .children(self.heading(cx))
                            .children(body),
                    )
                    .vertical_scrollbar(&self.scrolled),
            )
            .children(notes)
            .children(last_line)
    }
}

/// A line or two to mind.
fn note(id: &str, tone: Tone, words: SharedString, t: &theme::Tokens) -> impl IntoElement + use<> {
    let (sign, role) = match tone {
        Tone::Info => (IconName::Info, Role::Status),
        Tone::Good => (IconName::CircleCheck, Role::Status),
        Tone::Warn => (IconName::TriangleAlert, Role::Alert),
        Tone::Bad => (IconName::CircleX, Role::Alert),
    };
    align_row(2.)
        .id(SharedString::from(format!("plugin-note-{id}")))
        .role(role)
        .aria_label(words.clone())
        .test_support()
        .items_start()
        .child(
            icon(sign)
                .size_4()
                .flex_none()
                .mt(space(0.5))
                .text_color(color_of(tone, t)),
        )
        .child(div().flex_1().min_w_0().child(isolate(words)))
}

/// A name and what it is, which can be copied.
fn fact(block: &str, at: usize, name: &str, value: &Value, t: &theme::Tokens, cx: &App) -> impl IntoElement + use<> {
    let hovered = SharedString::from(format!("plugin-fact-{block}-{at}"));
    let words = value.words();
    let copied = words.clone();
    let copy = CopyButton::new(
        "plugin-copy",
        t!("Copy {name}", name = name),
        t!("Couldn't copy {name}", name = name),
        move |_| copied.clone(),
    );
    let shown = match value {
        Value::Chip(..) | Value::File { .. } => on_a_line(value, t, cx),
        // A long text goes on in the next line.
        _ => isolate(words.clone()).into_any_element(),
    };
    row_start()
        .id(hovered.clone())
        .group(hovered.clone())
        .role(Role::Group)
        .aria_label(label_and_value(name, &words))
        .test_support()
        .items_start()
        .gap(space(3.))
        .text_size(theme::size::XS)
        .child(name_of(name, t))
        .child(row_start().flex_1().min_w_0().child(shown))
        .when(!words.trim().is_empty(), |fact| {
            fact.child(
                div()
                    .id("plugin-copy-place")
                    .flex_none()
                    // Taller than the words: it must not make the rows taller.
                    .my(space(-0.5))
                    .opacity(0.)
                    .group_hover(hovered, |place| place.opacity(1.))
                    // Never an invisible button with the keyboard on it.
                    .in_focus(|place| place.opacity(1.))
                    .child(copy.xsmall()),
            )
        })
}

/// What stands before a value, on a line with it.
fn name_of(name: &str, t: &theme::Tokens) -> Div {
    div()
        .w(space(32.))
        .flex_none()
        .text_color(t.muted_foreground)
        .child(isolate(name.to_owned()))
}

/// Bars under one another, each between what it is of and how much that is.
fn bars(block: &str, each: &[Bar], t: &theme::Tokens, cx: &App) -> impl IntoElement + use<> {
    let bar = |(at, bar): (usize, &Bar)| {
        row_start()
            .id(SharedString::from(format!("plugin-bar-{block}-{at}")))
            .role(Role::Meter)
            .aria_label(bar.name.clone())
            .aria_value(bar.value.words())
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::XS)
            // In a narrow room the bar has its share.
            .child(name_of(&bar.name, t).flex_shrink(1.).min_w(space(12.)))
            .child(div().flex_1().min_w(space(12.)).child(filled(bar.part, t)))
            .child(
                row_start()
                    .flex_none()
                    .justify_end()
                    .w(space(20.))
                    .child(on_a_line(&bar.value, t, cx)),
            )
    };
    col()
        .w_full()
        .gap(space(1.5))
        .children(each.iter().enumerate().map(bar))
}

/// What is under way, in words, and the part of it that is done, if that is known.
fn words_of(progress: Option<&Progress>) -> (SharedString, Option<f64>) {
    let text = progress.and_then(|progress| progress.text.clone());
    let text = text.map_or_else(|| t!("Working…"), Into::into);
    let part = progress.and_then(Progress::part);
    let words = match part {
        Some(part) => t!("{what} · {n}%", what = text, n = format_decimal(part * 100., 0)),
        None => text,
    };
    (words, part)
}

/// How far something is: what is under way, and a bar where it is known how much of it is done.
fn how_far(id: &str, progress: Option<&Progress>, t: &theme::Tokens) -> impl IntoElement + use<> {
    let (words, part) = words_of(progress);
    col()
        .id(SharedString::from(format!("plugin-progress-{id}")))
        .role(Role::ProgressIndicator)
        .aria_label(words.clone())
        .test_support()
        .w_full()
        .gap(space(1.5))
        .child(
            align_row(2.)
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .children(part.is_none().then(|| Spinner::new().small()))
                .child(div().min_w_0().truncate().child(isolate(words))),
        )
        .children(part.map(|part| filled(part, t)))
}

/// A bar of which `part` is filled.
fn filled(part: f64, t: &theme::Tokens) -> impl IntoElement + use<> {
    row_start()
        .h(space(1.5))
        .w_full()
        .overflow_hidden()
        .rounded_full()
        .bg(t.muted)
        .child(
            div()
                .h_full()
                .w(relative(nearest_f32(part)))
                .rounded_full()
                .bg(t.primary),
        )
}

/// What stands for a part of a page that a later version of Glint knows.
pub(super) fn later(t: &theme::Tokens) -> impl IntoElement + use<> {
    let words = t!("A newer version of Glint shows more here.");
    div()
        .id("plugin-later")
        .role(Role::Label)
        .aria_label(words.clone())
        .test_support()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(words)
}
