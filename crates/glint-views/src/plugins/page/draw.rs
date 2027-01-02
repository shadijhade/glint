//! How a plugin's page looks: its blocks from the top down, and the line under them.

use super::{Code, PageEvent, Part, PluginPage, Room};
use crate::clipboard::CopyButton;
use crate::components::menus::plugins::icon_named;
use crate::kit::prelude::*;
use crate::kit::{as_code, label_and_value, spoken};
use crate::plugins::draw::{color_of, on_a_line};
use crate::plugins::settles::is_meant;
use crate::{i18n, t, theme};
use glint_model::format::format_decimal;
use glint_model::num::nearest_f32;
use glint_model::plugins::page::{self, Bar, Block, ButtonKind, Progress, Tabs, What};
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
            if takes_all || self.room.is_dialog() || self.room == Room::Overlay {
                return drawn;
            }
            let narrow = div().w_full().max_w(rems(WIDEST)).child(drawn);
            row_start().w_full().flex_none().child(narrow).into_any_element()
        };
        let is_unseen = |block: &&Block| matches!(block.what, What::Changed(_) | What::Dropped(_));
        let to_see = blocks.iter().filter(|block| !is_unseen(block));
        to_see.map(draw).collect()
    }

    /// How tall the rows or tiles are that need the first of `heights` at least and the second for all of them. They take
    /// what the others leave of a part of the window. In a dialog, which is as tall as what is in it, they give way if
    /// they are the only ones: one thing scrolls then, and not the page too.
    fn tall(&self, around: Stateful<Div>, heights: (Pixels, Pixels), window: &Window, cx: &App) -> Stateful<Div> {
        let (least, all) = heights;
        if matches!(self.room, Room::Beside | Room::Overlay) {
            // So narrow a page is one thing from its top to its end, and all of it scrolls. Only what goes on for long does so
            // by itself.
            let whole = self.scrolled.bounds().size.height.max(least);
            let is_long = all > whole * 4.;
            return around.flex_none().h(if is_long { whole * 0.9 } else { all });
        }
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
                let compact = self.room == Room::Overlay;
                let each = facts.iter().enumerate();
                let each = each.map(|(at, (name, value))| {
                    let fact = fact(&block.id, at, name, value, compact, t, cx);
                    Self::with_menu(fact, &block.id, at, value, cx)
                });
                col()
                    .flex_none()
                    .gap(space(1.5))
                    .children(each.collect::<Vec<_>>())
                    .into_any_element()
            }
            What::Bars(each) => bars(&block.id, each, self.room == Room::Overlay, t, cx).into_any_element(),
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
            What::Tabs(tabs) => self.tabs(&block.id, tabs, t, window, cx).into_any_element(),
            What::Later => later(t).into_any_element(),
            What::Changed(_) | What::Dropped(_) => Empty.into_any_element(),
            What::Text(_)
            | What::Table(_)
            | What::Tiles(_)
            | What::Form(_)
            | What::Picture(..)
            | What::Compare(..)
            | What::Look(_) => {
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
        let is_overlay = self.room == Room::Overlay;
        let draw = |(at, button): (usize, &page::Button)| {
            let pressed = button.clone();
            let keys = self.keys.get(&(block.to_owned(), at));
            let name = isolate(button.label.clone());
            // It is the same one where it says something else by now, and where it stands in another place.
            let id = SharedString::from(format!("plugin-button-{block}-{at}"));
            let known_by = [
                id.clone(),
                SharedString::from(format!("plugin-button {}", button.label)),
            ];
            let tip = match &button.keys {
                Some(keys) => Some(t!("{name} ({keys})", name = name, keys = keys)),
                None => button.is_small.then(|| name.clone()),
            };
            Button::new(id)
                .map(|drawn| {
                    if button.is_small {
                        drawn.ghost().small()
                    } else if is_overlay {
                        drawn.small().label(name)
                    } else {
                        drawn.label(name)
                    }
                })
                .when_some(tip, Button::tooltip)
                .accessibility_label(spoken(button.label.clone()))
                .map(|drawn| match button.kind {
                    ButtonKind::Plain => drawn,
                    ButtonKind::Main => drawn.primary(),
                    ButtonKind::Danger => drawn.danger(),
                })
                .when_some(sign_of(button), Button::icon)
                .when_some(keys, Button::track_focus)
                .disabled(is_long || self.is_off(button))
                .on_click(cx.listener(move |page, event: &ClickEvent, window, cx| {
                    let is_meant = known_by.clone().map(|id| is_meant(id, event.click_count(), window));
                    if is_meant.contains(&true) {
                        page.press_button(&pressed, window, cx);
                    }
                }))
        };
        let each = buttons.into_iter().filter(|(_, button)| self.has_button(button));
        each.map(draw).collect()
    }

    /// The tabs of a `block`, with as many of their names as there is room for.
    fn tabs(&self, block: &str, tabs: &Tabs, t: &theme::Tokens, window: &Window, cx: &Context<Self>) -> AnyElement {
        let pressed = self.opens.as_ref().filter(|(pressed, _)| pressed == block);
        let open = pressed.map_or(tabs.open, |(_, number)| *number);
        let named = Named::of(tabs, open, self.scrolled.bounds().size.width / window.rem_size());
        let each = (0..tabs.each.len()).map(|number| {
            let is_open = number == open;
            let has_name = named == Named::All || named == Named::Open && is_open;
            Self::tab((block, tabs, number), (is_open, has_name), t, cx)
        });
        let line = row_start()
            .id(SharedString::from(format!("plugin-tabs-{block}")))
            .role(Role::TabList)
            .aria_label(spoken(self.title()))
            .test_support()
            .flex_none()
            .w_full()
            .when(named == Named::All, Styled::flex_wrap)
            .gap(px(2.))
            .children(each);
        let below = tabs.each.get(open).filter(|_| named == Named::Below).map(|tab| {
            div()
                .truncate()
                .font_family(theme::head_font(cx))
                .text_size(rems(1.125))
                .line_height(rems(1.5))
                .font_weight(FontWeight::SEMIBOLD)
                .child(isolate(tab.label.clone()))
        });
        col()
            .flex_none()
            .w_full()
            .gap(space(2.5))
            .child(line)
            .children(below)
            .into_any_element()
    }

    /// The tab of this `number` in a `block` of tabs, whether it is open and whether its name is in it.
    fn tab(
        (block, tabs, number): (&str, &Tabs, usize),
        (is_open, has_name): (bool, bool),
        t: &theme::Tokens,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let tab = &tabs.each[number];
        let label = isolate(tab.label.clone());
        let sign = tab.icon.as_deref();
        let sign = sign.map(|icon| icon_named(icon).unwrap_or(IconName::Puzzle));
        let (ring, over) = (t.ring, t.accent);
        let mark = theme::here_mark(cx);
        let color = if is_open {
            mark.text.unwrap_or(t.primary)
        } else {
            t.muted_foreground
        };
        let (id, all) = (block.to_owned(), tabs.clone());
        row_start()
            .id(SharedString::from(format!("plugin-tab-{block}-{number}")))
            .role(Role::Tab)
            .aria_label(spoken(tab.label.clone()))
            .aria_selected(is_open)
            .test_support()
            .tab_index(0)
            .h(space(8.))
            .min_w(space(7.))
            .when(has_name, |tab| tab.px(space(2.5)))
            .justify_center()
            .gap(space(1.5))
            .rounded(theme::size::RADIUS_TAB)
            .border_1()
            .border_color(if is_open { mark.edge } else { transparent_black() })
            .cursor_pointer()
            .map(|this| {
                if is_open {
                    this.bg(mark.fill.paint())
                } else {
                    this.hover(move |style| style.bg(over))
                }
            })
            .focus_visible(move |style| style.border_color(ring))
            .when(!has_name, |this| {
                let tip = label.clone();
                this.flex_1()
                    .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            })
            .on_click(cx.listener(move |page, _, window, cx| page.press_tab(&id, &all, number, window, cx)))
            .children(sign.map(|sign| icon(sign).size_4().flex_none().text_color(color)))
            .children(has_name.then(|| {
                div()
                    .min_w_0()
                    .truncate()
                    .when(is_open, |words| words.font_weight(FontWeight::MEDIUM).text_color(color))
                    .child(label)
            }))
    }

    /// The line under the page: how far what was pressed is, with a button that stops it, and at its end the `buttons` that
    /// the page has at its own. Once the code has broken off or is another, there is one that has it begin again.
    fn last_line(&self, buttons: Buttons, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<Div> {
        let Buttons { small, others: buttons } = buttons;
        let is_over = self.code == Code::Over;
        let is_long = self.is_long() || self.lasts || self.is_carrying_out();
        // Until something is shown, stopping is what closing the dialog does.
        let can_stop = is_long || self.page.is_none() && self.room.is_dialog() && !is_over;
        let is_told = (self.page.is_some() || self.trouble.is_some()) && (is_long || self.progress.is_some());
        let can_begin = self.can_begin && (is_over || self.is_old());
        if small.is_empty() && buttons.is_empty() && !can_stop && !is_told && !can_begin {
            return None;
        }
        let stop = Button::new("plugin-stop")
            .ghost()
            .label(t!("Stop"))
            .on_click(cx.listener(|page, _, window, cx| page.press_stop(window, cx)));
        let again = Button::new("plugin-again")
            .label(if is_over { t!("Try again") } else { t!("Run again") })
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PageEvent::Again)));
        let is_overlay = self.room == Room::Overlay;
        let line = row_start()
            .flex_none()
            .flex_wrap()
            // Buttons that need another line end where those of the first do.
            .pack_end()
            .gap(space(if is_overlay { 1.5 } else { 2. }))
            .map(|row| {
                if is_overlay {
                    row.border_t_1().border_color(theme::ruling(t)).pt(space(2.))
                } else {
                    row.pt(space(1.))
                }
            })
            .capture_any_mouse_down(cx.listener(Self::hold))
            .children(small)
            .child(
                // On a line of its own where there is no room for its words beside the buttons.
                row_start()
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .max_w_full()
                    .min_w(space(if is_told { 20. } else { 0. }))
                    .children(is_told.then(|| self.under_way(t))),
            )
            .children(can_stop.then_some(stop))
            .children(buttons)
            .children(can_begin.then_some(again));
        Some(line)
    }

    /// How far what runs is: first of all what Glint does for the code.
    fn progress_now(&self) -> Option<Progress> {
        let waits = self.plan_progress().or_else(|| self.looks.waits());
        waits.or_else(|| self.progress.clone())
    }

    /// How far what runs is, on a line.
    fn under_way(&self, t: &theme::Tokens) -> impl IntoElement + use<> {
        let (words, part) = words_of(self.progress_now().as_ref());
        align_row(2.)
            .id("plugin-under-way")
            .role(Role::ProgressIndicator)
            .aria_label(spoken(words.clone()))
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

    /// The tabs that the page begins with, which stay in sight over the others.
    fn first_line(&self, t: &theme::Tokens, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let first = self.page.as_ref()?.blocks.first()?;
        match &first.what {
            What::Tabs(tabs) => Some(self.tabs(&first.id, tabs, t, window, cx)),
            _ => None,
        }
    }

    /// The blocks but for the first tabs, and the buttons of the last of them, which stay in sight under the others.
    fn body(&self, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> (Vec<AnyElement>, Buttons) {
        let Some(page) = &self.page else {
            // What went wrong is all there is to see.
            let begins = self.trouble.is_none();
            let begins = begins.then(|| how_far("first", self.progress_now().as_ref(), t).into_any_element());
            return (begins.into_iter().collect(), Buttons::default());
        };
        let blocks = match page.blocks.as_slice() {
            [first, others @ ..] if matches!(first.what, What::Tabs(_)) => others,
            all => all,
        };
        match blocks.split_last() {
            Some((
                Block {
                    id,
                    what: What::Buttons(buttons),
                },
                blocks,
            )) => {
                let each = buttons.iter().enumerate();
                let (small, mut others): (Vec<_>, Vec<_>) = each.partition(|(_, button)| button.is_small);
                // The main one is the last, as in every dialog.
                others.sort_by_key(|(_, button)| button.kind);
                let buttons = Buttons {
                    small: self.buttons(id, small, cx),
                    others: self.buttons(id, others, cx),
                };
                (self.blocks(blocks, t, window, cx), buttons)
            }
            _ => (self.blocks(blocks, t, window, cx), Buttons::default()),
        }
    }

    /// The page's title, where nothing round it has that. All of a tab has one like the head over a folder's files.
    fn heading(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let title = self.page.as_ref()?.title.clone();
        let title = SharedString::from(
            title.filter(|_| !self.room.is_dialog() && !matches!(self.room, Room::Beside | Room::Overlay))?,
        );
        let heading = div()
            .id("plugin-page-title")
            .role(Role::Heading)
            .aria_label(spoken(title.clone()))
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

/// Which of the tabs in a line have their names in them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    All,
    /// The one that is open, beside the signs of the others.
    Open,
    /// None. The name of the one that is open stands below the line.
    Below,
}

impl Named {
    /// As many as a line of `room` rems has room for while the tab `open` is open. All of them while nobody knows how much room
    /// there is, as on a page that was never drawn.
    fn of(tabs: &Tabs, open: usize, room: f32) -> Self {
        // In rems: a letter, what a name has around it, and a sign by itself.
        const LETTER: f32 = 0.5;
        const AROUND: f32 = 3.;
        const SIGN: f32 = 2.;
        let named = |tab: &page::Tab| nearest_f32(tab.label.chars().count()) * LETTER + AROUND;
        let all: f32 = tabs.each.iter().map(named).sum();
        let is_known = room > 0.;
        if !is_known || all <= room || tabs.each.iter().any(|tab| tab.icon.is_none()) {
            return Self::All;
        }
        let open = tabs.each.get(open).map_or(0., named);
        if nearest_f32(tabs.each.len() - 1) * SIGN + open <= room {
            Self::Open
        } else {
            Self::Below
        }
    }
}

/// The buttons that stay in sight under a page.
#[derive(Default)]
struct Buttons {
    /// The small ones, at the start of the line.
    small: Vec<Button>,
    /// The others, at its end.
    others: Vec<Button>,
}

/// The sign on `button`. A small one has nothing else.
fn sign_of(button: &page::Button) -> Option<IconName> {
    let sign = button.icon.as_deref().and_then(icon_named);
    sign.or_else(|| button.is_small.then_some(IconName::Puzzle))
}

impl Render for PluginPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        self.settles.comes_into_sight(window, cx);
        let first_line = self.first_line(&t, window, cx);
        let drawn_for = drawn_for(&self.scrolled, cx.entity_id());
        let (body, buttons) = self.body(&t, window, cx);
        let is_picture = self.page.as_ref().is_some_and(|page| {
            let is_picture = |block: &Block| matches!(block.what, What::Picture(..) | What::Compare(..));
            page.blocks.iter().all(is_picture) && !matches!(self.room, Room::Beside | Room::Overlay)
        });
        let notes = self.notes(&t, cx);
        let last_line = self.last_line(buttons, &t, cx);
        let is_overlay = self.room == Room::Overlay;
        let hugs = self.room.is_dialog() || is_overlay;
        let rem = window.rem_size();
        let overlay_budget = is_overlay.then(|| {
            let budget = self.limit.as_ref().map_or(Pixels::ZERO, |limit| limit.get());
            if budget > Pixels::ZERO {
                budget
            } else {
                (window.viewport_size().height * 0.55).max(rem * 10.)
            }
        });
        let tallest = if let Some(budget) = overlay_budget {
            let chrome = rem
                * (if first_line.is_some() { 2.5 } else { 0. }
                    + if last_line.is_some() { 2.75 } else { 0. }
                    + if notes.is_empty() { 0. } else { 2.0 }
                    + 1.5);
            (budget - chrome).max(rem * 2.)
        } else {
            (window.viewport_size().height * 0.88 - rem * OTHER_REMS).max(rem * 8.)
        };
        // Room for the ring around a box at the edge, and for the scrollbar beside the page. All rooms have as much of a
        // margin.
        let (ring, bar) = (px(3.), space(3.).to_pixels(rem));
        let (left, right) = if i18n::is_rtl() { (bar, ring) } else { (ring, bar) };
        let page = self.takes_files(col().id("plugin-page"), &t, cx);
        Self::with_keys_of_buttons(page, cx)
            .role(Role::Group)
            .aria_label(spoken(self.title()))
            .aria_description(spoken(self.plugin.title().to_owned()))
            .test_support()
            .track_focus(&self.body)
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(Self::menu_key))
            .when(!hugs, Styled::size_full)
            .when_some(overlay_budget, |page, budget| page.w_full().max_h(budget))
            .gap(space(if is_overlay { 2. } else { 3. }))
            .text_size(theme::size::SM)
            .text_start()
            .children(first_line)
            .child(
                col()
                    .relative()
                    .map(|page| {
                        if is_overlay {
                            page.flex_shrink(1.).min_h_0().max_h(tallest)
                        } else if hugs {
                            page.max_h(tallest)
                        } else {
                            page.flex_1().min_h_0()
                        }
                    })
                    .ml(-left)
                    .mr(-right)
                    .child(keeps_wheel(&self.scrolled))
                    .child(
                        col()
                            .id("plugin-page-scrolled")
                            .min_h_0()
                            .when(!hugs, Styled::h_full)
                            .when(!hugs && is_picture, Styled::justify_center)
                            .gap(space(if is_overlay { 2. } else { 3. }))
                            .py(ring)
                            .pl(left)
                            .pr(right)
                            .overflow_y_scroll()
                            .track_scroll(&self.scrolled)
                            .children(self.heading(cx))
                            .children(body),
                    )
                    .child(drawn_for)
                    .vertical_scrollbar(&self.scrolled),
            )
            .children(notes)
            .children(last_line)
            .children(self.menu_layer())
    }
}

/// What has the `page` drawn once more where what is `scrolled` in it has another width now than when it was drawn: how many
/// of their names its tabs have goes by that. It stands after what is scrolled. (In the next frame: GPUI drops a redraw that
/// is asked for while it draws.)
fn drawn_for(scrolled: &ScrollHandle, page: EntityId) -> impl IntoElement + use<> {
    let (scrolled, width) = (scrolled.clone(), scrolled.bounds().size.width);
    canvas(
        move |_, window, _| {
            if (scrolled.bounds().size.width - width).abs() > px(0.5) {
                window.on_next_frame(move |_, cx| cx.notify(page));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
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
        .aria_label(spoken(words.clone()))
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
fn fact(
    block: &str,
    at: usize,
    name: &str,
    value: &Value,
    compact: bool,
    t: &theme::Tokens,
    cx: &App,
) -> impl InteractiveElement + ParentElement + IntoElement + use<> {
    let hovered = SharedString::from(format!("plugin-fact-{block}-{at}"));
    let words = value.words();
    let copied = to_copy(words.clone());
    let copy = CopyButton::new(
        "plugin-copy",
        t!("Copy {name}", name = name),
        t!("Couldn't copy {name}", name = name),
        move |_| copied.clone(),
    );
    let shown = match value {
        Value::Chip(..) | Value::File { .. } => row_start().child(on_a_line(value, t, cx)),
        // A long text goes on in the next line, which it does in no row of its own.
        Value::Code(code) => div().font_family(theme::mono_font(cx)).child(as_code(code)),
        _ => div().child(isolate(words.clone())),
    };
    row_start()
        .id(hovered.clone())
        .group(hovered.clone())
        .role(Role::Group)
        .aria_label(label_and_value(name, &words))
        .test_support()
        .items_start()
        .gap(space(if compact { 2.5 } else { 3. }))
        .text_size(theme::size::XS)
        .child(name_of(name, compact, t))
        .child(shown.flex_1().min_w_0())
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
                    .focus_within(|place| place.opacity(1.))
                    .child(copy.xsmall()),
            )
        })
}

/// `words` for the clipboard. The marks that a line from the right needs are no part of what it says.
pub(super) fn to_copy(words: String) -> String {
    if i18n::is_rtl() { spoken(words).into() } else { words }
}

/// What stands before a value, on a line with it.
fn name_of(name: &str, compact: bool, t: &theme::Tokens) -> Div {
    let label = div().text_color(t.muted_foreground).child(isolate(name.to_owned()));
    if compact {
        label.w(space(26.)).flex_shrink(1.).min_w(space(18.))
    } else {
        label.w(space(32.)).flex_none()
    }
}

/// Bars under one another, each between what it is of and how much that is.
fn bars(block: &str, each: &[Bar], compact: bool, t: &theme::Tokens, cx: &App) -> impl IntoElement + use<> {
    let bar = |(at, bar): (usize, &Bar)| {
        row_start()
            .id(SharedString::from(format!("plugin-bar-{block}-{at}")))
            .role(Role::Meter)
            .aria_label(spoken(bar.name.clone()))
            .aria_value(spoken(bar.value.words()))
            .test_support()
            .gap(space(if compact { 2.5 } else { 3. }))
            .text_size(theme::size::XS)
            // In a narrow room the bar has its share.
            .child(name_of(&bar.name, compact, t).flex_shrink(1.).min_w(space(12.)))
            .child(div().flex_1().min_w(space(12.)).child(filled(bar.part, t)))
            .child(
                row_start()
                    .flex_none()
                    .pack_end()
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
        .aria_label(spoken(words.clone()))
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
